"""Optional replay suggestions and measurements for freely chosen actions.
Recorded calls can nominate a moment. They never supply a human answer
or a feature for the practice classifiers.
"""
from array import array
from bisect import bisect_left
from collections import Counter
from dataclasses import dataclass, field
from math import hypot, isfinite

import cv2 as cv

import storage


FEATURES = ("views", "confidence", "x", "y", "radius", "approachX", "approachY",
            "departureX", "departureY", "gapBefore", "gapAfter", "verticalSpread",
            "hand", "head", "knee", "foot", "torso", "preview")
REACTION_FEATURES = ("faceDistance", "faceHeight", "groinDistance", "hipOffsetX", "hipOffsetY",
                     "pelvisWidth", "kneesVisible", "kneesDown", "raisedFoot", "thighDistance",
                     "kneeDistance", "footDistance", "handDistance", "torsoBallRatio", "poseAgeMs",
                     "faceViews", "groinViews")
MAX_MEASUREMENTS = 36_000  # 30 minutes at the desktop recorder's 20 fps.
ENDS = {"floor", "hand", "lost", "reset", "retrieved"}
TOUCH_PRIORITY = {"unknown": 6, "toss": 5, "lift": 5, "repeat": 4, "ignored": 3, "count": 2}
JOINTS = ((15, 16, 19, 20), (0, 7, 8), (25, 26), (27, 28, 31, 32), (11, 12, 23, 24))
REASONS = {"reset": "Check the round ending", "touch": "Check this touch",
           "upper": "Check the high ball", "body": "Check where it hit",
           "face": "Check the head contact", "groin": "Check the lower-body contact",
           "ball": "Help locate the ball"}


def _finite(x):
    return type(x) in (int, float) and isfinite(x)


def _landmarks(people):
    # Keep visible joint positions only for this scan. No identities or shirts.
    for player in people:
        joints = player.get("landmarks") if isinstance(player, dict) else None
        if not isinstance(joints, list) or len(joints) != 33:
            continue
        visible = tuple((p["x"], p["y"]) if (
            isinstance(p, dict) and _finite(p.get("visibility")) and p["visibility"] >= .45
            and _finite(p.get("x")) and _finite(p.get("y"))) else None for p in joints)
        legs = all(visible[i] and joints[i]["visibility"] >= .48 for i in range(23, 27))
        forward = any(_finite(p.get("z")) and p["z"] <= -.23
                      for p in joints[25:27] if isinstance(p, dict))
        yield visible, legs, forward


def _geometry(person, aspect, ball, age):
    """Same-camera distances, scaled like Game::contact. No decision inputs."""
    joints, legs, forward = person
    _, x, y, radius, _, _ = ball
    if not all(joints[i] for i in (11, 12, 23, 24)):
        return None
    # Check the torso before building the full skeleton for a distant player.
    # Both dimensions use units of image width.
    hx = ((joints[23][0] - x) + (joints[24][0] - x)) * .5
    hy = ((joints[23][1] - y) * aspect + (joints[24][1] - y) * aspect) * .5
    sx = ((joints[11][0] - x) + (joints[12][0] - x)) * .5
    sy = ((joints[11][1] - y) * aspect + (joints[12][1] - y) * aspect) * .5
    scale = hypot(hx - sx, hy - sy)
    ratio = scale / radius
    if (scale < .035 * aspect or hy - sy < .2 * scale or not 2.5 <= ratio <= 17
            or abs(hx) > 1.9 * scale + 3 * radius):
        return None
    p = [(q[0] - x, (q[1] - y) * aspect) if q else None for q in joints]

    def distance(indices, reach, segment=False):
        best = 12.
        for i in indices:
            if not p[i]:
                continue
            dx, dy = p[i]
            if segment and p[i - 2]:
                u, v = p[i - 2][0] - dx, p[i - 2][1] - dy
                t = max(0., min(1., -(u * dx + v * dy) / max(1e-8, u * u + v * v)))
                dx, dy = dx + t * u, dy + t * v
            best = min(best, hypot(dx, dy) / (radius + scale * reach))
        return best

    face = [q[1] for q in p[:11] if q]
    feet = [q[1] for q in p[27:] if q]
    down = legs and not forward and all(p[i][1] > hy + .46 * scale for i in (25, 26))
    raised = bool(feet) and max(feet) > hy + scale and max(feet) - min(feet) > .29 * scale
    return [distance(range(11), .17), -sum(face) / len(face) / scale if face else 12.,
            hypot(hx, hy + .12 * scale) / (radius + .06 * scale), abs(hx) / scale, -hy / scale,
            abs(p[23][0] - p[24][0]) / scale, legs, down, raised,
            distance((25, 26), .15, True), distance((25, 26), .15),
            distance(range(27, 33), .13, True), distance(range(15, 23), .12), ratio, age]


