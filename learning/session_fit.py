"""Fit practice models from finished one-pass reviews, without selecting a referee."""
from bisect import bisect_left
from collections import Counter, defaultdict
from functools import lru_cache
import hashlib
import math
from pathlib import Path
import subprocess
import tempfile
from zipfile import BadZipFile, ZipFile

import numpy as np
from sklearn.ensemble import GradientBoostingRegressor
from sklearn.linear_model import LogisticRegression
from sklearn.preprocessing import StandardScaler
from threadpoolctl import threadpool_limits

import classifiers
import ball_cues
from experiment_guide import _practice, _related, _session
from lesson_prompts import FEATURES, REACTION_FEATURES
import scoring
import storage
import train


COUNT_NAME = "Round count from motion"
COUNT_FEATURES = ["seconds", "motionMean", "motionStd", "motionP90", "motionIntegral"]
MIN_ROUNDS = 4
MIN_PASSES = 8
UNAVAILABLE = (BadZipFile, OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError)
ANSWERS = {
    "reset": ("floor", "hand", "other", "still"),
    "touch": ("new", "repeat", "lift", "none"),
    "upper": ("ceiling", "hand", "head", "none", "face"),
    "body": ("foot", "knee", "head", "body", "none", "face", "groin"),
    "face": ("face", "head", "body", "none"),
    "groin": ("groin", "knee", "foot", "body", "none"),
    "ball": ("visible", "hidden"),
}
FACE = "Face hit or header"
GROIN = "Groin hit or leg contact"


def _stamp(path):
    stat = path.stat()
    return stat.st_dev, stat.st_ino, stat.st_mtime_ns, stat.st_size


@lru_cache(maxsize=128)
def _identity(path, stamp):
    """Cache hashes, never images. Older ZIPs may have no capture clock."""
    source = storage.source_id(path)
    if path.suffix.lower() == ".zip":
        with ZipFile(path) as archive:
            movie, = [f for f in archive.infolist() if f.filename.endswith(".mp4")]
            with archive.open(movie) as stream:
                return source, hashlib.file_digest(stream, "sha256").hexdigest()
    return source, None


def _unchanged(record):
    path = Path(record["path"])
    source, video = _identity(path, _stamp(path))
    if record.get("moviePath"):
        movie = Path(record["moviePath"])
        video, _ = _identity(movie, _stamp(movie))
    return source == record["sourceId"] and video and video == record["videoSha256"]


def _vector(x, schema):
    return (isinstance(x, list) and len(x) == len(schema)
            and all(type(v) in (int, float) and math.isfinite(v) for v in x))


def _special(a):
    return a["kind"] in ("face", "groin") or a["answer"] in ("face", "groin")


def _confirmed(record, schema):
    """Keep distinct human choices only. Never use a prompt reason or a log call."""
    if record.get("answerFeatures") != schema:
        return []
    current_geometry = record.get("reactionFeatures") == list(REACTION_FEATURES)
    seen = {}
    for a in record.get("answers", []):
        if not isinstance(a, dict):
            continue
        ms, kind, x = a.get("ms"), a.get("kind"), a.get("features")
        if (type(ms) is not int or ms < 0 or not isinstance(kind, str)
                or a.get("answer") not in ANSWERS.get(kind, ())
                or a.get("confirmed", True) is not True
                or any(a.get(k) for k in ("skipped", "unsure", "ambiguous", "unconfirmed"))):
            continue
        manual = a.get("manual") is True
        if not _vector(x, schema) and not ((manual and x == []) or (_special(a) and x in (None, []))):
            continue
        if (manual or _special(a)) and (not x or x[FEATURES.index("views")] <= 0):
            # Keep voluntary marks, including actual colour samples, even
            # without a tracker vector. _tasks skips unmeasured moments.
            a = dict(a, features=[], reactionFeatures=[])
        # Older body/head labels did not distinguish reaction hits. They
        # remain useful for the original questions only.
        if not current_geometry or not _vector(a.get("reactionFeatures"), REACTION_FEATURES):
            a = dict(a, reactionFeatures=[])
        key = ms, kind
        if seen.setdefault(key, a) != a:
            seen[key] = None  # Conflicting answers must not become two examples.
    return [a for a in seen.values() if a]


