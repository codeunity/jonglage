"""Fit lens models, then a joint metric room. A held-out pair gates publication.

All poses below are homogeneous transforms from a source to a target. World Y
is up. The flat floor marker has its printed top pointing down world -Z.
"""
import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

# These are small dense systems, solved once outside the render loop.
os.environ["OPENBLAS_NUM_THREADS"] = "1"
os.environ["OMP_NUM_THREADS"] = "1"

import cv2 as cv
import numpy as np
from scipy.optimize import least_squares

from detect import detect
from patterns import MARKER_MM


MIN_LENS = 8
MIN_TRAIN = 8
IMAGE_SUFFIX = {".png", ".jpg", ".jpeg"}
FLOOR = np.array([[1., 0, 0, 0], [0, 0, -1, 0], [0, 1, 0, 0], [0, 0, 0, 1]])


def require(ok, message):
    if not ok:
        raise ValueError(message)


def marker(mm):
    require(140 <= mm <= 185, "Check the black square's width. Print A4 at 100%, about 170 mm.")
    return (mm / 2000) * np.array([[-1., -1, 0], [1, -1, 0], [1, 1, 0], [-1, 1, 0]])


def pose(rotation, translation):
    matrix = np.eye(4)
    if rotation.size == 3:
        rotation = cv.Rodrigues(rotation)[0]
    matrix[:3, :3] = rotation
    matrix[:3, 3] = translation.ravel()
    return matrix


def apply(transform, points):
    return points @ transform[:3, :3].T + transform[:3, 3]


def project(transform, points, lens):
    k, d = lens
    result = cv.projectPoints(points, transform[:3, :3], transform[:3, 3], k, d)
    return result[0].reshape(-1, 2)


def calibrate_lens(name, photos):
    require(len(photos) >= MIN_LENS,
            f"{name} needs at least {MIN_LENS} clear close-ups. Found {len(photos)}.")
    size = photos[0].size
    require(all(p.size == size for p in photos), f"{name} switched capture size. Repeat lens setup.")
    w, h = size
    cloud = np.vstack([p.points for p in photos])
    require(np.all(np.ptp(cloud, axis=0) > np.array([w, h]) * 0.53),
            f"{name} needs a wider spread of close-ups. Move the pattern towards each edge.")
    rms, k, d, rotations, *_ = cv.calibrateCamera(
        [p.object_points for p in photos], [p.points for p in photos], size, None, None,
        flags=cv.CALIB_FIX_K3)
    normals = np.array([cv.Rodrigues(r)[0][:, 2] for r in rotations])
    require(np.linalg.norm(np.ptp(normals, axis=0)) > 0.38,
            f"{name} needs more tilt. Rotate the pattern left, right, up and down.")
    return (k, d.ravel()), float(rms)


def checked_lens(name, size, lens, rms):
    """Reject degenerate solutions and malformed or stale prior profiles."""
    w, h = size
    k, d = lens
    fx, fy = k[0, 0], k[1, 1]
    valid = (d.shape == (5,) and np.all(np.isfinite(d)) and np.all(np.isfinite(k))
             and max(size)*0.20 < min(fx, fy) <= max(fx, fy) < max(size)*3.0
             and 0.90 < fx / fy < 1.10
             and 0.25*w < k[0, 2] < 0.75*w and 0.25*h < k[1, 2] < 0.75*h
             and 0 <= rms <= max(1.0, max(size) / 1000))
    require(valid, f"{name} lens fit is unreliable. Repeat close-ups in good light with varied tilt.")
    # Check round-trip distortion over the central 90% of the gameplay crop.
    pixels = np.array([[x*w, y*h] for x in (0.05, 0.5, 0.95) for y in (0.05, 0.5, 0.95)])
    corrected = cv.undistortPoints(pixels, k, d).reshape(-1, 2)
    restored = project(np.eye(4), np.column_stack([corrected, np.ones(len(pixels))]), lens)
    require(np.max(np.abs(pixels - restored)) < max(size) * 0.005,
            f"{name} edge distortion is uncertain. Include more close-ups near the corners.")
    return lens


