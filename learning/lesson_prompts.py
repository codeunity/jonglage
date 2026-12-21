"""Sparse questions for a single viewing. Saved calls can nominate a moment,
but never supply a human answer or a feature for the practice classifiers.
"""
from bisect import bisect_left
from collections import Counter
from dataclasses import dataclass, field
from math import hypot, isfinite

import cv2 as cv

import storage


FEATURES = ("views", "confidence", "x", "y", "radius", "approachX", "approachY",
            "departureX", "departureY", "gapBefore", "gapAfter", "verticalSpread",
            "hand", "head", "knee", "foot", "torso", "preview")
ENDS = {"floor", "hand", "lost", "reset", "retrieved"}
TOUCH_PRIORITY = {"unknown": 6, "toss": 5, "lift": 5, "repeat": 4, "ignored": 3, "count": 2}
JOINTS = ((15, 16, 19, 20), (0, 7, 8), (25, 26), (27, 28, 31, 32), (11, 12, 23, 24))
REASONS = {"reset": "Check the round ending", "touch": "Check this touch",
           "upper": "Check the high ball", "body": "Check where it hit",
           "ball": "Help locate the ball"}


def _finite(x):
    return type(x) in (int, float) and isfinite(x)


def _landmarks(people):
    # Keep only useful, visible joint positions. No identities or shirt colours.
    for player in people:
        joints = player.get("landmarks") if isinstance(player, dict) else None
        if not isinstance(joints, list) or len(joints) != 33:
            continue
        for group, indices in enumerate(JOINTS):
            for i in indices:
                p = joints[i]
                if (isinstance(p, dict) and _finite(p.get("visibility")) and p["visibility"] >= .45
                        and _finite(p.get("x")) and _finite(p.get("y"))):
                    yield group, p["x"], p["y"]


@dataclass
class Track:
    aspect: float
    balls: list = field(default_factory=list)
    times: list = field(default_factory=list)
    pose: tuple = (-1000, ())

    def observe(self, t, value):
        x, y, r, c = (value.get(k) for k in ("x", "y", "r", "confidence"))
        if (all(map(_finite, (x, y, r, c))) and 0 <= x <= 1 and 0 <= y <= 1
                and .002 <= r <= .2 and .35 <= c <= 1):
            pose_at, joints = self.pose
            self.balls.append((t, x, y, r, c, joints if abs(t - pose_at) <= 230 else ()))

    def finish(self):
        self.balls.sort(key=lambda b: b[0])
        self.times = [b[0] for b in self.balls]

    def near(self, t, tolerance):
        i = bisect_left(self.times, t)
        if i and (i == len(self.times) or t - self.times[i - 1] <= self.times[i] - t):
            i -= 1
        if i < len(self.times) and abs(self.times[i] - t) <= tolerance:
            return self.balls[i]

    def context(self, t):
        current = self.near(t, 125)
        if current is None:
            return None
        at, x, y, radius, confidence, joints = current
        distances = [12.] * len(JOINTS)
        for group, u, v in joints:
            d = hypot(u - x, (v - y) * self.aspect) / radius
            distances[group] = min(d, distances[group])
        # Motion over ~140 ms in ball radii. Clamp jumps at camera occlusions.
        motion, gaps = [], []
        for direction in (-1, 1):
            other = self.near(at + direction * 140, 80)
            if other is None:
                motion.extend((0., 0.))
                gaps.append(1.)
            else:
                dt = other[0] - at
                for delta in (other[1] - x, (other[2] - y) * self.aspect):
                    motion.append(max(-20., min(20., delta * 140 / (dt * radius))))
                gaps.append(abs(dt) / 250)
        return [confidence, x, y, radius, *motion, *gaps], distances

    def candidates(self):
        """Find reversals even when no referee call exists; ignore ordinary apices."""
        for i in range(1, len(self.balls) - 1):
            at, x, y, r, c, _ = self.balls[i]
            left, right = self.balls[i - 1], self.balls[i + 1]
            if c < .55:
                continue
            if 220 <= at - left[0] <= 900 and right[0] - at < 130:
                # Ask on reacquisition, when the ball is visible again.
                if abs(left[2] - y) * self.aspect + abs(left[1] - x) > r:
                    yield at, "ball"
            if max(at - left[0], right[0] - at) > 140:
                continue
            bottom = left[2] < y >= right[2]
            top = left[2] > y <= right[2] and y < .35
            if not (bottom or top):
                continue
            before, after = self.near(at - 140, 65), self.near(at + 140, 65)
            if before and after:
                strength = min((y - p[2]) * self.aspect / r * (1 if bottom else -1)
                               for p in (before, after))
                if strength >= (1.2 if bottom else 1.8):
                    yield at, "touch" if bottom else "upper"


def _features(tracks, t, preview=False):
    views = [point for track in tracks if (point := track.context(t)) is not None]
    if not views:
        return [0.] * 9 + [1., 1., 0.] + [12.] * len(JOINTS) + [float(preview)]
    # Coordinates are local to each camera. Never average raw image positions
    # across views or compare landmarks from one camera with another's ball.
    primary = max((v for v, _ in views), key=lambda v: v[0] - .15 * sum(v[-2:]))
    speed = [v[5] + v[7] for v, _ in views]
    nearest = [min(group) for group in zip(*(d for _, d in views))]
    return list(map(float, [len(views), *primary, max(speed) - min(speed), *nearest, preview]))


def _cue(t, kind, features):
    return dict(ms=t, kind=kind, features=features, reason=REASONS[kind])