def _answers(records, schema):
    # Share the physical-session, reveal and reserved-source exclusions with
    # the existing practice checks. Only the latest revision of a take counts.
    for r in records:
        if not (r.get("onePass") and r["passId"] == "guided" and r["split"] == "train"):
            continue
        windows = [w for w in r["windows"] if w.get("complete") and w["scored"]
                   and not w.get("skipped") and w["stratum"] == "guided"]
        answers = _confirmed(r, schema)
        try:
            if (windows or answers) and _unchanged(r):
                yield dict(r, windows=windows, answers=answers)
        except UNAVAILABLE:
            # A missing original invalidates its contribution on the next fit.
            continue


def _round_features(motion, windows):
    """A weak count target uses motion alone, never taps, calls or recorded scores."""
    samples = dict(motion)
    times = sorted(samples)
    for w in windows:
        lo, hi = w["fromMs"], w["toMs"]
        section = times[bisect_left(times, lo):bisect_left(times, hi)]
        # Approximately five samples per second. Seeking past play is not
        # evidence of a still scene, and should not produce an example.
        if (len(section) < 4 or section[0] - lo > 600 or hi - section[-1] > 600
                or any(b - a > 750 for a, b in zip(section, section[1:]))):
            continue
        values = np.asarray([samples[t] for t in section], dtype=float)
        if not np.all(np.isfinite(values) & (values >= 0)) or not values.any():
            continue
        seconds = (hi - lo) / 1000
        yield [seconds, values.mean(), values.std(), np.percentile(values, 90),
               seconds * values.mean()], w["score"]


def estimate(model, features):
    """Predict an approximate round count from the data-only practice export."""
    values = np.asarray(features, dtype=np.float32)
    score = 0.
    for tree in model["trees"]:
        node = tree[0]
        for _ in tree:
            if not (node["left"] or node["right"]):
                break
            key = "left" if values[node["feature"]] <= node["threshold"] else "right"
            node = tree[node[key]]
        else:
            raise ValueError("Invalid tree")
        score += node["value"]
    return score


def _count_model(examples):
    if len(examples) < MIN_ROUNDS or len({y for _, y in examples}) < 2:
        return None
    x, y = zip(*examples)
    fitted = GradientBoostingRegressor(init="zero", n_estimators=36, learning_rate=.1,
                                       min_samples_leaf=2, max_depth=2, random_state=23).fit(x, y)
    trees = [classifiers._tree(tree, fitted.learning_rate) for tree, in fitted.estimators_]
    model = dict(features=COUNT_FEATURES, trees=trees)
    if not np.allclose([estimate(model, row) for row in x], fitted.predict(x)):
        raise ValueError("Round estimate export mismatch")
    return model


def _tasks(answers):
    """Project one video's explicit answers onto independent practice questions."""
    tasks = defaultdict(list)
    moments = {}

    def once(topic, t, x, label):
        # A follow-up scoring question can confirm the same physical contact.
        # Don't double-weight it, or guess between inconsistent answers.
        if moments.setdefault((topic, t), (x, label)) != (x, label):
            moments[topic, t] = None

    for a in answers:
        x, kind, value = a["features"], a["kind"], a["answer"]
        t = a["ms"]
        if not x:
            continue
        if _special(a):
            once("Player contact", t, x, "no" if value == "none" else "yes")
        # Train against the specific near misses, not a mix of unrelated
        # negatives. Each model needs a view of the relevant anatomy.
        geometry = a.get("reactionFeatures")
        if geometry and x[FEATURES.index("views")] > 0:
            if (kind in ("face", "upper", "body") and value in ("face", "head")
                    and geometry[REACTION_FEATURES.index("faceViews")] > 0):
                once(FACE, t, x + geometry, value)
            if (kind in ("groin", "body") and value in ("groin", "knee", "foot")
                    and geometry[REACTION_FEATURES.index("groinViews")] > 0):
                once(GROIN, t, x + geometry, "groin" if value == "groin" else "leg")
        if kind == "reset":
            tasks["Round ended"].append((x, "no" if value == "still" else "yes"))
            if value != "still":
                tasks["Reason for reset"].append((x, value))
        elif kind == "touch":
            once("Player contact", t, x, "no" if value == "none" else "yes")
            tasks["Point scored"].append((x, "yes" if value == "new" else "no"))
            if value != "none":
                tasks["Type of touch"].append((x, value))
        elif kind == "upper":
            tasks["High contacts"].append((x, "head" if value == "face" else value))
        elif kind == "body":
            part = {"face": "head", "groin": "body"}.get(value, value)
            tasks["Body part"].append((x, part))
        elif kind == "ball":
            tasks["Ball visibility"].append((x, value))
    for (topic, _), row in moments.items():
        if row:
            tasks[topic].append(row)
    return tasks


