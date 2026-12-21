"""Offline display research. Never changes the room, referee or tracking logs."""
import argparse
from collections import defaultdict
import json
from pathlib import Path

import numpy as np
from sklearn.neural_network import MLPRegressor
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler
from threadpoolctl import threadpool_limits

from replay_geometry import Lens, reproject
from replay_support import quantile, ratio, sources
import storage


def segments(review):
    """Split at camera changes. Only raw detector samples enter a track."""
    path = Path(review["path"])
    origin = storage.header(path)["at"]
    if review.get("startAt", origin) != origin:
        raise ValueError("The review and replay clocks disagree")
    cameras, tracks, hits = {}, defaultdict(list), []
    for row in storage.rows(path):
        if row["type"] == "camera":
            key = row["camera"]
            if key in cameras and tracks:
                yield cameras.copy(), tracks, hits
                tracks, hits = defaultdict(list), []
            cameras[key] = row
        elif row["type"] == "ball" and row["camera"] in cameras:
            key = row["camera"]
            w, h = cameras[key]["width"], cameras[key]["height"]
            t, ball = row["time"] - origin, row["value"]
            point = (t, 0., 0., 0.)
            if ball:
                if ball.get("hit"):  # Evaluation strata only.
                    hits.append((ball.get("hitTime") or row["time"]) - origin)
                if (.60 <= ball["confidence"] <= 1 and .002 <= ball["r"] <= .20
                        and 0 <= ball["x"] <= 1 and 0 <= ball["y"] <= 1):
                    point = (t, ball["x"] * w, ball["y"] * h, ball["r"] * w)
            tracks[key].append(point)
    if tracks:
        yield cameras, tracks, hits


def durations(train):
    """Empirical missing runs, measured only on the training sessions."""
    lengths = []
    for review in train:
        for _, tracks, _ in segments(review):
            for samples in tracks.values():
                prior = first_miss = None
                for t, _, _, r in sorted(samples):
                    if r:
                        if prior is not None and first_miss is not None:
                            if 40 <= t - first_miss <= 320 and first_miss - prior <= 100:
                                lengths.append(round(t - first_miss))
                        prior, first_miss = t, None
                    elif first_miss is None:
                        first_miss = t
    return lengths


def anchors(track, start, end):
    """Remove [start,end) before constructing any motion features or fitting."""
    left, right = np.searchsorted(track[:, 0], [start, end])
    if left < 2 or right + 2 > len(track):
        return None
    samples = track[[left - 2, left - 1, right, right + 1]]
    a, b, c, d = samples[:, 0]
    if (0 < b - a <= 100 and 0 < d - c <= 100
            and start - b <= 100 and c - end <= 100):
        return samples
    return None


def interpolate(samples, t):
    b, c = samples[1:3]
    fraction = (t - b[0]) / (c[0] - b[0])
    return b[1:3] + fraction * (c[1:3] - b[1:3])


def features(samples, t):
    """Endpoint ballistic chord in image pixels, as in game/flight.rs."""
    b, c = samples[1:3]
    scale = (b[3] + c[3]) / 2
    fraction = (t - b[0]) / (c[0] - b[0])
    base = interpolate(samples, t)
    base[1] -= .5 * .00014 * scale * (t - b[0]) * (c[0] - t)
    # The neural model sees the ordered, centred four-frame context and timing.
    x = (samples - [t, *b[1:3], 0]) / [100, scale, scale, scale]
    return base, scale, np.append(x.ravel(), fraction)


def phase(review, hits, t):
    for window in review.get("windows", []):
        if window["fromMs"] <= t < window["toMs"] and window.get("timed"):
            times = [e["ms"] for e in window["events"] if e["kind"] != "unsure"]
            if any(abs(u - t) <= 100 for u in times):
                return "contact"
            if window["fromMs"] + 100 <= t <= window["toMs"] - 100:
                return "flight"
    return "hitProxy" if any(abs(u - t) <= 100 for u in hits) else "unverified"


def gaps(review, lengths):
    """Independent, non-overlapping target windows on the common capture clock."""
    rng = np.random.default_rng(42)
    for cameras, raw, hits in segments(review):
        lenses = {k: Lens.from_camera(c) for k, c in cameras.items()}
        tracks = {}
        for key, samples in raw.items():
            track = np.array(sorted(samples), float)
            tracks[key] = track[track[:, 3] > 0]
        start = min(s[0][0] for s in raw.values()) + 160
        stop = max(s[-1][0] for s in raw.values())
        index = 0
        while start < stop:
            if lengths and index % 4 == 3:
                width, label = lengths[rng.integers(len(lengths))], "observed"
            else:
                width = (67, 167, 300)[index % 3]
                label = f"{width}ms"
            end = start + width
            contexts = {k: a for k, track in tracks.items()
                        if (a := anchors(track, start, end)) is not None}
            targets = []
            for key, track in tracks.items():
                lo, hi = np.searchsorted(track[:, 0], [start, end])
                for point in track[lo:hi]:
                    targets.append((key, point, phase(review, hits, point[0])))
            if targets:
                yield label, contexts, targets, lenses
            index += 1
            start = end + 180


