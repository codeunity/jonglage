"""Offline Team classifier selection. Test sessions never participate in fitting."""
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import tempfile
from zipfile import ZipFile, BadZipFile

import numpy as np

import annotations
from classifiers import check_logits, export, variants
import scoring
import storage


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_media(path, record):
    if not record.get("videoSha256"):
        return
    with ZipFile(path) as archive:
        movies = [entry for entry in archive.infolist() if entry.filename.endswith(".mp4")]
        if len(movies) != 1:
            raise ValueError("Expected one reviewed movie")
        with archive.open(movies[0]) as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != record["videoSha256"]:
                raise ValueError("The reviewed movie changed")
        if record.get("clockSha256") != hashlib.sha256(archive.read("laptop-frames.json")).hexdigest():
            raise ValueError("The reviewed frame clock changed")


def vault():
    return storage.ROOT / "models"


def used(session):
    key = hashlib.sha256(session.encode()).hexdigest()
    return storage.ROOT / "used-tests" / (key + ".json")


def read(path):
    return json.loads(path.read_bytes())


def study():
    records = annotations.latest()
    sessions, sources = {}, {}
    for r in records:
        session, split, source = r["session"], r["split"], r["sourceId"]
        if sessions.setdefault(session, split) != split or sources.setdefault(source, session) != session:
            raise ValueError("A physical session or recording crosses splits")
        if used(session).exists() and split != "test":
            raise ValueError("A final session can never be reused for tuning")
    included = []
    for r in records:
        if (r["passId"] == "2" or Path(r["path"]).name == "burst.json"
                or used(r["session"]).exists()):
            continue
        if not any(w["timed"] for w in r["windows"]) or not Path(r["path"]).is_file():
            print("Excluded unavailable or untimed review", r["sourceId"][:10])
            continue
        included.append(r)
    return included


def load(records, *, skip_ineligible=False):
    grouped = {}
    for r in sorted(records, key=lambda a: a["passId"] == "guided"):
        path = Path(r["path"])
        if r["sourceId"] not in grouped:
            if storage.source_id(path) != r["sourceId"]:
                raise ValueError("A recording changed after review. Recover the original first")
            verify_media(path, r)
            trace = export(path)
            if not trace["parity"] or not trace["cleanTeam"]:
                if skip_ineligible:
                    print("Excluded non-parity, manual or mixed-mode review", r["sourceId"][:10])
                    continue
                raise ValueError("Need closed Team takes with exact live replay, no manual actions, "
                                 "mode changes or active scorer. Use diagnose for older recordings")
            if trace["start"] != r["startAt"]:
                raise ValueError("The review and replay clocks disagree")
            grouped[r["sourceId"]] = (r["session"], path, trace, [])
        _, _, trace, windows = grouped[r["sourceId"]]
        for w in r["windows"]:
            if not 0 <= w["fromMs"] < w["toMs"] <= trace["duration"] + 1:
                raise ValueError("Window outside recording")
            if r["split"] != "train" and w["stratum"] != "random":
                raise ValueError("Evaluation requires random blind samples")
            windows.append(w)
    return list(grouped.values())


def evaluate(takes, model=None):
    sessions = defaultdict(Counter)
    delays = []
    for session, path, baseline, windows in takes:
        trace = baseline if model is None else export(path, model)
        scores, times = scoring.measure(trace, windows)
        sessions[session].update(scores)
        delays.extend(times)
    return scoring.summary(sessions, delays), sessions


def key(metrics, rules):
    fields = ("extras", "resetErrors", "totalError")
    regressions = sum(max(0, metrics.get(k, 0) - rules.get(k, 0)) for k in fields)
    regressions += max(0, rules.get("exact", 0) - metrics.get("exact", 0))
    return (regressions, metrics.get("misses", 0), metrics.get("extras", 0), -metrics.get("exact", 0))


