"""CPU-only burst models. All parameter fitting uses the training partition."""
import struct
import subprocess
from pathlib import Path
import sys

import cv2
import numpy as np
from sklearn.linear_model import LogisticRegression
from sklearn.neural_network import MLPRegressor


WIDTH, HEIGHT = 480, 270
GRID = (120, 68)
Y, X = np.indices(GRID[::-1], dtype=np.float32)
X, Y = (X + .5) * WIDTH / GRID[0], (Y + .5) * HEIGHT / GRID[1]


def build_detector(folder):
    helper = Path(__file__).with_name("vision_detector.rs")
    exe = Path(folder) / ("detector.exe" if sys.platform == "win32" else "detector")
    subprocess.run(["rustc", "--edition=2024", "-O", str(helper), "-o", str(exe)], check=True,
                   creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    return exe


def detect(exe, frames, images, hue):
    data = b"".join(struct.pack("<d", f["at"]) + cv2.cvtColor(im, cv2.COLOR_BGR2RGBA).tobytes()
                    for f, im in zip(frames, images))
    out = subprocess.run([exe, str(hue)], input=data, stdout=subprocess.PIPE, check=True,
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    return np.fromstring(out.stdout, sep=" ").reshape(len(images), 2, 4)


def center_hue(image, ball):
    x, y, r = ball
    size = max(1, round(r * .85))
    center = cv2.getRectSubPix(image, (size, size), (float(x), float(y)))
    hsv = cv2.cvtColor(center.astype(np.float32) / 255, cv2.COLOR_BGR2HSV)
    # Ignore glare and deep shadows. Each manual centre gets one vote.
    valid = (hsv[..., 1] >= .48) & (hsv[..., 2] >= .14)
    if not valid.any():
        return None
    return float(np.median((hsv[..., 0][valid] - 191 + 180) % 360 - 180) + 191) % 360


def patch(image, candidate):
    x, y, r = candidate
    size = max(4, round(4 * r))
    crop = cv2.getRectSubPix(image, (size, size), (float(x), float(y)))
    return cv2.resize(crop, (8, 8), interpolation=cv2.INTER_AREA).ravel() / 255.


def match(ball, candidate):
    return ball is not None and np.linalg.norm(ball[:2] - candidate[:2]) <= max(3, ball[2])


def temporal_map(images, i):
    """Dense features at ~4 px stride. No native candidates or colour mask."""
    maps = []
    for frame in (images[max(0, i - 2)], images[max(0, i - 1)], images[i]):
        grid = cv2.resize(frame, GRID, interpolation=cv2.INTER_AREA).astype(np.float32) / 255
        maps.extend([grid, cv2.blur(grid, (3, 3)), cv2.blur(grid, (7, 7))])
    return np.concatenate(maps, axis=2)


def heat_samples(grid, ball, rng):
    """Supervise centre heat and heat-weighted radius, including hard background."""
    heat = np.zeros_like(X)
    radius = 0.
    near = []
    if ball is not None:
        x, y, radius = ball
        d2 = (X - x) ** 2 + (Y - y) ** 2
        heat = np.exp(-.5 * d2 / max(2., radius * .45) ** 2)
        near = np.argpartition(d2.ravel(), 12)[:12]
    # Keep blue distractors plus an unbiased sample of the rest of the frame.
    blue = grid[..., -9] - grid[..., -7]
    hard = np.argpartition(-blue.ravel(), 20)[:20]
    indices = np.unique(np.r_[near, hard, rng.integers(X.size, size=32)].astype(int))
    weights = heat.ravel()[indices]
    return grid.reshape(X.size, -1)[indices], np.column_stack([weights, weights * radius / 20])


def heat_detection(model, grid):
    heat, size = model.predict(grid.reshape(X.size, -1)).T
    peak = int(heat.argmax())
    if heat[peak] < .40:
        return None
    radius = np.clip(size[peak] * 20 / heat[peak], 2.75, 29.)
    support = (X - X.flat[peak]) ** 2 + (Y - Y.flat[peak]) ** 2 < max(7., radius) ** 2
    weights = np.maximum(heat.reshape(X.shape) - .10, 0) * support
    return np.array([np.average(X, weights=weights), np.average(Y, weights=weights), radius])


def fit_models(train, exe, hue):
    patches, classes, grids, targets = [], [], [], []
    rng = np.random.default_rng(42)
    positives = negatives = 0
    for burst in train:
        images = burst.images()
        native = detect(exe, burst.frames, images, hue)
        for i, ball in burst.labels.items():
            positives += ball is not None
            negatives += ball is None
            candidate = native[i, 1, :3]
            if candidate[2] > 0:
                patches.append(patch(images[i], candidate))
                classes.append(match(ball, candidate))
            if ball is not None:
                patches.append(patch(images[i], ball))
                classes.append(True)
            else:
                # Mine a negative even if the native detector rejected the frame.
                b, _, r = cv2.split(images[i])
                _, _, _, (x, y) = cv2.minMaxLoc(cv2.blur(cv2.subtract(b, r), (9, 9)))
                patches.append(patch(images[i], (x, y, 8)))
                classes.append(False)
            x, y = heat_samples(temporal_map(images, i), ball, rng)
            grids.append(x)
            targets.append(y)
    verifier = heatmap = None
    if positives and negatives:
        verifier = LogisticRegression(class_weight="balanced", max_iter=300).fit(patches, classes)
        heatmap = MLPRegressor(hidden_layer_sizes=(24, 12), learning_rate_init=.003,
                               max_iter=180, random_state=42).fit(np.vstack(grids), np.vstack(targets))
    return verifier, heatmap, dict(positives=positives, negatives=negatives)
