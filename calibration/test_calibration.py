"""Synthetic images, independent 3D checks, rejection cases and printable parts."""
from collections import Counter
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

import cv2 as cv
import numpy as np

import solve
from detect import detect
from patterns import BOARD, DICTIONARY, MARKER_ID

HERE = Path(__file__).resolve().parent
SIZE = (1280, 720)
K = np.array([[950., 0, 639.5], [0, 950., 359.5], [0, 0, 1]])
EMPTY = (K, np.zeros(5))
MODEL = solve.marker(170)


def rotation(axis, angle):
    return cv.Rodrigues(np.eye(3)[axis] * np.deg2rad(angle))[0]


def look_at(centre):
    centre = np.asarray(centre)
    z = np.array([0, .9, 0]) - centre
    z /= np.linalg.norm(z)
    x = np.cross(z, [0, 1., 0])
    x /= np.linalg.norm(x)
    r = np.vstack([x, np.cross(z, x), z])
    return solve.pose(r, -r @ centre)


CAMERAS = {k: look_at(p) for k, p in zip("abcd", [
    (-1.35, 2.45, 2.6), (1.2, 2.4, 2.6), (2.45, 2.25, -.45), (-2.3, 2.4, -.4)])}
PLACES = {
    "floor": (0., 0., 0., 0., 0.), "p1": (-.8, .45, .2, 12, 4),
    "p2": (.7, .85, -.3, 28, -11), "p3": (-.5, 1.2, .4, 18, 8),
    "p4": (.2, .4, -.35, 3, 14), "p5": (.4, 1.6, .1, 38, 13),
    "p6": (.7, 1.1, .2, 15, 11), "p7": (-.3, 1.25, -.5, 20, -8),
    "check-floor": (-.55, .0, -.2, 0., 0.), "check-high": (.32, 1.15, .12, 23, 9)}


def locations():
    for name, (x, y, z, tilt, roll) in PLACES.items():
        r = rotation(2, roll) @ rotation(0, tilt) @ solve.FLOOR[:3, :3]
        yield name, solve.pose(r, np.array([x, y, z]))


def photo(path, image, target):
    path.parent.mkdir(parents=True, exist_ok=True)
    h, w = image.shape
    source = np.float32([[0, 0], [w, 0], [w, h], [0, h]]) - .5
    # Oversample when synthesising small oblique marker images.
    h = cv.getPerspectiveTransform(source, target.astype(np.float32) * 2 + .5)
    view = cv.warpPerspective(image, h, (SIZE[0]*2, SIZE[1]*2), borderValue=250)
    view = cv.resize(view, SIZE, interpolation=cv.INTER_AREA)
    path.write_bytes(cv.imencode(".jpg", view, [cv.IMWRITE_JPEG_QUALITY, 92])[1].tobytes())


def lens_images(folder):
    image = BOARD.generateImage((1080, 1440))
    model = np.array([[-.09, -.12, 0], [.09, -.12, 0], [.09, .12, 0], [-.09, .12, 0]])
    for i, (x, y, tilt, roll) in enumerate([
            (0., 0., 0, 0), (-.09, 0., -19, 16), (.08, 0., 17, -23),
            (.06, .048, 18, 9), (-.09, -.04, 23, -10),
            (-.08, .04, -9, 25), (.08, -.04, -12, -16),
            (0., -.05, -22, 12), (.04, .03, -19, 9), (-.02, .05, 0, 16)]):
        rotation_ = rotation(0, tilt) @ rotation(1, roll) @ rotation(2, 90)
        loc = solve.pose(rotation_, np.array([x, y, .345 + .012 * (i % 3)]))
        photo(folder / f"{i}.jpg", image, solve.project(loc, model, EMPTY))


def room_images(folder):
    image = cv.aruco.generateImageMarker(DICTIONARY, MARKER_ID, 600)
    for name, loc in locations():
        for key in "ab":
            target = solve.project(CAMERAS[key] @ loc, MODEL, EMPTY)
            photo(folder / name / f"{key}.jpg", image, target)


def synthetic():
    rng = np.random.default_rng(864)
    lenses = {k: (K, np.array([-.10, .016, .0003, -.0004, .001])) for k in CAMERAS}
    sizes = {k: SIZE for k in CAMERAS}
    # No single view sees all placements and some camera pairs never overlap.
    seen = ["abcd", "ad", "bc", "ad", "abc", "ab", "bc", "ad", "abcd", "ab"]
    obs = {}
    for keys, (name, board) in zip(seen, locations()):
        obs[name] = {key: solve.project(CAMERAS[key] @ board, MODEL, lenses[key])
                     + rng.normal(0, .09, (4, 2)) for key in keys}
    return obs, sizes, lenses, {name: .4 for name in lenses}, 170.


