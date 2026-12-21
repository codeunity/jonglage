"""Research-only association and foul classification at manually timed events."""
import argparse
from collections import defaultdict
from dataclasses import dataclass
import json

import numpy as np
from scipy.optimize import linear_sum_assignment
from sklearn.linear_model import LogisticRegression
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler

import annotations
from replay_support import ratio, sources
import storage
import train


WEIGHTS = (0., .5, 1.5, 3.)
CLASSES = ("contact", "hand", "floor")


@dataclass
class Body:
    center: np.ndarray
    scale: float
    color: np.ndarray | None
    joints: np.ndarray

    @classmethod
    def measured(cls, player, size):
        points = player["landmarks"]
        if len(points) != 33:
            return None
        xy = np.array([[p["x"], p["y"]] for p in points]) * size
        xy[[p["visibility"] < .45 for p in points]] = np.nan
        shoulders, hips = xy[11:13].mean(axis=0), xy[23:25].mean(axis=0)
        scale = np.linalg.norm(hips - shoulders)
        if not np.isfinite(scale) or scale < .035 * size[1]:
            return None
        shirt = player.get("shirt") or (player.get("appearance") or {}).get("shirt")
        color = None if shirt is None else np.asarray(shirt, float) / 255.
        return cls((hips + shoulders) / 2, scale, color, xy)

    def distances(self, ball):
        x, y, radius = ball
        d = np.linalg.norm(self.joints - [x, y], axis=1) / radius
        d = np.nan_to_num(d, nan=12.).clip(0, 12)
        feet = self.joints[27:, 1]
        level = (np.nanmax(feet) - y) / radius - 1 if np.isfinite(feet).any() else 12.
        return np.array([min(d[15:23]), min(min(d[:15]), min(d[23:])), min(d[27:]),
                         np.clip(level, -12, 12), (self.center[1] - y) / self.scale])


class Tracks:
    """Associate camera-local torsos without trusting saved tracker IDs."""
    def __init__(self, weight):
        self.weight = weight
        self.tracks = {}
        self.next = 0

    def update(self, t, bodies):
        self.tracks = {k: v for k, v in self.tracks.items() if 0 <= t - v[0] <= 700}
        keys = list(self.tracks)
        costs = np.full((len(bodies), len(keys)), 1e5)
        for i, body in enumerate(bodies):
            for j, key in enumerate(keys):
                last, previous = self.tracks[key]
                scale = (body.scale + previous.scale) / 2
                distance = np.linalg.norm(body.center - previous.center) / scale
                if distance > .85 + (t - last) / 210:
                    continue
                cost = distance + abs(np.log(body.scale / previous.scale))
                if body.color is not None and previous.color is not None:
                    cost += self.weight * np.linalg.norm(body.color - previous.color)
                costs[i, j] = cost
        assigned = {i: keys[j] for i, j in zip(*linear_sum_assignment(costs)) if costs[i, j] < 1e5}
        ids = []
        for i, body in enumerate(bodies):
            if i not in assigned:
                self.next += 1
                assigned[i] = self.next
            self.tracks[assigned[i]] = t, body
            ids.append(assigned[i])
        return ids


class Camera:
    def __init__(self, row):
        self.size = np.array([row["width"], row["height"]])
        self.trackers = [Tracks(weight) for weight in WEIGHTS]
        self.pose_at = self.ball_at = -np.inf
        self.bodies = []

    def observe(self, row):
        t, value = row["time"], row["value"]
        if row["type"] == "pose" and t > self.pose_at:
            self.pose_at = t
            self.bodies = [b for p in value if (b := Body.measured(p, self.size))]
            self.ids = [tracker.update(t, self.bodies) for tracker in self.trackers]
        elif row["type"] == "ball" and value and t > self.ball_at:
            if .002 <= value["r"] <= .20 and value["confidence"] >= .5:
                self.ball_at = t
                self.ball = (value["x"] * self.size[0], value["y"] * self.size[1],
                             value["r"] * self.size[0])

    def snapshot(self, t):
        if not self.bodies or not (0 <= t - self.pose_at <= 230 and 0 <= t - self.ball_at <= 100):
            return None
        distances = [b.distances(self.ball) for b in self.bodies]
        i = min(range(len(distances)), key=lambda j: min(distances[j][:2]))
        features = distances[i]
        ids = tuple(keys[i] for keys in self.ids) if min(features[:2]) <= 4 else None
        return features, ids