def fit():
    if not annotations.timing_passed():
        raise ValueError("Timing pilot pending. Blindly review the same training windows twice "
                         "with passes 1 and 2, then run Pilot")
    records = study()
    tests = [r for r in records if r["split"] == "test"]
    dev = [r for r in records if r["split"] != "test"]
    training = load((r for r in dev if r["split"] == "train"), skip_ineligible=True)
    validation = load((r for r in dev if r["split"] == "validation"), skip_ineligible=True)
    included = {path for _, path, _, _ in training + validation}
    dev = [r for r in dev if Path(r["path"]) in included]
    records = dev + tests
    examples = [row for _, _, trace, windows in training for row in scoring.examples(trace, windows)]
    if not examples or not validation:
        raise ValueError("Need timed training examples and a separate validation session")
    x, y = map(np.asarray, zip(*examples))
    features = training[0][2]["features"]
    if any(t["features"] != features for _, _, t, _ in training + validation):
        raise ValueError("Mixed native feature schemas")
    base, _ = evaluate(validation)
    if not base["sessions"] or not base.get("points"):
        raise ValueError("Review scored contacts in a timed validation session first")
    # Commit to the list of final sessions and the evaluation protocol before fitting.
    pilot = [r for r in annotations.history() if r["action"] == "seal" and
             r["split"] == "train" and r["passId"] in ("1", "2") and r["revision"] == 1
             and r.get("team") and Path(r["path"]).name != "burst.json"
             and any(w["timed"] and w["clock"] == "laptop-synced" for w in r["windows"])
             and Path(r["path"]).is_file()]
    if not annotations.pilot(pilot)["passed"]:
        raise ValueError("The timing pilot needs both original training recordings and reviews")
    seals = sorted({r["seal"] for r in records + pilot})
    protocol = dict(seals=seals, testSeals=sorted(r["seal"] for r in tests),
                    toleranceMs=scoring.TOLERANCE, target=scoring.TARGET,
                    features=features, version=1)
    token = hashlib.sha256(json.dumps(protocol, sort_keys=True).encode()).hexdigest()
    storage.ROOT.mkdir(parents=True, exist_ok=True)
    frozen = storage.ROOT / "studies" / f"{token}.json"
    if not frozen.exists():
        storage.save(frozen, protocol, exclusive=True)
    print(f"{len(y)} training candidates, {sum(y)} positives. Validation rules", base, flush=True)
    results, best = {}, None
    with tempfile.TemporaryDirectory(dir=storage.ROOT) as folder:
        path = Path(folder) / "candidate.json"
        for name, model, expected in variants(x, y, features):
            model["study"] = token
            storage.save(path, model)
            logits = check_logits(path, x)
            if not np.allclose(logits, expected, rtol=1e-8, atol=1e-8) or np.any((logits >= 0) != (expected >= 0)):
                raise ValueError(f"{name} failed native prediction parity")
            metrics, _ = evaluate(validation, path)
            results[name] = metrics
            print(name, metrics, flush=True)
            rank = key(metrics, base)
            if best is None or rank < best[0]:
                best = (rank, name, model)
        rank, name, model = best
        storage.save(path, model)
        model_id = digest(path)
        root = vault() / model_id
        if not (root / "receipt.json").exists():
            if not (root / "model.json").exists():
                storage.save(root / "model.json", model, exclusive=True)
            files = {f for r in records + pilot for f in (r["path"], r["ledger"])} | {str(frozen)}
            dependencies = {f: digest(f) for f in sorted(files)}
            receipt = dict(version=1, id=model_id, name=name, study=token, dependencies=dependencies,
                           trainSources=sorted({r["sourceId"] for r in dev + pilot}),
                           tests=[r["seal"] for r in tests], validation=results, rules=base,
                           promising=rank < key(base, base) and rank[0] == 0, eligible=False)
            storage.save(root / "receipt.json", receipt, exclusive=True)
    print("Saved for manual shadow selection", model_id[:12], name)
    if len({r["session"] for r in tests}) < 2:
        print("Exploratory only. Seal two fresh test sessions before the next training run.")
    return root


