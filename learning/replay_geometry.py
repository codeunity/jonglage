"""Reproject predictions against an independent camera using recorded calibrationV1."""
from dataclasses import dataclass
from itertools import combinations

import cv2
import numpy as np


@dataclass
class Lens:
    matrix: np.ndarray
    distortion: np.ndarray
    rotation: np.ndarray
    translation: np.ndarray

    @classmethod
    def from_camera(cls, camera):
        data = camera.get("calibrationV1")
        if not data:
            return None
        # Detector frames are often smaller than the calibration image.
        try:
            sx = camera["width"] / data["width"]
            sy = camera["height"] / data["height"]
            k = np.array([[data["fx"] * sx, 0, data["cx"] * sx],
                          [0, data["fy"] * sy, data["cy"] * sy], [0, 0, 1.]])
            d, r, t = (np.array(data[key], dtype=float)
                       for key in ("distortion", "rotation", "translation"))
            if (abs(sx / sy - 1) >= .012 or min(k[0, 0], k[1, 1]) <= 0
                    or d.shape != (5,) or t.shape != (3,) or r.shape != (3, 3)
                    or not all(np.isfinite(v).all() for v in (k, d, r, t))
                    or not np.allclose(r.T @ r, np.eye(3), atol=.003)
                    or np.linalg.det(r) <= 0):
                return None
        except (KeyError, TypeError, ValueError, ZeroDivisionError):
            return None
        return cls(k, d, r, t)

    def ray(self, xy):
        uv = cv2.undistortPoints(np.asarray(xy, float).reshape(1, 1, 2),
                                 self.matrix, self.distortion).ravel()
        direction = self.rotation.T @ np.r_[uv, 1.]
        return -self.rotation.T @ self.translation, direction / np.linalg.norm(direction)

    def project(self, point):
        if (self.rotation @ point + self.translation)[2] <= 0:
            return None
        pixel, _ = cv2.projectPoints(np.asarray(point, float).reshape(1, 3), self.rotation,
                                     self.translation, self.matrix, self.distortion)
        return pixel.ravel() if np.isfinite(pixel).all() else None


def reproject(lenses, predictions, held_out):
    """Least squares distance to rays. Never use the target ray to solve or reject."""
    rays = [lens.ray(predictions[key]) for key, lens in lenses.items()
            if key != held_out and lens is not None and key in predictions]
    if not any(abs(a @ b) < .98 and np.linalg.norm(o - p) > .20
               for (o, a), (p, b) in combinations(rays, 2)):
        return None
    planes = [np.eye(3) - np.outer(d, d) for _, d in rays]
    lhs = sum(planes)
    if not np.isfinite(lhs).all():
        return None
    point = np.linalg.solve(lhs, sum(m @ o for m, (o, _) in zip(planes, rays)))
    if any(not .32 < (point - o) @ d < 15 for o, d in rays):
        return None
    return lenses[held_out].project(point)