def measurements(path, times):
    """Consume native observations in processing order. Never use late packets."""
    cameras = {}

    def snapshot(t):
        return {key: data for key, camera in cameras.values()
                if (data := camera.snapshot(t)) is not None}

    pending = iter(sorted(set(times)))
    target = next(pending, None)
    if target is None:
        return
    for sequence, row in enumerate(storage.rows(path)):
        if row["type"] not in ("pose", "ball", "camera"):
            continue
        while target is not None and row["at"] > target:
            yield target, snapshot(target)
            target = next(pending, None)
        if target is None:
            return
        key = row["camera"]
        if row["type"] == "camera":
            # A new geometry/epoch gets a fresh identity namespace.
            cameras[key] = sequence, Camera(row)
        elif (key in cameras and target - 2000 <= row["time"] <= row["at"]
              and row["receivedAt"] <= row["at"]):
            cameras[key][1].observe(row)
    for t in (target, *pending):
        yield t, snapshot(t)


def assignment(left, right, index):
    votes = [left[k][index] == right[k][index] for k in left.keys() & right.keys()]
    margin = 2 * sum(votes) - len(votes)
    return None if margin == 0 else ("same" if margin > 0 else "changed")


def examples(records):
    fouls, pairs = [], []
    # The same source, timing, random-validation and exact native replay checks
    # as Team training. Stored decisions and scores never become predictors.
    for session, path, trace, windows in train.load(records):
        start = trace["start"]
        timed = [w for w in windows if w["timed"]]
        times = [start + e["ms"] for w in timed for e in w["events"]]
        observed = dict(measurements(path, times))
        for window in timed:
            previous = None
            for event in window["events"]:
                kind, ms = event["kind"], event["ms"]
                if kind in ("lift", "unsure"):
                    previous = None
                    continue
                views = observed[start + ms]
                x = np.median([v[0] for v in views.values()], axis=0) if views else None
                label = "contact" if kind in ("legal", "repeat") else kind
                fouls.append((session, label, x))
                player = event.get("player")
                if label != "contact" or not player:
                    previous = None
                    continue
                ids = {k: v[1] for k, v in views.items() if v[1] is not None}
                if previous is not None:
                    last, who, tracks = previous
                    if ms - last <= 1500 and not any(last <= t < ms for t in window["endsMs"]):
                        votes = [assignment(tracks, ids, i) for i in range(len(WEIGHTS))]
                        pairs.append((session, "same" if who == player else "changed", votes))
                previous = ms, player, ids
    return fouls, pairs


def report(rows, predictions, classes):
    by_session = defaultdict(list)
    for (session, y, _), prediction in zip(rows, predictions, strict=True):
        by_session[session].append(y == prediction)
    truth = [row[1] for row in rows]
    metrics = {}
    for label in classes:
        correct = sum(actual == predicted == label for actual, predicted in zip(truth, predictions))
        metrics[label] = dict(count=truth.count(label), precision=ratio(correct, predictions.count(label)),
                              recallOfAll=ratio(correct, truth.count(label)))
    return dict(events=len(rows), sessions=len(by_session),
                coverage=ratio(sum(p is not None for p in predictions), len(rows)),
                meanSessionAccuracy=ratio(sum(np.mean(v) for v in by_session.values()), len(by_session)),
                classes=metrics)


def rule(x):
    if x is None:
        return None
    hand, other, foot, clearance, height = x
    if hand < min(1.5, other) and height > -.3:
        return "hand"
    if foot < 5 and abs(clearance) < .8:
        return "floor"
    return "contact"


def experiment(reviews):
    records = [r for r in sources(reviews) if any(w["timed"] for w in r["windows"])]
    train_events, train_pairs = examples([r for r in records if r["split"] == "train"])
    events, pairs = examples([r for r in records if r["split"] == "validation"])
    result = dict(purpose="Research only. Classifies reviewed events, does not detect event times.",
                  trainEvents=len(train_events), trainPairs=len(train_pairs),
                  validationEvents=len(events), validationPairs=len(pairs))
    available = [(x, y) for _, y, x in train_events if x is not None]
    if events:
        result["distanceRule"] = report(events, [rule(x) for _, _, x in events], CLASSES)
        if len({y for x, y in available}) >= 2:
            model = make_pipeline(StandardScaler(), LogisticRegression(class_weight="balanced"))
            model.fit(*zip(*available))
            predicted = [None if x is None else model.predict([x])[0] for _, _, x in events]
            result["distanceLogistic"] = report(events, predicted, CLASSES)
    if all(any(any(v) for _, _, v in group) for group in (train_pairs, pairs)):
        labels = ("same", "changed")

        def score(i):
            return report(train_pairs, [v[i] for _, _, v in train_pairs], labels)["meanSessionAccuracy"]

        best = max(range(1, len(WEIGHTS)), key=score)
        result["appearanceWeight"] = WEIGHTS[best]
        for name, i in [("position", 0), ("positionAndShirt", best)]:
            result[name] = report(pairs, [v[i] for _, _, v in pairs], labels)
    else:
        result["association"] = "Skipped. Need identifiable adjacent contacts in train and validation"
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    try:
        print(json.dumps(experiment(annotations.latest()), indent=2, allow_nan=False))
    except (ValueError, KeyError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