def verify_shadow(root, paths):
    # Compare against predictions on the exact live rule state, even after a
    # disagreement. Full replacement-model replay may take a different path.
    timings, evidence = [], {}
    for path in paths:
        try:
            if storage.header(path).get("shadowModel") != root.name:
                continue
            source = storage.source_id(path)
            if source in evidence:
                continue
            trace = export(path)
        except (ValueError, KeyError, OSError, BadZipFile):
            print("Skipping an unreadable or unfinished shadow take")
            continue
        if not trace["parity"] or not trace["cleanTeam"]:
            continue
        recorded = [s for s in trace["shadow"] if s["model"] == root.name]
        x = np.asarray([c["x"] for c in trace["candidates"]])
        predictions = check_logits(root / "model.json", x)
        for live, candidate, value in zip(recorded, trace["candidates"], predictions, strict=True):
            if (abs(live["time"] - candidate["time"]) > .001 or live["rule"] != candidate["rule"]
                    or live["count"] != (value >= 0) or live["cameras"] != candidate["cameras"]):
                raise ValueError("Live shadow and replay disagree")
            if live["cameras"] >= 4:
                timings.append(live["us"])
        evidence[source] = str(path.resolve())
    if len(timings) < 100:
        raise ValueError(f"Need 100 eligible four-camera shadow comparisons, found {len(timings)}")
    p95 = float(np.percentile(timings, 95))
    if not 0 <= p95 <= 1000:
        raise ValueError("Four-camera p95 exceeds the 1 ms scoring budget")
    return dict(p95Us=p95, comparisons=len(timings), sources=evidence)


def receipt(root):
    data = read(root / "receipt.json")
    if (data["id"] != root.name or digest(root / "model.json") != root.name
            or not all(Path(f).is_file() and digest(f) == expected
                       for f, expected in data["dependencies"].items())):
        raise ValueError("Model or source missing or changed. Retrain before selecting it")
    return data


def final_test(root, shadow_paths):
    data = receipt(root)
    if "final" in data:
        print(data["final"])
        return data
    if not data["promising"]:
        raise ValueError("No validation gain without regressions. Keep standard rules")
    records = {r["seal"]: r for r in annotations.history() if r["action"] == "seal"}
    protocol = read(storage.ROOT / "studies" / (data["study"] + ".json"))
    if (hashlib.sha256(json.dumps(protocol, sort_keys=True).encode()).hexdigest() != data["study"]
            or protocol["testSeals"] != sorted(data["tests"])
            or protocol["toleranceMs"] != scoring.TOLERANCE or protocol["target"] != scoring.TARGET):
        raise ValueError("Evaluation protocol changed")
    tests = [records[s] for s in data["tests"]]
    for r in tests:
        r["windows"] = [w for w in r["windows"] if w["scored"]]
    sessions = {r["session"] for r in tests}
    if len(sessions) < 2 or any(r["split"] != "test" for r in tests):
        raise ValueError("Two sealed unseen sessions must be reserved before fitting")
    shadow = verify_shadow(root, shadow_paths)
    takes = load(tests)
    if len({s for s, _, _, windows in takes if any(w["timed"] and w["score"] for w in windows)}) < 2:
        raise ValueError("Need timed positive examples from two independent test sessions")
    if any(used(s).exists() and read(used(s))["model"] != root.name for s in sessions):
        raise ValueError("This test session has already been used by another model")
    for session in sorted(sessions):
        marker = used(session)
        if not marker.exists():
            storage.save(marker, {"model": root.name}, exclusive=True)
        if read(marker)["model"] != root.name:
            raise ValueError("This test session has already been used by another model")
    base, before = evaluate(takes)
    result, after = evaluate(takes, root / "model.json")
    interval = scoring.improvement_interval(before, after)
    reasons = scoring.gates(base, result, interval)
    data.update(eligible=not reasons, final=dict(rules=base, model=result, improvement95=interval,
                                                blocked=reasons, shadow=shadow))
    data["dependencies"].update({f: digest(f) for f in shadow["sources"].values()})
    storage.save(root / "receipt.json", data)
    print("Final comparison", base, result, "95% interval", interval)
    print("Eligible for manual activation" if not reasons else "Keep rules. " + ". ".join(reasons))
    return data
