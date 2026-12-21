"""Evaluation in recording time. No labels are sent to the native scorer."""
from collections import Counter
import math

import numpy as np
from scipy.stats import t as student

TOLERANCE = 125
TARGET = 0.10
RESETS = {"floor", "hand", "lost", "retrieved", "reset"}


def pairs(expected, observed):
    """Maximum-cardinality one-to-one matching of two sorted time sequences."""
    i = j = 0
    while i < len(expected) and j < len(observed):
        diff = expected[i] - observed[j]
        if diff < -TOLERANCE:
            i += 1
        elif diff > TOLERANCE:
            j += 1
        else:
            yield i, j
            i += 1
            j += 1


def examples(trace, windows):
    """Train only on unambiguous candidates. Empty reviewed windows supply negatives."""
    for candidate in trace["candidates"]:
        ms = candidate["time"] - trace["start"]
        matches = [w for w in windows if w["fromMs"] <= ms < w["toMs"]]
        if not matches:
            continue
        # A guided correction can replace a training interval but cannot be counted twice.
        w = matches[-1]
        if not w["timed"] or ms < w["fromMs"] + TOLERANCE or ms >= w["toMs"] - TOLERANCE:
            continue
        close = [x for x in w["touchesMs"] if abs(x - ms) <= TOLERANCE]
        if len(close) > 1:
            continue
        if close and sum(c["kind"] in ("count", "unknown", "repeat")
                         and abs(c["ms"] - close[0]) <= TOLERANCE for c in trace["calls"]) != 1:
            continue
        yield candidate["x"], int(bool(close))


def measure(trace, windows):
    scores, delays = Counter(), []
    for w in windows:
        if w["stratum"] != "random":
            continue
        calls = [c for c in trace["calls"] if w["fromMs"] <= c["ms"] < w["toMs"]]
        counted = sorted(c["ms"] for c in calls if c["kind"] == "count")
        scores["windows"] += 1
        scores["totalError"] += abs(w["score"] - len(counted))
        if not w["timed"]:
            scores["totalsOnly"] += 1
            continue
        delays.extend(c["delay"] for c in calls if c["kind"] == "count")
        expected = w["touchesMs"]
        potential = sorted(c["ms"] for c in calls if c["kind"] in ("count", "unknown", "repeat"))
        matched = len(list(pairs(expected, counted)))
        scores["timed"] += 1
        scores["points"] += len(expected)
        scores["misses"] += len(expected) - matched
        scores["extras"] += len(counted) - matched
        scores["reachable"] += len(list(pairs(expected, potential)))
        ends = w["endsMs"]
        resets = sorted(c["ms"] for c in calls if c["kind"] in RESETS)
        mapping = dict(pairs(ends, resets))
        scores["resetErrors"] += len(resets) + len(ends) - 2 * len(mapping)
        scores["splits"] += len(resets) - len(mapping)
        scores["joins"] += len(ends) - len(mapping)
        # Discard partial rounds at both edges of a sample.
        for i in range(1, len(ends)):
            scores["rounds"] += 1
            if i in mapping and i-1 in mapping and mapping[i] == 1 + mapping[i-1]:
                predicted = sum(resets[mapping[i-1]] < v <= resets[mapping[i]] for v in counted)
                truth = sum(ends[i-1] < v <= ends[i] for v in expected)
                scores["exact"] += int(predicted == truth)
    return scores, delays


def summary(sessions, delays):
    totals = Counter()
    for scores in sessions.values():
        totals.update(scores)
    totals["sessions"] = sum(bool(s["points"]) for s in sessions.values())
    totals["candidateRecall"] = totals["reachable"] / totals["points"] if totals["points"] else None
    totals["p95DecisionMs"] = round(float(np.percentile(delays, 95)), 2) if delays else None
    return dict(totals)


def improvement_interval(before, after):
    """Paired physical-session cluster interval for relative missed-touch reduction.
    Use the ratio estimator's linearized residual, with a Student critical value.
    A small continuity allowance prevents zero width with tiny identical samples.
    """
    sessions = [s for s in before if before[s]["points"]]
    n = len(sessions)
    misses = sum(before[s]["misses"] for s in sessions)
    if n < 2 or not misses:
        return None
    gain = sum(before[s]["misses"] - after[s]["misses"] for s in sessions) / misses
    residual = [before[s]["misses"] * (1 - gain) - after[s]["misses"] for s in sessions]
    se = math.sqrt(n * sum(v * v for v in residual) / (n - 1) + 1) / misses
    width = float(student.ppf(.975, n - 1)) * se
    return [gain - width, gain + width]


def gates(before, after, interval):
    reasons = []
    if before["sessions"] < 2 or not before.get("rounds"):
        reasons.append("Need two independent timed test sessions and complete rounds")
    if interval is None or interval[0] < TARGET:
        reasons.append("The lower confidence bound must clear 10% fewer misses")
    for field in ("extras", "resetErrors", "splits", "joins", "totalError"):
        if after.get(field, 0) > before.get(field, 0):
            reasons.append(f"Increased {field}")
    if after.get("exact", 0) < before.get("exact", 0):
        reasons.append("Fewer exact rounds")
    if (after["p95DecisionMs"] is None or before["p95DecisionMs"] is None
            or after["p95DecisionMs"] > before["p95DecisionMs"] + 1):
        reasons.append("Decision latency missing or increased by more than 1 ms")
    return reasons