def lens_profile(name, size, folder, prior):
    if folder.is_dir():
        photos = [p for f in sorted(folder.iterdir()) if f.suffix.lower() in IMAGE_SUFFIX
                  and (p := detect(f, True)) is not None]
        lens, rms = calibrate_lens(name, photos)
        require(photos[0].size == size, f"{name} changed resolution since its close-ups. Repeat them.")
    else:
        saved = prior.get("cameras", {}).get(name)
        require(saved and prior.get("version") == 1 and (saved["width"], saved["height"]) == size,
                f"Missing matching close-ups for {name}. Repeat lens setup for this camera.")
        k = np.array([[saved["fx"], 0, saved["cx"]], [0, saved["fy"], saved["cy"]], [0, 0, 1]], float)
        lens = k, np.array(saved["distortion"], float)
        rms = float(prior["quality"]["lensRmsPx"][name])
    return checked_lens(name, size, lens, rms), rms


def read_room(folder):
    require(folder.is_dir(), "No room snapshots. Capture the large square first.")
    observations, sizes = {}, {}
    for location in sorted(folder.iterdir()):
        if not location.is_dir():
            continue
        shots = observations[location.name] = {}
        for path in sorted(location.iterdir()):
            if path.suffix.lower() not in IMAGE_SUFFIX:
                continue
            name = path.stem
            p = detect(path, False)
            if p is None:
                continue
            require(name not in shots, f"Two snapshots for {name} at {location.name}. Retake the pose.")
            require(sizes.setdefault(name, p.size) == p.size,
                    f"{name} changed resolution during room setup. Repeat with a fixed lens and crop.")
            shots[name] = p.points
        require(len(shots) >= 2,
                f"Retake {location.name}. At least two cameras need a clear view of the large square.")
    return observations, sizes


def join_cameras(model, train, lenses, sizes):
    """Initialise from the widest shared overlaps, including indirect camera links.

    Stereo estimates only initialise the joint fit. No single planar view fixes
    a camera pose, and the final fit never treats pair solutions as observations.
    """
    root = sorted(train["floor"])[0]
    transforms = {root: np.eye(4)}
    while missing := set(lenses) - transforms.keys():
        choices = []
        for left in sorted(transforms):
            for right in sorted(missing):
                overlap = [views for views in train.values() if left in views and right in views]
                if len(overlap) < 2:
                    continue
                try:
                    result = cv.stereoCalibrate(
                        [model.astype(np.float32)] * len(overlap),
                        [v[left].astype(np.float32) for v in overlap],
                        [v[right].astype(np.float32) for v in overlap],
                        *lenses[left], *lenses[right], sizes[left], flags=cv.CALIB_FIX_INTRINSIC)
                    rms, r, t = result[0], result[5], result[6]
                    if np.isfinite(rms) and np.all(np.isfinite(t)):
                        choices.append((len(overlap)/(1+rms), right, pose(r, t) @ transforms[left]))
                except cv.error:
                    continue
        require(choices,
                "Camera groups are disconnected. Repeat at least two placements with each neighbouring pair.")
        _, chosen, transform = max(choices, key=lambda x: x[0])
        transforms[chosen] = transform
    return transforms


def triangulate(views, cameras, lenses):
    """Intersect all undistorted corner rays. Return an independent geometry check."""
    rays, origins = [], []
    for name, pixels in views.items():
        camera = cameras[name]
        xy = cv.undistortPoints(pixels.astype(float), *lenses[name]).reshape(-1, 2)
        directions = np.column_stack([xy, np.ones(4)]) @ camera[:3, :3]
        rays.append(directions / np.linalg.norm(directions, axis=1)[:, None])
        origins.append(np.linalg.inv(camera)[:3, 3])
    rays = np.array(rays)
    projection = np.eye(3) - rays[..., :, None] * rays[..., None, :]
    rhs = np.einsum("nkij,nj->ki", projection, origins)
    points = np.linalg.solve(projection.sum(axis=0), rhs[..., None])[..., 0]
    angle = np.degrees(np.arccos(np.clip(np.abs(rays[:, 0] @ rays[:, 0].T).min(), 0, 1)))
    return points, angle