def _reactions(tracks, t):
    measured = []
    for track in tracks:
        ball = track.near(t, 110)
        if not ball or not track.poses:
            continue
        i = bisect_left(track.pose_times, ball[0])
        at, people = min(track.poses[max(0, i - 1):i + 1], key=lambda sample: abs(sample[0] - ball[0]))
        age = abs(at - ball[0])
        if age > 230:
            continue
        bodies = [g for person in people if (g := _geometry(person, track.aspect, ball, age))]
        if bodies:
            # Keep each participant's hips, knees and shoulders together.
            measured.append(min(bodies, key=lambda g: min(g[0], g[2], *g[9:13])))
    if not measured:
        return []
    # The nearest relevant anatomy wins. Other views can supply conflicting
    # evidence, e.g. a raised boot crossing another camera's pelvis projection.
    best = min(measured, key=lambda g: min(g[0], g[2]) + g[14] / 340)
    values = best[:8] + [any(g[8] for g in measured)]
    values.extend(min(g[i] for g in measured) for i in range(9, 13))
    values.extend((best[13], best[14], sum(g[1] != 12. for g in measured), len(measured)))
    return [float(max(-12., min(12., v))) if i < 13 else float(v) for i, v in enumerate(values)]


@dataclass
class Track:
    aspect: float
    balls: list = field(default_factory=list)
    times: list = field(default_factory=list)
    pose: tuple = (-1000, ())
    poses: list = field(default_factory=list)
    pose_times: list = field(default_factory=list)

    def observe(self, t, value):
        x, y, r, c = (value.get(k) for k in ("x", "y", "r", "confidence"))
        if (all(map(_finite, (x, y, r, c))) and 0 <= x <= 1 and 0 <= y <= 1
                and .002 <= r <= .2 and .35 <= c <= 1):
            pose_at, joints = self.pose
            self.balls.append((t, x, y, r, c, joints if abs(t - pose_at) <= 230 else ()))

    def finish(self):
        self.balls.sort(key=lambda b: b[0])
        self.times = [b[0] for b in self.balls]
        self.poses.sort(key=lambda p: p[0])
        self.pose_times = [p[0] for p in self.poses]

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
        for person, _, _ in joints:
            for group, indices in enumerate(JOINTS):
                for i in indices:
                    if person[i]:
                        u, v = person[i]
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


def _cue(t, kind, features, reaction=None):
    cue = dict(ms=t, kind=kind, features=features, reason=REASONS[kind])
    if reaction:
        cue["reactionFeatures"] = reaction
    return cue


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