def _moving_blue(image):
    # A proposal on an old browser mosaic, never an automatic ball label.
    frame = cv.resize(image, (640, 360), interpolation=cv.INTER_AREA)
    hsv = cv.cvtColor(frame, cv.COLOR_BGR2HSV)
    mask = cv.inRange(hsv, (90, 110, 50), (116, 255, 255))
    mask[:48] = 0
    for contour in cv.findContours(mask, cv.RETR_EXTERNAL, cv.CHAIN_APPROX_SIMPLE)[0]:
        (x, y), radius = cv.minEnclosingCircle(contour)
        if 3.5 <= radius <= 30:
            fill = cv.contourArea(contour) / (3.141593 * radius ** 2)
            if fill >= .5:
                yield x / 640, y / 360, radius / 640, min(1., fill)


def _preview(media):
    """No tracking log. Ask once about visible movement, never about a guessed kick."""
    if media.duration < 12_000 or not len(media.times):
        return []
    try:
        for target in (min(7000, media.duration // 3), min(17_000, media.duration * 2 // 3)):
            previous, prior_time = [], -1000
            i = bisect_left(media.times, target)
            for j in range(i, min(i + 16, len(media.times))):
                ms = media.times[j]
                if ms - prior_time < 70:
                    continue
                current = list(_moving_blue(media.frame(j)))
                if ms - prior_time <= 220:
                    for x, y, r, c in current:
                        near = [(hypot(x - u, (y - v) * 9 / 16) / r, u, v, s, q)
                                for u, v, s, q in previous if .6 < r / s < 1.6]
                        if near and .6 <= min(near)[0] <= 8:
                            _, u, v, s, q = min(near)
                            track = Track(9 / 16)
                            track.balls = [(prior_time, u, v, s, q, ()), (ms, x, y, r, c, ())]
                            track.finish()
                            return [_cue(ms, "ball", _features([track], ms, preview=True))]
                previous, prior_time = current, ms
    except (ValueError, cv.error, OSError):
        pass  # An optional seek failure must not block sequential review.
    return []


def _near(times, t, radius):
    i = bisect_left(times, t - radius)
    return i < len(times) and times[i] <= t + radius


def _schedule(tracks, decisions, stops, duration):
    extras = []
    limit = max(1, duration // 22000) if duration >= 12000 else 0
    if not limit:
        return []
    called = sorted(t for t, _ in decisions)
    candidates = []
    for t, kind in decisions:
        if kind == "ceiling":
            candidates.append((t, "upper", 6))
        elif kind in TOUCH_PRIORITY:
            candidates.append((t, "touch", TOUCH_PRIORITY[kind]))
    for track in tracks:
        for t, kind in track.candidates():
            if kind == "ball" or not _near(called, t, 250):
                candidates.append((t, kind, 4 if kind == "ball" else 5))
    for t, kind, priority in candidates:
        if t < 2800 or t > duration - 2400 or _near(stops, t, 1800):
            continue
        f = _features(tracks, t)
        if not f[0]:
            continue
        views, confidence = f[:2]
        movement = max(abs(x) for x in f[5:9])
        spread = f[11]
        closest_body = min(f[13:17])  # Head, knee, foot or torso.
        if kind == "touch" and closest_body < 2.4 and confidence >= .6 and movement >= 1:
            extras.append((5, _cue(t, "body", f)))
        if (views >= 2 and spread > 4) or (confidence < .6 and views == 1):
            extras.append((4.5, _cue(t, "ball", f)))
        extras.append((priority, _cue(t, kind, f)))
    # Prefer different useful questions over repeatedly asking about the same
    # issue. One extra pause at most every 19 seconds, away from round ends.
    selected, counts = [], Counter()
    while extras and len(selected) < limit:
        _, cue = max(extras, key=lambda it: (it[0] - counts[it[1]["kind"]] * 1.5, -it[1]["ms"]))
        selected.append(cue)
        counts[cue["kind"]] += 1
        extras = [e for e in extras if abs(e[1]["ms"] - cue["ms"]) >= 19000]
    return selected


def select(media):
    if media.legacy and media.movie == media.path:
        return [], [], _preview(media)
    points, stops, decisions = [], set(), []
    cameras, tracks = {}, []
    for row in storage.rows(media.path):
        typ = row.get("type")
        camera = row.get("camera")
        if typ in ("camera", "ball", "pose") and not isinstance(camera, (str, int)):
            continue
        if typ == "camera":
            w, h = row.get("width", 480), row.get("height", 270)
            if _finite(w) and _finite(h) and w > 0 and .1 <= h / w <= 10:
                cameras[camera] = Track(h / w)
                tracks.append(cameras[camera])
            continue
        t = row.get("time", row.get("at"))
        if not _finite(t):
            continue
        ms = round(t - media.start)
        if not 0 <= ms < media.duration:
            continue
        if typ == "decision" and isinstance(row.get("kind"), str):
            kind = row.get("kind")
            decisions.append((ms, kind))
            if kind == "count":
                points.append(ms)
            elif kind in ENDS:
                stops.add(ms)
        elif typ in ("ball", "pose") and camera in cameras and row.get("value"):
            track = cameras[camera]
            if typ == "ball" and isinstance(row["value"], dict):
                track.observe(ms, row["value"])
            elif typ == "pose" and isinstance(row["value"], list):
                track.pose = ms, tuple(_landmarks(row["value"]))
    stops = sorted(stops)
    for track in tracks:
        track.finish()
    prompts = [_cue(t, "reset", _features(tracks, t)) for t in stops]
    prompts.extend(_schedule(tracks, decisions, stops, media.duration))
    return sorted(points), stops, sorted(prompts, key=lambda p: p["ms"])
