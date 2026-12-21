"""Physical definitions shared by the printable artwork and offline solver."""
import cv2 as cv

DICTIONARY = cv.aruco.getPredefinedDictionary(cv.aruco.DICT_4X4_50)
BOARD = cv.aruco.CharucoBoard((6, 8), 0.030, 0.022, DICTIONARY)
MARKER_ID = 42
MARKER_MM = 170