def fit(train, lengths):
    # Reservoir sampling bounds memory without privileging early recordings.
    rng = np.random.default_rng(7)
    pairs, seen = [], 0
    for review in train:
        for _, contexts, targets, _ in gaps(review, lengths):
            for key, point, _ in targets:
                if key not in contexts:
                    continue
                seen += 1
                slot = len(pairs) if len(pairs) < 30000 else int(rng.integers(seen))
                if slot < 30000:
                    base, scale, x = features(contexts[key], point[0])
                    pair = (x, (point[1:3] - base) / scale)
                    if slot == len(pairs):
                        pairs.append(pair)
                    else:
                        pairs[slot] = pair
    if len(pairs) < 20:
        return None, len(pairs)
    x, y = zip(*pairs)
    model = make_pipeline(StandardScaler(), MLPRegressor(
        hidden_layer_sizes=(24, 12), alpha=.1, learning_rate_init=.003,
        random_state=7, max_iter=400))
    return model.fit(np.stack(x), np.stack(y)), len(pairs)


class Scores:
    def __init__(self):
        self.n = 0
        self.errors = []
        self.radii = []

    def add(self, point, prediction):
        self.n += 1
        if prediction is not None:
            error = np.linalg.norm(point[1:3] - prediction)
            self.errors.append(error)
            self.radii.append(error / point[3])

    def summary(self):
        return dict(targets=self.n, coverage=ratio(len(self.errors), self.n),
                    medianPx=quantile(self.errors, .5), p95Px=quantile(self.errors),
                    p95Radii=quantile(self.radii),
                    withinRadiusOfAll=ratio(sum(e <= 1 for e in self.radii), self.n))


def evaluate(validation, lengths, model):
    scores = defaultdict(lambda: defaultdict(Scores))
    count = 0
    for review in validation:
        for label, contexts, targets, lenses in gaps(review, lengths):
            count += 1
            calibrated = sum(lens is not None for lens in lenses.values())
            batch = {(point[0], k): features(a, point[0])
                     for _, point, _ in targets for k, a in contexts.items()}
            predictions = {"linear": {(t, k): interpolate(contexts[k], t) for t, k in batch},
                           "physics": {key: v[0] for key, v in batch.items()}}
            if model is not None:
                residuals = model.predict([v[2] for v in batch.values()]) if batch else []
                predictions["temporalMLP"] = {
                    key: base + scale * residual
                    for (key, (base, scale, _)), residual in zip(batch.items(), residuals)}
            for key, point, tag in targets:
                for name, result in predictions.items():
                    xy = result.get((point[0], key))
                    groups = ("all", tag, label)
                    for group in groups:
                        scores[name][group].add(point, xy)
                    if calibrated >= 3 and lenses[key] is not None:
                        views = {k: result[point[0], k] for k in contexts if k != key}
                        projected = reproject(lenses, views, key)
                        for group in groups:
                            scores[name + "HeldOut3D"][group].add(point, projected)
    return count, {name: {key: s.summary() for key, s in groups.items()}
                   for name, groups in scores.items()}


def experiment(reviews):
    records, missing = [], 0
    for r in sources(reviews):
        try:
            if storage.source_id(r["path"]) != r["sourceId"]:
                raise ValueError("Tracking source changed since review")
        except FileNotFoundError:
            missing += 1
            continue
        records.append(r)
    train = [r for r in records if r["split"] == "train"]
    validation = [r for r in records if r["split"] == "validation"]
    lengths = durations(train)
    with threadpool_limits(limits=1):
        model, n = fit(train, lengths)
        count, scores = evaluate(validation, lengths, model)
    return dict(purpose="Display research only. Raw high-confidence sightings are proxy targets.",
                skippedMissingLogs=missing, trainSessions=len({r["session"] for r in train}),
                validationSessions=len({r["session"] for r in validation}),
                trainObservedGaps=len(lengths), trainSamples=n, validationGaps=count,
                model="temporalMLP" if model else "Need 20 bracketed training targets",
                validation=scores)


def manifest(path):
    """Explicit session assignments for unreviewed native logs. No directory scans."""
    for item in json.loads(path.read_bytes()):
        file = (path.parent / item["path"]).resolve()
        if not file.name.endswith((".tracking.jsonl", ".zip")):
            raise ValueError("Expected a native tracking log or ZIP")
        yield dict(path=str(file), sourceId=storage.source_id(file),
                   split=item["split"], session=item["session"])


def main():
    import annotations
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path,
                        help="Also include a JSON array with path, session and split per log")
    args = parser.parse_args()
    try:
        reviews = list(annotations.latest())
        if args.manifest:
            reviews.extend(manifest(args.manifest))
        print(json.dumps(experiment(reviews), indent=2, allow_nan=False))
    except (ValueError, KeyError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
