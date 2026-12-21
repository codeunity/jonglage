"""Exploratory colour estimates from replay clicks. Never change the live detector."""
import cv2 as cv
import numpy as np


def _offset(hues, center):
    return (hues - center + 180) % 360 - 180


def _center(hues):
    # Find the densest colour neighbourhood, then unwrap only that group.
    # A red ball can straddle 0 degrees. Each observation has one vote.
    counts = np.bincount(np.rint(hues).astype(int) % 360, minlength=360)
    votes = np.convolve(np.pad(counts, 18, mode="wrap"), np.ones(37), mode="valid")
    peak = int(votes.argmax())
    offsets = _offset(hues, peak)
    return round(float(peak + np.median(offsets[np.abs(offsets) <= 18.5])), 1) % 360


def sample(frame, x, y):
    """Keep only scalar statistics. Never retain a patch or click coordinates."""
    if (not isinstance(frame, np.ndarray) or frame.shape != (720, 1280, 3)
            or frame.dtype != np.uint8
            or not all(isinstance(v, (int, np.integer)) for v in (x, y))
            or not (3 <= x < 1277 and 67 <= y < 717)):
        return {}
    x, y = int(x), int(y)
    left, top = max(x - 36, 0), max(y - 36, 64)
    region = frame[top:y + 37, left:x + 37].astype(np.float32) / 255
    hue, saturation, value = cv.split(cv.cvtColor(region, cv.COLOR_BGR2HSV))
    chroma = saturation * value
    valid = (saturation >= .48) & (value >= .14) & (chroma >= .1)
    dy, dx = np.ogrid[:hue.shape[0], :hue.shape[1]]
    distance = (dy + top - y) ** 2 + (dx + left - x) ** 2
    # No radius is assumed from a click. A small core limits background bleed
    # on compressed phone tiles, while allowing a highlight on the exact centre.
    core = distance <= 9
    colors = hue[core & valid]
    if len(colors) < 18:
        return {}
    center = _center(colors)
    error = np.abs(_offset(hue, center))
    matching = valid & (error <= 18)
    inside = matching & core
    support = int(inside.sum())
    if support < 18 or matching[distance <= 4].sum() < 7:
        return {}
    # Abstain when the click blends into a larger field of the same colour.
    surround = (distance >= 24 ** 2) & (distance <= 36 ** 2)
    quality = float(inside[core].mean() * (1 - matching[surround].mean()))
    if quality < .45:
        return {}
    return dict(hue=center, chroma=round(float(np.median(chroma[inside])), 3),
                spread=round(float(np.percentile(error[inside], 90)), 1),
                support=support, quality=round(quality, 3))


def _usable(item):
    limits = {"hue": (0, 359.9), "support": (18, 29), "quality": (.45, 1),
              "chroma": (.1, 1), "spread": (0, 18)}
    return isinstance(item, dict) and type(item.get("support")) is int and all(
        type(item.get(k)) in (int, float) and lo <= item[k] <= hi
        for k, (lo, hi) in limits.items())


def summarize(answers):
    """Return a practice baseline in tracker degrees, or abstain on weak evidence."""
    cues = [a for a in answers if isinstance(a, dict) and a.get("kind") == "ball"]
    clicks = [a.get("sample") for a in cues if a.get("answer") == "visible"]
    good = [item for item in clicks if _usable(item)]
    if len(good) < 3:
        return {}
    hues = np.array([item["hue"] for item in good])
    center = _center(hues)
    errors = np.abs(_offset(hues, center))
    group = [item for item, e in zip(good, errors) if e <= 18]
    if len(group) < 3 or 3 * len(group) < 2 * len(clicks):
        return {}
    spread = errors[errors <= 18] + [item["spread"] for item in group]
    tolerance = float(np.percentile(spread, 90)) + 4
    if tolerance > 26:
        return {}
    return dict(hue=center, tolerance=round(max(8, tolerance), 1), unit="degrees",
                support=len(group), visible=len(clicks),
                hidden=sum(a.get("answer") == "hidden" for a in cues),
                quality=round(float(np.median([item["quality"] for item in group])), 3),
                chroma=round(float(np.median([item["chroma"] for item in group])), 3))
