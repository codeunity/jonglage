"""Explore missing Team touch proposals on blind windows. No live or model output."""
import argparse
from collections import defaultdict
from contextlib import redirect_stdout
import json
import sys

import numpy as np
from sklearn.neural_network import MLPClassifier
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler
from sklearn.utils.class_weight import compute_sample_weight
from threadpoolctl import threadpool_limits

from replay_support import ratio, sources
import scoring
import storage
import train


DELAY = 200
TOLERANCE = scoring.TOLERANCE
REFRACTORY = 200


def tracks(path, start):
    """Keep capture and availability clocks separate, split at each camera epoch."""
    cameras, tracks = {}, defaultdict(list)
    for sequence, row in enumerate(storage.rows(path)):
        if row["type"] == "camera":
            cameras[row["camera"]] = sequence, row["width"], row["height"]
        elif row["type"] == "ball" and row["camera"] in cameras and row["value"]:
            key, width, height = cameras[row["camera"]]
            b = row["value"]
            if not (.5 <= b["confidence"] <= 1 and .002 <= b["r"] <= .20
                    and 0 <= b["x"] <= 1 and 0 <= b["y"] <= 1):
                continue
            available = max(row["at"], row.get("receivedAt", row["at"]), row["time"])
            tracks[key].append((row["time"] - start, b["x"] * width, b["y"] * height,
                                b["r"] * width, b["confidence"], available - start))
    for samples in tracks.values():
        yield np.array(sorted(samples), float)


def sequences(track, window):
    """One proposal opportunity per measured centre and camera. No interpolation."""
    times = track[:, 0]
    left, right = np.searchsorted(times, [window["fromMs"], window["toMs"]])
    offsets = np.array([-150., -65., 0., 65., 150.])
    for center in track[left:right]:
        t = center[0]
        if center[5] > t + DELAY:
            continue
        lo, hi = np.searchsorted(times, [t - 200, t + 200])
        seen = track[lo:hi]
        seen = seen[seen[:, 5] <= t + DELAY]
        if len(seen) < 5:
            continue
        error = np.abs(seen[:, 0, None] - t - offsets)
        indices = error.argmin(axis=0)
        sample = seen[indices]
        if error.min(axis=0).max() > 50 or np.any(np.diff(sample[:, 0]) <= 0):
            continue
        # Relative positions in ball radii, actual timing, radius and confidence.
        x = sample[:, :5] - [t, center[1], center[2], 0, 0]
        x /= [100., center[3], center[3], center[3], 1.]
        yield t, x


def reversal(x):
    """A local bottom with a measured approach and departure on both sides."""
    y = x[:, 2]
    return y[0] < -1.25 and y[1] < -.25 and y[3] < -.25 and y[4] < -1.25


def emit(candidates):
    """First crossing wins. No future peak search or later-camera tie breaking."""
    emitted = []
    for t in sorted(candidates):
        if not emitted or t - emitted[-1] >= REFRACTORY:
            emitted.append(t)
    return emitted


def blind(records, split):
    selected = []
    for record in records:
        if record["split"] != split:
            continue
        windows = [w for w in record["windows"] if w["timed"] and w["stratum"] == "random"]
        if windows:
            selected.append(dict(record, windows=windows))
    return train.load(selected)


def rules(takes):
    for session, _, trace, windows in takes:
        calls = sorted(c["ms"] for c in trace["calls"] if c["kind"] in ("count", "repeat", "unknown"))
        for w in windows:
            yield session, w, [ms for ms in calls if w["fromMs"] <= ms < w["toMs"]]


def measured(takes):
    for session, path, trace, windows in takes:
        streams = list(tracks(path, trace["start"]))
        for window in windows:
            yield session, window, [item for stream in streams for item in sequences(stream, window)]


def fit(takes):
    x, y = [], []
    for _, window, examples in measured(takes):
        for t, features in examples:
            if not window["fromMs"] + TOLERANCE <= t < window["toMs"] - TOLERANCE:
                continue
            closest = min((abs(ms - t) for ms in window["touchesMs"]), default=np.inf)
            # Narrow positives localise the event. Ambiguous shoulders are neither class.
            if closest <= 45 or closest > TOLERANCE:
                x.append(features.ravel())
                y.append(int(closest <= 45))
    counts = dict(positiveSequences=sum(y), negativeSequences=len(y) - sum(y))
    if len(set(y)) != 2:
        return None, counts
    model = make_pipeline(StandardScaler(), MLPClassifier(
        hidden_layer_sizes=(16,), alpha=.3, learning_rate_init=.003, max_iter=400,
        random_state=23))
    model.fit(np.stack(x), y, mlpclassifier__sample_weight=compute_sample_weight("balanced", y))
    return model, counts


def metrics(windows):
    sessions = set()
    expected = matched = proposals = duration = 0
    for session, window, times in windows:
        sessions.add(session)
        expected += len(window["touchesMs"])
        matched += sum(1 for _ in scoring.pairs(window["touchesMs"], times))
        proposals += len(times)
        duration += window["toMs"] - window["fromMs"]
    return dict(sessions=len(sessions), expected=expected, matched=matched,
                candidateRecall=ratio(matched, expected), reviewedMs=duration,
                falseProposals=proposals - matched,
                falseProposalsPerMinute=ratio((proposals - matched) * 60000, duration))


def experiment(trigger=.95, *, reviews=None):
    if not 0 <= trigger <= 1:
        raise ValueError("Recall trigger must be in [0,1]")
    # Keep excluded-recording notices separate from the machine-readable report.
    with redirect_stdout(sys.stderr):
        records = sources(train.study() if reviews is None else reviews)
        training = blind(records, "train")
        validation = blind(records, "validation")
    base = metrics(rules(training))
    report = dict(purpose="Research only. Standalone proposals for manually scored touches.",
                  trigger=trigger, toleranceMs=TOLERANCE, proposalDelayMs=DELAY,
                  trainRules=base, validation={"rules": metrics(rules(validation))})
    if not base["expected"] or not validation:
        return dict(report, status="Need blind timed training touches and a separate validation session")
    if base["matched"] >= trigger * base["expected"]:
        return dict(report, status="Training candidate recall already meets the trigger")
    heuristic, neural = [], []
    with threadpool_limits(limits=1):
        model, report["train"] = fit(training)
        for session, window, series in measured(validation):
            heuristic.append((session, window, emit(t for t, x in series if reversal(x))))
            if model is not None:
                keep = model.predict([x.ravel() for _, x in series]) if series else []
                times = emit(t for (t, _), yes in zip(series, keep) if yes)
                neural.append((session, window, times))
    report["validation"]["reversal"] = metrics(heuristic)
    if model is not None:
        report["validation"]["temporalMLP"] = metrics(neural)
    else:
        report["status"] = "Need positive and negative measured training sequences for the MLP"
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trigger", type=float, default=.95,
                        help="Run alternatives below this training candidate recall (default 0.95)")
    args = parser.parse_args()
    try:
        print(json.dumps(experiment(args.trigger), indent=2, allow_nan=False))
    except (ValueError, KeyError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
