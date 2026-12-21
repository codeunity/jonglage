"""Local, append-only teaching labels. Times are integer ms from the source start."""
from collections import Counter
import hashlib
import json
import math
import random
import re
import time
from pathlib import Path

import storage


SPLITS = ("train", "validation", "test")
RULE = "team-exclude-stationary-lift-v1"
TOLERANCE_MS = 125


def strata(duration_ms, seed, seconds, count):
    """Uniform start within each time stratum. No incident or tracking inputs."""
    if min(duration_ms, seconds, count) < 1:
        raise ValueError("Choose positive durations and sample count")
    length = min(seconds * 1000, duration_ms)
    count = min(count, duration_ms // length)
    rng = random.Random(seed)
    result = []
    for i in range(count):
        begin = rng.randint(i * duration_ms // count, (i + 1) * duration_ms // count - length)
        result.append((begin, begin + length, "random"))
    return result


def window(start, end, stratum, events, ends, *, total=None, clock="", reviewed=True):
    """Recalculate Team points chronologically, including after a split or join."""
    if not 0 <= start < end or stratum not in ("random", "guided", "hard"):
        raise ValueError("Invalid review interval")
    if total is not None and (type(total) is not int or not 0 <= total <= 100000):
        raise ValueError("Invalid total")
    ends = sorted(set(ends))
    if any(not start <= t < end for t in ends):
        raise ValueError("Round boundary outside interval")
    contacts = []
    points = []
    previous = None
    partial = True
    boundary = 0
    last = -1
    uncertain = False
    for event in sorted(events, key=lambda e: e["ms"]):
        t, kind, player = event["ms"], event["kind"], event["player"]
        if type(t) is not int or t <= last or not start <= t < end:
            raise ValueError("Invalid or duplicate contact time")
        last = t
        while boundary < len(ends) and ends[boundary] < t:
            previous = None
            partial = False
            boundary += 1
        if kind in ("legal", "repeat"):
            if not player:
                raise ValueError("Choose a player for the contact")
            # A lift neither scores nor sets previous. A repeat at the very
            # start may refer to a preceding contact outside a sampled clip.
            if previous is not None or not partial:
                kind = "repeat" if previous == player else "legal"
            if kind == "legal":
                points.append(t)
            previous = player
        elif kind == "lift":
            previous = None
            partial = False
        elif kind == "unsure":
            uncertain = True
        elif kind not in ("hand", "floor"):
            raise ValueError("Unknown event kind")
        contacts.append(dict(ms=t, kind=kind, player=player))
    scored = reviewed and (total is not None or not uncertain)
    timed = scored and total is None and clock in ("laptop-preview", "laptop-capture", "laptop-synced")
    return dict(fromMs=start, toMs=end, stratum=stratum, timed=timed, clock=clock,
                events=contacts, touchesMs=points if timed else None, endsMs=ends,
                score=total if total is not None else len(points), totalOnly=total,
                scored=scored)


def _digest(record):
    data = json.dumps(record, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return hashlib.sha256(data.encode("utf-8")).hexdigest()


def _directory():
    return storage.ROOT / "reviews"


def history():
    """Verify every revision, including superseded and reveal records."""
    records = []
    previous = None
    for i, path in enumerate(sorted(_directory().glob("*.json")), 1):
        entry = json.loads(path.read_text(encoding="utf-8"))
        digest = entry.pop("digest")
        if (path.name != f"{i:08}.json" or entry.get("previous") != previous
                or digest != _digest(entry) or entry.get("rule") != RULE):
            raise ValueError(f"Broken review chain at {path.name}")
        previous = digest
        records.append(dict(entry, digest=digest, seal=digest, ledger=str(path.resolve())))
    return records


def _append(records, entry):
    entry = {k: v for k, v in entry.items() if k not in ("digest", "ledger", "seal")}
    entry = dict(entry, rule=RULE, version=1, savedAt=time.time_ns() // 1_000_000,
                 previous=records[-1]["digest"] if records else None)
    entry["digest"] = _digest(entry)
    # Create once. A concurrent reviewer must reload rather than overwrite a seal.
    path = _directory() / f"{len(records) + 1:08}.json"
    storage.save(path, entry, exclusive=True)
    return dict(entry, seal=entry["digest"], ledger=str(path.resolve()))


def latest(include_unscored=False):
    by_pass = {}
    for item in history():
        if item["action"] == "seal":
            if not include_unscored:
                item["windows"] = [w for w in item["windows"] if w["scored"]]
            by_pass[item["sourceId"], item["passId"]] = item
    return list(by_pass.values())


def intervals(record):
    return [(w["fromMs"], w["toMs"], w["stratum"]) for w in record["windows"]]


def check_assignment(records, source, session, split, pass_id, session_start=None):
    if not re.fullmatch(r"[a-zA-Z0-9._-]{1,64}", session) or split not in SPLITS:
        raise ValueError("Specify a physical session ID and split")
    if pass_id not in ("1", "2", "guided") or (split != "train" and pass_id != "1"):
        raise ValueError("Repeat passes and guided corrections require training data")
    same = []
    for item in records:
        if item["action"] == "reveal":
            if source == item["sourceId"] and pass_id != "guided":
                raise ValueError("Already revealed. Future corrections must be guided")
            continue
        if item["session"] == session and item["split"] != split:
            raise ValueError("Physical session already assigned to a different split")
        if (session_start is not None and item.get("sessionStartAt") == session_start
                and item["session"] != session):
            raise ValueError("Bursts in this capture already have a physical session")
        if item["sourceId"] == source:
            if item["session"] != session:
                raise ValueError("Source already assigned to a different physical session")
            if item["passId"] == "guided" and pass_id != "guided":
                raise ValueError("Previous guided corrections preclude blind passes")
            same.append(item)
    if same and split != "train":
        raise ValueError("Validation and test seals are frozen")
    if pass_id == "2" and not any(s["passId"] == "1" for s in same):
        raise ValueError("Seal the first blind pass before repeating")
    return same


def seal(record):
    records = history()
    same = check_assignment(records, record["sourceId"], record["session"],
                            record["split"], record["passId"], record.get("sessionStartAt"))
    if not Path(record["path"]).is_absolute():
        raise ValueError("Expected an absolute local path")
    movie = record.get("videoSha256")
    if movie and any(r.get("videoSha256") == movie and
                     (r["sourceId"], r["session"]) != (record["sourceId"], record["session"]) for r in records):
        raise ValueError("This video already has a different tracking source or session")
    if any(s["startAt"] != record["startAt"] or (s.get("videoSha256") and movie and
           (s["videoSha256"] != movie or s.get("clockSha256") != record.get("clockSha256"))) for s in same):
        raise ValueError("Recording content or clock changed")
    answered = (record.get("onePass") and record["passId"] == "guided"
                and record["split"] == "train" and record.get("answers"))
    if not record["balls"] and not answered and not any(w["scored"] or w["events"] for w in record["windows"]):
        raise ValueError("Mark contacts, confirm an empty window or label a ball")
    if any((w["stratum"] == "guided") != (record["passId"] == "guided")
           for w in record["windows"]):
        raise ValueError("Guided corrections must use their own pass")
    if any(w["timed"] and w["clock"] == "laptop-preview" for w in record["windows"]):
        raise ValueError("Map preview marks to the capture clock before sealing")
    if record["passId"] == "guided":
        prior = [r for r in same if r["passId"] == "guided" and r["path"] == record["path"]]
        if prior:
            # Keep disjoint corrections. Replacing an interval cannot create duplicate examples.
            windows = record["windows"]
            kept = [w for w in prior[-1]["windows"] if all(w["toMs"] <= v["fromMs"]
                    or w["fromMs"] >= v["toMs"] for v in windows)]
            record = dict(record, windows=sorted(windows + kept, key=lambda w: w["fromMs"]))
    else:
        for s in same:
            if s["passId"] != "guided" and intervals(s) != intervals(record):
                raise ValueError("Blind passes must retain the original sample")
    if record["split"] != "train" and any(w["timed"] for w in record["windows"]) and not timing_passed():
        raise ValueError("Complete the training timing pilot before timed evaluation")
    revision = 1 + sum(s["passId"] == record["passId"] for s in same)
    return _append(records, dict(record, action="seal", revision=revision))


def reveal(source):
    records = history()
    sealed = [r for r in records if r["sourceId"] == source and r["action"] == "seal"]
    if not sealed or sealed[-1]["split"] != "train":
        raise ValueError("Only sealed training data can be revealed")
    return _append(records, dict(action="reveal", sourceId=source, target=sealed[-1]["digest"]))


def _pair(left, right):
    """Ordered one-to-one pairing. Maximise count, then minimise absolute error."""
    row = [(0, 0, ())] * (len(right) + 1)
    for a in left:
        old, row = row, [row[0]]
        for j, b in enumerate(right, 1):
            best = min(old[j], row[-1])
            delta = abs(a - b)
            if delta <= TOLERANCE_MS:
                count, cost, errors = old[j - 1]
                best = min(best, (count - 1, cost + delta, errors + (delta,)))
            row.append(best)
    return row[-1][2]


def pilot(records=None):
    # Use the first seals, never selected revisions or exposed corrections.
    first = {}
    for r in history() if records is None else records:
        if (r["action"] == "seal" and r["split"] == "train" and r["revision"] == 1
                and r.get("team") is True and Path(r["path"]).name != "burst.json"):
            first[r["sourceId"], r["passId"]] = r
    errors = []
    excluded = Counter()
    def points(window):
        if window["timed"] and window["clock"] == "laptop-synced":
            return window["touchesMs"]
        excluded[window.get("timeRejection", "No verified clock or total only")] += 1
        return []

    left = right = 0
    for (source, pass_id), a in first.items():
        if pass_id != "1" or (source, "2") not in first:
            continue
        b = first[source, "2"]
        for w, v in zip(a["windows"], b["windows"], strict=True):
            if w["stratum"] != "random":
                continue
            x, y = points(w), points(v)
            left += len(x)
            right += len(y)
            errors.extend(_pair(x, y))
    matched = len(errors)
    agreement = matched / max(left, right, 1)
    p95 = sorted(errors)[math.ceil(.95 * matched) - 1] if matched else None
    return dict(first=left, second=right, matched=matched, agreement=agreement, p95Ms=p95,
                excludedWindows=dict(excluded),
                toleranceMs=TOLERANCE_MS, passed=matched >= 20 and agreement >= .90 and p95 < 100)


def timing_passed():
    return pilot()["passed"]