def _predict(model, x):
    scaled = (np.asarray(x) - model["mean"]) / model["scale"]
    scores = scaled @ np.asarray(model["weights"]).T + model["bias"]
    if not np.isfinite(scores).all():
        raise ValueError("Invalid answer estimate")
    indices = (scores[:, 0] > 0).astype(int) if scores.shape[1] == 1 else scores.argmax(axis=1)
    return np.asarray(model["classes"])[indices]


def _answer_models(tasks):
    """Fit small regularized classifiers, one per question, using observed cues only."""
    models = {}
    for name, rows in tasks.items():
        x, y = zip(*rows)
        if sum(n >= 2 for n in Counter(y).values()) < 2 or not np.ptp(x, axis=0).any():
            continue
        norm = StandardScaler().fit(x)
        z = norm.transform(x)
        fit = LogisticRegression(alpha=4., max_iter=500, class_weight="balanced").fit(z, y)
        model = dict(mean=norm.mean_.tolist(), scale=norm.scale_.tolist(),
                     classes=fit.classes_.tolist(), weights=fit.coef_.tolist(),
                     bias=fit.intercept_.tolist())
        if np.array_equal(_predict(model, x), fit.predict(z)):
            models[name] = model
    return models


def _compare_previous(path, history, examples, records, schema):
    """Score only the first review of a fresh physical session, before refitting."""
    if not history or not path.is_file():
        return "", {}
    newest = history[-1]
    check = examples.get(newest["seal"])
    if check is None or any(r["session"] == newest["session"] or _related(_session(r), _session(newest))
                            for r in history[:-1]):
        return "", {}
    previous = train.read(path)
    if (previous["version"] != 1 or previous["practiceOnly"] is not True
            or previous["seals"] != sorted(set(examples) - {newest["seal"]})):
        return "", {}  # Includes repeat invocations, changed sources and missing fit data.
    comparison = ""
    model = previous["countModel"]
    if check and model and model["features"] == COUNT_FEATURES:
        matches = sum(round(estimate(model, features)) == score for features, score in check)
        noun = "round" if len(check) == 1 else "rounds"
        comparison = f"Before learning from this video, the estimate matched {matches} of {len(check)} {noun}."
    checks = {}
    if previous.get("answerFeatures") == schema:
        # A single touch can teach several things. Report topics separately
        # rather than counting multiple answers to the same question.
        recent = next(r for r in records if r["seal"] == newest["seal"])
        for name, rows in _tasks(recent["answers"]).items():
            if name in (FACE, GROIN) and previous.get("reactionFeatures") != list(REACTION_FEATURES):
                continue
            if name in previous["answerModels"]:
                x, y = zip(*rows)
                matches = int(np.sum(_predict(previous["answerModels"][name], x) == y))
                checks[name] = dict(matches=matches, total=len(y))
    return comparison, checks


def _native_examples(records):
    """Only genuine synchronized taps can label native pass candidates."""
    features, examples = None, []
    for r in records:
        if r.get("legacy") or not r.get("clockSha256") or not r.get("team"):
            continue
        windows = [w for w in r["windows"] if w["timed"] and w["clock"] == "laptop-synced"
                   and not w.get("edited") and w["touchesMs"] is not None
                   and len(w["touchesMs"]) == w["score"]]
        if not windows:
            continue
        try:
            # Verifies the source, movie, clock and exact native replay before
            # using any labels. No validation or test take is exported.
            takes = train.load([dict(r, windows=windows)], skip_ineligible=True)
        except UNAVAILABLE:
            continue
        for _, _, trace, checked in takes:
            if features is None:
                features = trace["features"]
            if trace["features"] == features:
                examples.extend(scoring.examples(trace, checked))
    return features, examples