class BoardTest(unittest.TestCase):
    def test_partial_views_distortion_and_metric_floor(self):
        result = solve.fit_room(*synthetic())
        self.assertLess(result["quality"]["rmsPx"], .25)
        self.assertLess(result["quality"]["floorOffsetMm"], 20)
        for key, params in result["cameras"].items():
            transform = solve.pose(np.array(params["rotation"]), np.array(params["translation"]))
            # Compare unseen point coordinates including the absolute floor frame.
            check = np.array([[.15, .85, .3], [-.3, 1.2, .8]])
            reconstructed = solve.apply(np.linalg.inv(transform), solve.apply(CAMERAS[key], check))
            np.testing.assert_allclose(reconstructed, check, atol=.035)

    def test_bad_holdout_does_not_change_fit(self):
        args = synthetic()
        args[0]["check-high"]["b"][2, 0] += 19
        with self.assertRaisesRegex(ValueError, "check-high"):
            solve.fit_room(*args)

    def test_disconnected_views(self):
        args = synthetic()
        other = args[0]
        for key, views in other.items():
            if key.startswith("check"):
                continue
            keys = "ab" if key in {"floor", "p1", "p2", "p3"} else "cd"
            other[key] = {name: next(iter(views.values())) for name in keys}
        with self.assertRaisesRegex(ValueError, "disconnected"):
            solve.fit_room(*args)

    def test_end_to_end_and_prior(self):
        with tempfile.TemporaryDirectory() as dirname:
            root = Path(dirname)
            lens_images(root / "lens/a")
            room_images(root / "room")
            shutil.copytree(root / "lens/a", root / "lens/b")
            output = root / "room-v1.json"
            run = [sys.executable, HERE / "solve.py", root, output, "--marker-mm", "170"]
            solved = subprocess.run(run, capture_output=True, text=True)
            self.assertEqual(solved.returncode, 0, solved.stderr)
            first = json.loads(output.read_text())
            self.assertLess(first["quality"]["rmsPx"], .9)
            self.assertEqual(len(first["cameras"]), 2)
            self.assertAlmostEqual(first["cameras"]["a"]["fx"], K[0, 0], delta=20)
            (root / "lens").rename(root / "hidden")
            run.extend(["--prior", output])
            repeated = subprocess.run(run, capture_output=True, text=True)
            self.assertEqual(repeated.returncode, 0, repeated.stderr)
            self.assertEqual(json.loads(output.read_text()), first)
            (root / "room/check-high/a.jpg").write_bytes(b"corrupt")
            broken = subprocess.run(run, capture_output=True, text=True)
            self.assertNotEqual(broken.returncode, 0)
            self.assertIn("check-high", broken.stderr)
            self.assertEqual(json.loads(output.read_text()), first)
            with self.assertRaisesRegex(ValueError, "Missing matching"):
                solve.lens_profile("a", (1920, 1080), root / "absent", first)

    def test_reject_repeated_closeups(self):
        with tempfile.TemporaryDirectory() as dirname:
            folder = Path(dirname)
            lens_images(folder)
            close = detect(folder / "0.jpg", True)
            with self.assertRaises(ValueError):
                solve.calibrate_lens("a", [close] * 8)

    def test_stl_closed_and_correct_dimensions(self):
        data = (HERE / "Board-foot-6mm.stl").read_bytes()
        triangles = list(struct.iter_unpack("<12fH", data[84:]))
        self.assertEqual(len(triangles), struct.unpack("<I", data[80:84])[0])
        edges = Counter()
        points = []
        for face in triangles:
            abc = [face[3:6], face[6:9], face[9:12]]
            points.extend(abc)
            edges.update(zip(abc, abc[1:] + abc[:1]))
        self.assertTrue(all(n == 1 and edges[b, a] == 1 for (a, b), n in edges.items()))
        np.testing.assert_equal(np.ptp(points, axis=0), [26, 120, 24])

    @unittest.skipUnless(shutil.which("gswin64c") or shutil.which("gs"), "Ghostscript required")
    def test_printed_pdf_scale_and_decoding(self):
        with tempfile.TemporaryDirectory() as dirname:
            root = Path(dirname)
            subprocess.run([shutil.which("gswin64c") or "gs", "-q", "-dSAFER", "-dBATCH",
                            "-dNOPAUSE", "-sDEVICE=pnggray", "-r144", f"-sOutputFile={root}/%d.png",
                            HERE / "Jonglage-A4.pdf"], check=True)
            close, far = detect(root / "1.png", True), detect(root / "2.png", False)
            self.assertEqual(len(close.points), 35)
            self.assertEqual(close.size, (1191, 1684))
            side = np.linalg.norm(far.points - np.roll(far.points, 1, axis=0), axis=1)
            np.testing.assert_allclose(side * 25.4 / 144, 170, atol=.3)


if __name__ == "__main__":
    unittest.main()