def _index(contexts, media, tracks):
    """Keep only numeric measurements, independent of calls and suggestions."""
    # A phone can reconnect many times. Exclude inactive track segments
    # without changing the observation window used for any camera.
    spans = [(t.times[0] - 125, t.times[-1] + 125, t) for t in tracks if t.times]
    if not spans:
        return
    # Most recordings fit at native frame rate. Bound memory on unusually
    # long clips, and never reach far across an unobserved gap to fill a mark.
    times = media.times
    stride = max(1, (len(times) + MAX_MEASUREMENTS - 1) // MAX_MEASUREMENTS)
    for i in range(0, len(times), stride):
        ms = times[i]
        active = [t for start, end, t in spans if start <= ms <= end]
        f = _features(active, ms)
        if not f[0]:
            contexts[ms] = None
            continue
        # Packed doubles keep full precision without retaining landmarks,
        # camera data, full frame arrays or a collection of Python floats.
        item = dict(features=array("d", f))
        if reaction := _reactions(active, ms):
            item["reactionFeatures"] = array("d", reaction)
        contexts[ms] = item


def measure(contexts, ms):
    """Return measurements at the viewed moment. Keep the person's timestamp."""
    item = contexts.get(ms)
    if ms not in contexts and contexts:
        nearest = min(contexts, key=lambda t: abs(ms - t))
        if abs(ms - nearest) <= 50:
            item = contexts[nearest]
    result = dict(ms=ms, features=list(item["features"]) if item else [])
    if item and item.get("reactionFeatures"):
        result["reactionFeatures"] = list(item["reactionFeatures"])
    return result


def _possible_hit(g):
    if not g or g[14] > 145 or not 4 <= g[13] <= 14:
        return None
    face, height, groin, side, below, width, legs, down, raised, thigh, knee, foot, hand = g[:13]
    if face < .9 and abs(height) < .3 and min(foot, hand) > .85:
        return "face"
    if (groin < .85 and side < .13 and .015 < below < .235 and width > .18
            and down and not raised and min(foot, hand, knee) > .9):
        return "groin"
    # Deliberately include close thigh-vs-pelvis projections. A classifier
    # also needs examples where the player says the special sound was wrong.
    if (groin < 1.35 and side < .22 and -.03 < below < .32 and width > .18
            and legs and thigh < 1.1 and min(foot, hand, knee) > .6):
        return "groin"
    return None


def _schedule(tracks, decisions, stops, duration, effects):
    extras = []
    limit = max(1, duration // 22000) if duration >= 12000 or effects else 0
    called = sorted(t for t, _ in decisions)
    candidates = []
    for t, kind in decisions:
        if t in effects:
            candidates.append((t, effects[t], 100))
        elif kind == "ceiling":
            candidates.append((t, "upper", 6))
        elif kind in TOUCH_PRIORITY:
            candidates.append((t, "touch", TOUCH_PRIORITY[kind]))
    for track in tracks:
        for t, kind in track.candidates():
            if kind == "ball" or not _near(called, t, 250):
                candidates.append((t, kind, 4 if kind == "ball" else 5))
    for t, kind, priority in candidates:
        f = _features(tracks, t)
        reaction = _reactions(tracks, t) if kind != "ball" else []
        if t in effects and kind == effects[t]:
            # A rare impact can be followed immediately by a drop. Keep both
            # questions in order. Even a missing pose can merit a human check.
            extras.append((priority, _cue(t, kind, f if reaction else [], reaction)))
            continue
        if t < 2800 or t > duration - 2400 or _near(stops, t, 1800):
            continue
        if not f[0]:
            continue
        views, confidence = f[:2]
        movement = max(abs(x) for x in f[5:9])
        spread = f[11]
        closest_body = min(f[13:17])  # Head, knee, foot or torso.
        if confidence >= .6 and movement >= 1 and (possible := _possible_hit(reaction)):
            extras.append((7, _cue(t, possible, f, reaction)))
        near_leg = bool(reaction) and min(reaction[9:12]) < 1
        if kind == "touch" and (closest_body < 2.4 or near_leg) and confidence >= .6 and movement >= 1:
            extras.append((5, _cue(t, "body", f, reaction)))
        if (views >= 2 and spread > 4) or (confidence < .6 and views == 1):
            extras.append((4.5, _cue(t, "ball", f)))
        extras.append((priority, _cue(t, kind, f, reaction)))
    # Keep suggestions sparse and varied, with priority for rare contacts.
    selected, counts = [], Counter()
    while extras and len(selected) < limit:
        _, cue = max(extras, key=lambda it: (it[0] - counts[it[1]["kind"]] * 1.5, -it[1]["ms"]))
        selected.append(cue)
        counts[cue["kind"]] += 1
        extras = [e for e in extras if abs(e[1]["ms"] - cue["ms"]) >= 19000]
    return selected


def select(media, *, contexts=None):
    if contexts is not None:
        contexts.clear()
    if media.legacy and media.movie == media.path:
        return [], [], _preview(media)
    points, stops, decisions = [], set(), []
    effects = {}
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
            if row.get("effect") in ("face", "groin"):
                effects[ms] = row["effect"]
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
                if track.pose[1]:
                    track.poses.append(track.pose)
    stops = sorted(stops)
    for track in tracks:
        track.finish()
    prompts = [_cue(t, "reset", _features(tracks, t)) for t in stops]
    prompts.extend(_schedule(tracks, decisions, stops, media.duration, effects))
    if contexts is not None:
        _index(contexts, media, tracks)
    return sorted(points), stops, sorted(prompts, key=lambda p: p["ms"])