def rigid(model, points):
    u, _, vt = np.linalg.svd((points - points.mean(axis=0)).T @ model)
    return pose(u @ np.diag([1, 1, np.linalg.det(u @ vt)]) @ vt, points.mean(axis=0))


def optimize(model, train, lenses, initial):
    """Simultaneously optimise every camera and board pose, with the floor fixed."""
    boards = {place: rigid(model, triangulate(views, initial, lenses)[0])
              for place, views in train.items()}
    world_to_root = boards["floor"] @ np.linalg.inv(FLOOR)
    cam_ids = list(lenses)
    places = [p for p in train if p != "floor"]
    seeds = [initial[name] @ world_to_root for name in cam_ids]
    seeds.extend(np.linalg.inv(world_to_root) @ boards[p] for p in places)
    start = np.hstack([np.r_[cv.Rodrigues(m[:3, :3])[0].ravel(), m[:3, 3]] for m in seeds])
    measured = {}
    for name in cam_ids:
        which = [i for i, p in enumerate(["floor", *places]) if name in train[p]]
        pixels = np.vstack([train[p][name] for p in ["floor", *places] if name in train[p]])
        measured[name] = which, pixels

    def unpack(x):
        transforms = [pose(v[:3], v[3:]) for v in x.reshape(-1, 6)]
        return dict(zip(cam_ids, transforms)), [FLOOR, *transforms[len(cam_ids):]]

    def error(x):
        cameras, transforms = unpack(x)
        world = np.array([apply(m, model) for m in transforms])
        residuals = []
        for name, (which, pixels) in measured.items():
            corners = world[which].reshape(-1, 3)
            residuals.append(project(cameras[name], corners, lenses[name]) - pixels)
        return np.vstack(residuals).ravel()

    fit = least_squares(error, start, method="lm", x_scale="jac", max_nfev=100)
    require(fit.success and np.all(np.isfinite(fit.x)),
            "The room fit did not converge. Improve camera overlap and vary board height.")
    cameras, transforms = unpack(fit.x)
    points = dict(zip(["floor", *places], [apply(t, model) for t in transforms]))
    return cameras, points


def rms(errors):
    return float(np.sqrt(np.mean(np.sum(np.vstack(errors) ** 2, axis=1))))


def quality(model, cameras, training, checks, lenses, points, sizes):
    errors, holdouts, edges, centres = [], [], [], []
    for name, camera in cameras.items():
        location = np.linalg.inv(camera)[:3, 3]
        require(0.05 < location[1] < 6 and np.linalg.norm(location) < 15,
                f"{name} has an implausible position. Recheck the flat floor reference and camera overlap.")
    for place, views in {**training, **checks}.items():
        xyz, angle = triangulate(views, cameras, lenses)
        require(angle >= 7, f"Retake {place} with wider camera separation for depth.")
        if place in checks:
            lengths = np.linalg.norm(np.roll(xyz, 1, axis=0) - xyz, axis=1)
            edges.extend(np.abs(lengths - np.linalg.norm(model[0] - model[1])))
            require(np.max(np.abs(lengths - np.linalg.norm(model[0] - model[1]))) < 0.030,
                    f"{place} failed the independent size check. Check the printed width and camera overlap.")
            if place == "check-floor":
                floor_offset = abs(float(xyz[:, 1].mean()))
                require(floor_offset < 0.065 and np.ptp(xyz[:, 1]) < 0.035,
                        "The second floor check is off. Lay the board flat and keep every camera fixed.")
                require(np.linalg.norm(xyz.mean(axis=0)) > 0.4,
                        "Move the second floor check at least half a metre from the first.")
            elif place == "check-high":
                require(xyz[:, 1].mean() > 0.65,
                        "Raise the final check to chest height and face it towards overlapping cameras.")
        else:
            xyz = points[place]
            centres.append(xyz.mean(axis=0))
        for name, pixels in views.items():
            require(apply(cameras[name], xyz)[:, 2].min() > 0.1,
                    f"Ambiguous depth at {place}. Vary viewing angles and board heights.")
            residual = project(cameras[name], xyz, lenses[name]) - pixels
            require(rms([residual]) < max(2.0, max(sizes[name]) / 650),
                    f"Too much error at {place} for {name}. Check focus and keep the board still.")
            (holdouts if place in checks else errors).append(residual)
    spread = np.ptp(centres, axis=0)
    require(spread[1] >= 0.85 and np.linalg.norm(spread[[0, 2]]) >= 0.8,
            "Spread placements across the play area and include at least one above waist height.")
    require(rms(errors) < 1.6 and rms(holdouts) < 2.,
            "Room reprojection error is too high. Recheck the lens setting and camera positions.")
    return {"rmsPx": rms(errors), "holdoutRmsPx": rms(holdouts),
            "floorOffsetMm": 1000 * floor_offset, "maxEdgeErrorMm": 1000 * float(max(edges))}


