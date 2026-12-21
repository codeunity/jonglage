"""Synthetic-only tests. Build the native release before running this suite."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import numpy as np

import annotations
import classifiers
import manage
import scoring
import storage
import totals
import train


def synthetic(path, start, count=44, *, model=None, rounds=False):
    rows = [dict(type="start", at=start, team=True, score=0, version=1, tickVersion=1,
                 shadowModel=model.parent.name if model else None)]
    for i in range(4):
        rows.append(dict(type="camera", camera=i, sourceOrder=i, width=480, height=480))
    for k in range(count):
        t = start + 1000 + k * 1000 + (4000 * (k // 22) if rounds else 0)
        # First pass across the room, second pass in place. Two player labels
        # come from the simulated contact sequence, independently of any calls.
        x = .25 if (k // 2) % 2 == 0 else .7
        for offset, y in [(-210,.27),(-130,.35),(-60,.44),(0,.55),(65,.42),(130,.31),(210,.20)]:
            for i in range(4):
                ball = dict(x=x, y=y, r=.022, confidence=.82, hit=offset == 130,
                            hitTime=t if offset == 130 else None)
                rows.append(dict(type="ball", camera=i, time=t+offset, at=t+offset+15, value=ball))
        rows.append(dict(type="tick", at=t+350))
        if rounds and k % 22 == 21:
            for i in range(4):
                rows.append(dict(type="ball", camera=i, time=t+3500, at=t+3515, value=None))
            rows.append(dict(type="tick", at=t+3550))
    rows.append(dict(type="stop", at=t+(4000 if rounds else 1000)))

    def write():
        path.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")

    write()
    # Simulate the native logger. These rows verify the clock only and are
    # never used as target labels.
    trace = classifiers.export(path)
    score = 0
    for call in trace["calls"]:
        t = start + call["ms"]
        score += call["kind"] == "count"
        rows.insert(-1, dict(type="decision", at=t+call["delay"], time=t, kind=call["kind"],
                             score=score, views=0 if call["kind"] == "lost" else 4))
        if call["kind"] == "lost":
            score = 0
    if model:
        predictions = classifiers.check_logits(model, np.asarray([c["x"] for c in trace["candidates"]]))
        ticks = {r["at"]: r for r in rows if r["type"] == "tick"}
        for c, prediction in zip(trace["candidates"], predictions, strict=True):
            ticks[c["time"] + 350]["shadow"] = [
                dict(model=model.parent.name, time=c["time"], us=12, cameras=4,
                     rule=c["rule"], count=bool(prediction >= 0))]
    write()
    return classifiers.export(path)


class Teaching(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        vault = patch.object(storage, "ROOT", self.root)
        vault.start()
        self.addCleanup(vault.stop)

    def test_digest_ignores_zip_name_and_compression(self):
        log = self.root / "example.tracking.jsonl"
        log.write_bytes(b'{"version":1,"type":"start"}\r\n')
        z = self.root / "renamed.zip"
        with ZipFile(z, "w") as archive:
            archive.write(log, "inside.tracking.jsonl")
        self.assertEqual(storage.source_id(log), storage.source_id(z))
        log.write_bytes(log.read_bytes().replace(b"\r", b""))
        self.assertNotEqual(storage.source_id(log), storage.source_id(z))

    def test_measurement_honors_timing_strata_and_rounds(self):
        timed = dict(fromMs=0, toMs=2000, stratum="random", timed=True,
                     score=2, touchesMs=[400, 1000], endsMs=[200, 1500])
        calls = [dict(ms=t, kind=k, delay=350) for t, k in
                 [(250, "floor"), (330, "count"), (355, "count"), (1126, "unknown"), (1440, "hand")]]
        scores, delays = scoring.measure({"calls": calls}, [timed, dict(timed, stratum="guided"),
                                        dict(timed, timed=False, touchesMs=None, score=3)])
        self.assertEqual((scores["misses"], scores["extras"], scores["reachable"]), (1,1,1))
        self.assertEqual((scores["exact"], scores["totalError"], scores["totalsOnly"]), (1,1,1))
        self.assertEqual(len(delays), 2)
        self.assertEqual(list(scoring.pairs([10, 20], [135])), [(0, 0)])

    def test_native_model_parity_and_bad_data(self):
        path = self.root / "sim.tracking.jsonl"
        trace = synthetic(path, 1_000_000, 6)
        self.assertTrue(trace["parity"])
        self.assertGreater(len(trace["candidates"]), 0)
        rng = np.random.default_rng(42)
        x = rng.normal(size=(120, len(trace["features"].split(","))))
        y = (x[:,2] + x[:,3] > 0).astype(int)
        f = self.root / "classifier.json"
        tested = 0
        for _, model, logits in classifiers.variants(x, y, trace["features"]):
            storage.save(f, model)
            np.testing.assert_allclose(classifiers.check_logits(f, x), logits, atol=1e-8, rtol=1e-8)
            tested += 1
        self.assertEqual(tested, 7)
        model["featureHash"] = ""
        storage.save(f, model)
        with self.assertRaises(ValueError):
            classifiers.check_logits(f, x)

    def test_gate_requires_independent_evidence_and_no_tradeoffs(self):
        baseline = dict(sessions=2, rounds=10, exact=8, extras=2, p95DecisionMs=350)
        self.assertTrue(scoring.gates(baseline, baseline, None))
        self.assertTrue(scoring.gates(baseline, dict(baseline, extras=3), [.15, .30]))
        self.assertFalse(scoring.gates(baseline, baseline, [.15, .30]))

    def test_isolated_final_evaluation_and_activation(self):
        for i, split in enumerate(("train", "validation", "test", "test")):
            path = self.root / f"{i}.tracking.jsonl"
            start = (i+1) * 1_000_000
            trace = synthetic(path, start, rounds=True)
            self.assertTrue(trace["parity"])
            events = [dict(ms=1000 + k*1000 + 4000*(k//22), kind="legal",
                           player=str(((k//2) if i == 0 else k) % 2)) for k in range(44)]
            w = annotations.window(0, 52000, "random", events, [25500, 51500], clock="laptop-synced")
            for pass_id in (("1", "2") if i == 0 else ("1",)):
                annotations.seal(dict(sourceId=storage.source_id(path), path=str(path),
                                      session=f"s{i}", split=split, startAt=start, passId=pass_id,
                                      windows=[w], balls=[], team=True))
        root = train.fit()
        shadow = self.root / "shadow.tracking.jsonl"
        synthetic(shadow, 9_000_000, 110, model=root / "model.json")
        # An interrupted recording cannot consume reserved test sessions.
        bad = self.root / "broken.zip"
        bad.write_bytes(b"unfinished")
        with self.assertRaises(ValueError):
            train.final_test(root, [bad])
        self.assertFalse(train.used("s2").exists())
        data = train.final_test(root, [bad, shadow])
        self.assertTrue(data["eligible"])
        self.assertTrue(train.used("s2").exists())
        self.assertEqual({r["split"] for r in train.study()}, {"train", "validation"})
        manage.select(root, "active")
        self.assertEqual(train.read(self.root / "selection.json")["mode"], "active")
        shadow.write_bytes(b"edited")
        with self.assertRaises(ValueError):
            manage.select(root, "active")

    def test_total_only_training_is_exploratory(self):
        path = self.root / "total.tracking.jsonl"
        synthetic(path, 123000, 6)
        w = annotations.window(0, 7000, "guided", [], [], total=3)
        annotations.seal(dict(sourceId=storage.source_id(path), path=str(path), session="sample",
                              split="train", startAt=123000, passId="guided", windows=[w], balls=[]))
        self.assertFalse(train.study())
        result = totals.compare(annotations.latest())
        self.assertEqual(result["trainingAbsoluteError"]["rules"], 0)

    def test_whole_offline_pipeline(self):
        for i, split in enumerate(("train", "validation", "test", "test")):
            path = self.root / f"{i}.tracking.jsonl"
            start = (i+1) * 100_000
            trace = synthetic(path, start)
            self.assertTrue(trace["parity"])
            events = [dict(ms=1000 + k * 1000, kind="legal", player=str((k // 2) % 2)) for k in range(44)]
            w = annotations.window(0, 45000, "random", events, [], clock="laptop-synced")
            for pass_id in (("1", "2") if i == 0 else ("1",)):
                annotations.seal(dict(sourceId=storage.source_id(path), path=str(path),
                                  session=f"s{i}", split=split, startAt=start, passId=pass_id,
                                  windows=[w], balls=[], team=True))
        self.assertTrue(annotations.timing_passed())
        root = train.fit()
        manage.select(root, "shadow")
        self.assertEqual(train.read(self.root / "selection.json")["mode"], "shadow")
        with self.assertRaises(ValueError):
            manage.select(root, "active")
        shadow = self.root / "shadow.tracking.jsonl"
        synthetic(shadow, 9_000_000, 110, model=root / "model.json")
        evidence = train.verify_shadow(root, [shadow, shadow])
        self.assertEqual(evidence["comparisons"], 109)
        manage.select(None, "rules")
        self.assertFalse((self.root / "selection.json").exists())
        self.assertEqual(len(train.receipt(root)["tests"]), 2)
        (self.root / "0.tracking.jsonl").unlink()
        with self.assertRaises(ValueError):
            manage.select(root, "shadow")