def _pass_models(features, examples):
    positives = sum(y for _, y in examples)
    if len(examples) < MIN_PASSES or min(positives, len(examples) - positives) < 2:
        return {}
    x, y = map(np.asarray, zip(*examples))
    models = {}
    with tempfile.TemporaryDirectory(dir=storage.ROOT) as folder:
        path = Path(folder) / "trial.json"
        for name, data, expected in classifiers.variants(x, y, features):
            if data["classifier"]["kind"] == "margin":
                continue  # These are fixed benchmarks, not fitted models.
            storage.save(path, data)
            actual = classifiers.check_logits(path, x)
            if (np.allclose(actual, expected, rtol=1e-8, atol=1e-8)
                    and np.array_equal(actual >= 0, expected >= 0)):
                models[name] = data
    return models


def update():
    """Rebuild from eligible answers. Run on a worker after saving a review."""
    path = storage.ROOT / "practice" / "automatic.json"
    latest, history, _ = _practice()
    schema = list(FEATURES)
    records = list(_answers(latest, schema))
    examples = {r["seal"]: list(_round_features(r.get("motion", []), r["windows"])) for r in records}
    seals = sorted(examples)
    rounds = sum(len(r["windows"]) for r in records)
    counts = [example for batch in examples.values() for example in batch]
    answers = [a for r in records for a in r["answers"]]
    untracked = sum(not a["features"] for a in answers)
    tasks = defaultdict(list)
    for r in records:
        for name, rows in _tasks(r["answers"]).items():
            tasks[name].extend(rows)
    try:
        comparison, checks = _compare_previous(path, history, examples, records, schema)
    except (OSError, ValueError, KeyError, TypeError, IndexError, OverflowError):
        comparison, checks = "", {}  # Discard damaged optional estimates and continue.
    with threadpool_limits(limits=1):
        count_model = _count_model(counts)
        answer_models = _answer_models(tasks)
        calibration = ball_cues.summarize(answers)
        features, candidates = _native_examples(records)
        passes = _pass_models(features, candidates)
    names = ([COUNT_NAME] if count_model else []) + list(passes) + list(answer_models)
    if seals != sorted(r["seal"] for r in _answers(_practice()[0], schema)):
        raise ValueError("Reviews changed during training")
    # Never place an exploratory model in train.vault() or write a selection.
    storage.save(path, dict(
        version=1, practiceOnly=True, seals=seals, rounds=rounds, countExamples=len(counts),
        passExamples=len(candidates), countModel=count_model, passModels=passes,
        answerFeatures=schema, reactionFeatures=list(REACTION_FEATURES),
        answerModels=answer_models, answerExamples=len(answers), untrackedAnswers=untracked,
        ballCalibration=calibration, answerChecks=checks))
    recent = next((r for r in records if r["seal"] == history[-1]["seal"]), None)
    if recent and not recent["windows"] and not any(a["features"] for a in recent["answers"]):
        clicked = any(a["kind"] == "ball" and a["answer"] == "visible" and a.get("sample")
                      for a in recent["answers"])
        if calibration and clicked:
            status = "Marks saved. Your laptop has a ball colour estimate from your clicks."
        else:
            status = "Marks saved. This video had no tracking at those moments."
    elif answer_models or calibration:
        status = "Updated local estimates. Live scoring stays the same."
    elif passes:
        status = "Updated pass models on this laptop. Live scoring stays the same."
    elif count_model:
        status = "Updated the round count estimate. Live scoring stays the same."
    elif answers:
        status = "Marks saved. Your laptop will learn as you review more videos."
    elif len(counts) < MIN_ROUNDS:
        more = MIN_ROUNDS - len(counts)
        status = f"Saved. Your laptop needs {more} more full {'round' if more == 1 else 'rounds'} to learn."
    else:
        status = "Saved. Your laptop needs rounds with different scores to learn."
    lines = []
    if counts:
        lines.append(f"Round counts · {len(counts)} usable")
    if passes:
        lines.append(f"Pass decisions · {len(candidates)} examples")
    if untracked:
        lines.append(f"Saved without tracking · {untracked} {'mark' if untracked == 1 else 'marks'}")
    for name in sorted(tasks):
        n = len(tasks[name])
        note = "updated" if name in answer_models else "collecting examples"
        if name in checks:
            result = checks[name]
            note = f"matched {result['matches']} of {result['total']} before this update"
        lines.append(f"{name} · {n} {'mark' if n == 1 else 'marks'} · {note}")
    if calibration:
        lines.append(f"Ball colour · {calibration['support']} consistent samples")
    return dict(status=status, models=names, rounds=rounds, comparison=comparison,
                details="\n".join(lines))
