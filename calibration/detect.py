"""Use exactly the same corner and size checks during capture and final solve."""
from dataclasses import dataclass
from pathlib import Path

import cv2 as cv
import numpy as np

from patterns import BOARD, DICTIONARY, MARKER_ID


@dataclass
class Detection:
    size: tuple[int, int]
    points: np.ndarray
    object_points: np.ndarray | None = None


cv.setNumThreads(2)
_lens = cv.aruco.CharucoDetector(BOARD)
_settings = cv.aruco.DetectorParameters()
_settings.cornerRefinementMethod = cv.aruco.CORNER_REFINE_SUBPIX
_settings.minMarkerPerimeterRate = 0.02
_room = cv.aruco.ArucoDetector(DICTIONARY, _settings)


def detect(path: Path, lens: bool) -> Detection | None:
    # imdecode reads filenames containing characters outside the Windows code page.
    try:
        image = cv.imdecode(np.frombuffer(path.read_bytes(), np.uint8),
                            cv.IMREAD_GRAYSCALE | cv.IMREAD_IGNORE_ORIENTATION)
        if image is None:
            return None
        h, w = image.shape
        if lens:
            corners, ids, *_ = _lens.detectBoard(image)
            if ids is None or len(ids) < 12:
                return None
            area = cv.contourArea(cv.convexHull(corners))
            if area < 0.03 * w * h:
                return None
            objects = BOARD.getChessboardCorners()[ids.ravel()]
            if np.ptp(objects[:, 0]) < 0.059 or np.ptp(objects[:, 1]) < 0.059:
                return None
            return Detection((w, h), corners.reshape(-1, 2), objects)

        corners, ids, _ = _room.detectMarkers(image)
        if ids is None:
            return None
        indices = np.flatnonzero(ids.ravel() == MARKER_ID)
        if len(indices) != 1:
            return None
        points = corners[indices[0]].reshape(4, 2)
        lengths = np.linalg.norm(np.roll(points, 1, axis=0) - points, axis=1)
        area = cv.contourArea(points)
        # A tiny tag or a sharp slant gives too little support for its corners.
        if lengths.min() < 14 or area < 19 ** 2 or area / lengths.max() < 12:
            return None
        if points.min() < 5 or np.any(points > np.array([w, h]) - 6):
            return None
        return Detection((w, h), points)
    except (OSError, cv.error):
        return None
