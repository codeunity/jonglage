"""Reproduce the two vector A4 pages and a support-free clip for a rigid board."""
from pathlib import Path
import struct

import cv2 as cv
import numpy as np
from reportlab.lib.colors import HexColor
from reportlab.lib.pagesizes import A4
from reportlab.lib.units import mm
from reportlab.pdfgen.canvas import Canvas

from patterns import BOARD, DICTIONARY, MARKER_ID, MARKER_MM

HERE = Path(__file__).resolve().parent
INK, BLUE, GREY = "#13253C", "#007260", "#44576B"


def vector(pdf, image, x, y, width, height):
    """Only edges from the actual OpenCV target, preserved as vector rectangles."""
    rows, cols = image.shape
    change = np.flatnonzero(np.any(image[1:] != image[:-1], axis=1)) + 1
    pdf.setFillColorRGB(0, 0, 0)
    path = pdf.beginPath()
    for top, bottom in zip([0, *change], [*change, rows]):
        mask = np.pad(image[top] == 0, 1)
        runs = np.flatnonzero(mask[1:] != mask[:-1]).reshape(-1, 2)
        for start, end in runs:
            path.rect(x + width * start / cols, y + height * (1 - bottom / rows),
                      width * (end - start) / cols, height * (bottom - top) / rows)
    pdf.drawPath(path, stroke=0, fill=1)


def artwork():
    pdf = Canvas(str(HERE / "Jonglage-A4.pdf"), pagesize=A4, invariant=True)
    pdf.setTitle("Jonglage    /    A4 calibration board")
    pdf.setAuthor("Jonglage")

    def label(x, y, text, size=9, color=INK, bold=False, anchor="left"):
        pdf.setFillColor(HexColor(color))
        pdf.setFont("Helvetica-Bold" if bold else "Helvetica", size / mm)
        draw = {"left": pdf.drawString, "center": pdf.drawCentredString,
                "right": pdf.drawRightString}[anchor]
        draw(x, y, text)

    def header(side, title, size):
        pdf.scale(mm, mm)
        label(15, 281, "JONGLAGE", 13, BLUE, True)
        label(53, 281, side + "    /    " + title, 13, INK, True)
        label(195, 281, size, 9, GREY, anchor="right")
        # A check for printer scaling, placed well clear of board corners.
        pdf.setStrokeColor(HexColor(INK))
        pdf.setLineWidth(0.25)
        pdf.line(15, 16, 115, 16)
        for i in range(11):
            pdf.line(15 + i * 10, 16, 15 + i * 10, 16 + (4 if i % 5 == 0 else 2))
        label(15, 10.5, "100 mm", bold=True)
        label(195, 16.8, "PRINT AT 100%   /   A4", 9, INK, True, "right")
        label(195, 10.5, "Measure the line before use.", 8, GREY, anchor="right")

    header("01", "LENS", "ChArUco     /     30 mm squares")
    vector(pdf, BOARD.generateImage((1080, 1440)), 15, 28.5, 180, 240)
    pdf.showPage()
    header("02", "ROOM", "ArUco 42     /     170 mm square")
    pdf.setStrokeColor(HexColor(BLUE))
    pdf.setLineWidth(1)
    pdf.lines([(105, 259, 105, 271), (100, 266, 105, 271), (110, 266, 105, 271)])
    label(105, 251, "POINT TO THE BACK OF THE ROOM", 10, BLUE, True, "center")
    marker = cv.aruco.generateImageMarker(DICTIONARY, MARKER_ID, 6)
    vector(pdf, marker, (210 - MARKER_MM) / 2, (297 - MARKER_MM) / 2,
           MARKER_MM, MARKER_MM)
    label(105, 46, "Floor reference", 11, INK, True, "center")
    label(105, 39, "Place this side face up at the centre of play. Keep all four corners visible.",
          9, GREY, anchor="center")
    pdf.showPage()
    pdf.save()


def stand(slot=6.0):
    """Millimetres. Extrude a closed ribbed channel along X. Print two."""
    a = slot / 2
    if not 1 <= a <= 7:
        raise ValueError("Slot width must be 2 to 14 mm")
    section = [(-60, 0), (60, 0), (60, 4), (a+9, 4), (a+3, 24),
               (a, 24), (a, 4), (-a, 4), (-a, 24), (-a-3, 24),
               (-a-9, 4), (-60, 4)]
    pts = np.array([(x, y + 60, z) for x in (0, 26) for y, z in section], float)
    caps = [(0, 1, 2), (0, 2, 3), (0, 3, 6), (0, 6, 7), (0, 7, 10),
            (0, 10, 11), (6, 3, 4), (6, 4, 5), (10, 7, 8), (10, 8, 9)]
    triangles = [(k, j, i) for i, j, k in caps]
    triangles += [(i+12, j+12, k+12) for i, j, k in caps]
    for i in range(12):
        j = (i+1) % 12
        triangles.extend([(i, j, j+12), (i, j+12, i+12)])
    with (HERE / f"Board-foot-{slot:g}mm.stl").open("wb") as file:
        file.write(struct.pack("<80sI", b"Jonglage calibration board support (mm)", len(triangles)))
        for face in triangles:
            p, q, r = pts[list(face)]
            normal = np.cross(q-p, r-p)
            normal /= np.linalg.norm(normal)
            file.write(struct.pack("<12fH", *normal, *p, *q, *r, 0))


if __name__ == "__main__":
    artwork()
    stand()
