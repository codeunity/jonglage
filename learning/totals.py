"""Weak supervision from user-entered totals. Never creates event labels or a live model."""
from collections import Counter
import json
from pathlib import Path
import tempfile

import annotations
from classifiers import envelope, export
import storage


def absolute_error(trace, windows):
    times = [c["ms"] for c in trace["calls"] if c["kind"] == "count"]
    return sum(abs(w["score"] - sum(w["fromMs"] <= t < w["toMs"] for t in times))
               for w in windows)


def compare(records):
    errors = {"train": Counter(), "validation": Counter()}
    counts = Counter()
    seen = set()
    legacy = Counter()
    for r in sorted(records, key=lambda r: r["passId"] != "guided"):
        split = r["split"]
        if split not in errors or r["passId"] == "2" or r["sourceId"] in seen:
            continue
        windows = [w for w in r["windows"] if not w["timed"] and
                   (split == "train" or w["stratum"] == "random")]
        path = Path(r["path"])
        if not windows or path.name == "burst.json" or not path.is_file():
            continue
        if storage.source_id(path) != r["sourceId"]:
            raise ValueError("Reviewed source changed")
        if r.get("legacy") or (path.suffix == ".jsonl" and storage.header(path).get("source") != "Jonglage desktop"
                               and "tickVersion" not in storage.header(path)):
            # Browser mosaics have variable-rate preview frames and a different
            # referee. Compare their saved totals separately. Never train on calls.
            if r.get("moviePath") and storage.source_id(r["moviePath"]) != r["videoSha256"]:
                raise ValueError("Reviewed WebM changed")
            seen.add(r["sourceId"])
            legacy["reviewed"] += len(windows)
            legacy["reportedPoints"] += sum(w["score"] for w in windows)
            if path.name.endswith(".tracking.jsonl"):
                events = [dict(ms=row["time"] - r["startAt"], kind=row["kind"])
                          for row in storage.rows(path) if row["type"] == "decision"]
                legacy["paired"] += len(windows)
                legacy["browserAbsoluteError"] += absolute_error(dict(calls=events), windows)
            continue
        baseline = export(path)
        if not baseline["cleanTeam"]:
            counts["excludedTakes"] += 1
            continue
        seen.add(r["sourceId"])
        counts[split] += len(windows)
        counts["withoutExactReplay"] += int(not baseline["parity"])
        errors[split]["rules"] += absolute_error(baseline, windows)
        with tempfile.TemporaryDirectory(dir=storage.ROOT) as folder:
            model = Path(folder) / "trial.json"
            for margin, width in ((-.5, 9), (.5, 9), (0, 7), (0, 11)):
                storage.save(model, envelope(baseline["features"],
                                            dict(kind="margin", margin=margin, width=width)))
                trace = export(path, model)
                errors[split][f"margin {margin:+g} width {width}"] += absolute_error(trace, windows)
    selected = min(errors["train"], key=errors["train"].get, default=None)
    return dict(purpose="Exploratory count error only. Misses and extras may cancel.",
                reviewedWindows=counts, legacy=legacy, trainingAbsoluteError=errors["train"], selected=selected,
                validationAbsoluteError=errors["validation"].get(selected),
                validationRulesError=errors["validation"].get("rules"))


if __name__ == "__main__":
    print(json.dumps(compare(annotations.latest()), indent=2))