def fit_room(observations, sizes, lenses, lens_rms, marker_mm):
    model = marker(marker_mm)
    train = {p: v for p, v in observations.items() if not p.startswith("check")}
    checks = {p: v for p, v in observations.items() if p.startswith("check")}
    require(len(train) >= MIN_TRAIN and "floor" in train,
            "Capture the flat floor reference and at least seven additional stationary placements.")
    require({"check-floor", "check-high"} <= checks.keys(), "Capture both independent check placements.")
    for name in lenses:
        require(sum(name in v for v in train.values()) >= 3,
                f"{name} needs three shared training placements with the large square.")
        require(any(name in v for v in checks.values()),
                f"Include {name} in a check placement to validate its pose.")
    initial = join_cameras(model, train, lenses, sizes)
    cameras, points = optimize(model, train, lenses, initial)
    stats = quality(model, cameras, train, checks, lenses, points, sizes)
    stats["lensRmsPx"] = lens_rms
    result = {}
    for name, transform in cameras.items():
        w, h = sizes[name]
        k, d = lenses[name]
        result[name] = dict(width=w, height=h, fx=k[0, 0], fy=k[1, 1], cx=k[0, 2], cy=k[1, 2],
                            distortion=d.ravel().tolist(), rotation=transform[:3, :3].tolist(),
                            translation=transform[:3, 3].tolist())
    return {"version": 1, "markerMm": marker_mm, "cameras": result, "quality": stats}


def solve(folder, prior, marker_mm):
    observations, sizes = read_room(folder / "room")
    require(len(sizes) >= 2, "At least two cameras must see the room board.")
    lenses, lens_rms = {}, {}
    for name, size in sizes.items():
        lenses[name], lens_rms[name] = lens_profile(name, size, folder / "lens" / name, prior)
    return fit_room(observations, sizes, lenses, lens_rms, marker_mm)


def publish(result, destination):
    """Failures must leave the previous working room intact."""
    data = json.dumps(result, indent=2, allow_nan=False)
    destination.parent.mkdir(exist_ok=True, parents=True)
    temp = tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", delete=False, dir=destination.parent)
    try:
        with temp:
            temp.write(data + "\n")
        os.replace(temp.name, destination)
    finally:
        Path(temp.name).unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--prior", type=Path)
    parser.add_argument("--marker-mm", default=MARKER_MM, type=float)
    args = parser.parse_args()
    try:
        prior = json.loads(args.prior.read_text(encoding="utf-8")) if args.prior else {}
        result = solve(args.input, prior, args.marker_mm)
        publish(result, args.output)
        print(json.dumps(result["quality"], allow_nan=False))
    except (ValueError, OSError, ArithmeticError, np.linalg.LinAlgError, cv.error,
            KeyError, TypeError, AttributeError) as error:
        print(str(error) if isinstance(error, (ValueError, OSError))
              else "Room setup failed. Recheck the camera profiles and take new angle views.",
              file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
