"""Automatic practice training on synthetic motion, labels and native traces only."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import annotations
import session_fit as fit
import storage
import test_training
import train


class Practice(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.artifact = self.root / "practice/automatic.json"

    def browser(self, name, scores, *, paired=False, session=None, offset=0):
        movie = self.root / f"{name}.webm"
        movie.write_bytes(name.encode())
        path = movie
        if paired:
            path = movie.with_suffix(".tracking.jsonl")
            path.write_bytes(b'{"type":"start","version":1}\n')
        windows, motion = [], []
        for i, score in enumerate(scores):
            lo, hi = i * 3000, (i + 1) * 3000
            w = annotations.window(lo, hi, "guided", [], [hi - 50], total=score)
            windows.append(dict(w, complete=True, ending="floor", pointTapsMs=[], edited=True))
            motion.extend([ms, i + 1 + ms % 7] for ms in range(lo, hi, 200))
        return dict(session=session or name, passId="guided", startAt=offset, split="train",
                    onePass=True, sourceId=storage.source_id(path), path=str(path),
                    moviePath=str(movie), videoSha256=storage.source_id(movie), legacy=True,
                    motion=motion, windows=windows, balls=[], team=paired)

    def questions(self, name, choices, *, day=0):
        record = self.browser(name, [], offset=day * 86400000)
        answers = []
        for kind, values in choices.items():
            for value in values:
                # Only one observable feature distinguishes these synthetic
                # choices. No referee output or running score is available.
                x = [0.] * len(fit.FEATURES)
                x[1] = fit.ANSWERS[kind].index(value) / 5
                answers.append(dict(kind=kind, ms=1000 * len(answers), features=x, answer=value))
        return dict(record, answers=answers, answerFeatures=list(fit.FEATURES))

    def reactions(self, name, choices, day=0):
        record = self.questions(name, choices, day=day)
        record["reactionFeatures"] = list(fit.REACTION_FEATURES)
        for a in record["answers"]:
            # Keep all ordinary tracking features identical. Only the local
            # geometry distinguishes the two kinds of contact.
            a["features"] = [1., .8] + [0.] * (len(fit.FEATURES) - 2)
            geometry = dict(faceViews=1, groinViews=1,
                            faceDistance=.2 if a["answer"] == "face" else 2.,
                            groinDistance=.15 if a["answer"] == "groin" else 1.5)
            a["reactionFeatures"] = [geometry.get(k, 0.) for k in fit.REACTION_FEATURES]
        return record

    def test_reaction_geometry_and_explicit_near_misses_check_a_fresh_game_once(self):
        choices = {"face": ["face", "head"], "upper": ["face", "head"],
                   "groin": ["groin", "knee"], "body": ["groin", "foot"]}
        annotations.seal(self.reactions("one", choices))
        result = fit.update()
        self.assertEqual(set(result["models"]), {fit.FACE, fit.GROIN})
        self.assertNotIn("Point scored", result["details"])
        data = train.read(self.artifact)
        self.assertEqual(data["reactionFeatures"], list(fit.REACTION_FEATURES))
        self.assertEqual(data["answerModels"][fit.FACE]["classes"], ["face", "head"])
        self.assertEqual(data["answerModels"][fit.GROIN]["classes"], ["groin", "leg"])
        self.assertEqual(len(data["answerModels"][fit.FACE]["mean"]),
                         len(fit.FEATURES) + len(fit.REACTION_FEATURES))
        for day in [1, 2]:
            if day == 2:
                # Do not evaluate a different pose schema as if it were the same model.
                data = train.read(self.artifact)
                data["reactionFeatures"].reverse()
                storage.save(self.artifact, data)
            annotations.seal(self.reactions(f"new{day}", {"face": ["head", "face"],
                                                           "groin": ["foot", "groin"]}, day))
            fit.update()
            checks = train.read(self.artifact)["answerChecks"]
            if day == 1:
                self.assertEqual(checks[fit.FACE], dict(matches=2, total=2))
                self.assertEqual(checks[fit.GROIN], dict(matches=2, total=2))
            else:
                self.assertEqual(checks, {})
            fit.update()
            self.assertEqual(train.read(self.artifact)["answerChecks"], {})
        self.assertFalse((self.root / "selection.json").exists())

    def test_older_and_incomplete_body_labels_never_supply_missing_reaction_negatives(self):
        positives = self.reactions("new", {"face": ["face"] * 2, "groin": ["groin"] * 2})
        annotations.seal(positives)
        choices = {"upper": ["head"] * 2, "body": ["knee", "foot", "head", "body"]}
        annotations.seal(self.questions("old", choices))
        stale = self.reactions("stale", choices)
        stale["reactionFeatures"].reverse()
        annotations.seal(stale)
        partial = self.reactions("missing", choices)
        for a in partial["answers"]:
            a["reactionFeatures"][fit.REACTION_FEATURES.index("faceViews")] = 0
            a["reactionFeatures"][fit.REACTION_FEATURES.index("groinViews")] = 0
        annotations.seal(partial)
        self.assertNotIn(fit.FACE, fit.update()["models"])
        data = train.read(self.artifact)
        self.assertNotIn(fit.GROIN, data["answerModels"])
        self.assertIn("Body part", data["answerModels"])
        self.assertNotIn("face", data["answerModels"]["Body part"]["classes"])
        self.assertNotIn("groin", data["answerModels"]["Body part"]["classes"])

    def test_special_contacts_can_teach_contact_without_counting_a_point_twice(self):
        record = self.reactions("one", {"face": ["face", "none"], "groin": ["groin", "none"]})
        for a in record["answers"]:
            if a["answer"] == "none":
                a["features"][1] = .25
        a = record["answers"][0]
        record["answers"].append(dict(a, kind="touch", answer="repeat"))
        annotations.seal(record)
        result = fit.update()
        self.assertEqual(result["models"], ["Player contact"])
        self.assertIn("Player contact · 4 marks", result["details"])
        self.assertIn("Point scored · 1 mark", result["details"])
        self.assertFalse(train.read(self.artifact)["passModels"])

    def test_marks_without_tracking_do_not_train_reactions_or_contacts(self):
        record = self.reactions("one", {"face": ["face", "head"] * 2,
                                        "groin": ["groin", "foot"] * 2,
                                        "body": ["face", "groin"]})
        for i, a in enumerate(record["answers"]):
            a["features"] = [] if i % 2 else [0.] * len(fit.FEATURES)
            if a["kind"] == "body":
                a.update(manual=True, features=[])
                a.pop("reactionFeatures")
        annotations.seal(record)
        result = fit.update()
        self.assertEqual(result["models"], [])
        self.assertNotIn("Player contact", result["details"])
        self.assertIn("without tracking", result["details"])
        self.assertIn("Marks saved", result["status"])
        self.assertEqual(train.read(self.artifact)["untrackedAnswers"], 10)

    def test_questions_alone_train_separate_models_and_check_a_fresh_game_once(self):
        labels = {kind: choices * 2 for kind, choices in fit.ANSWERS.items()}
        record = self.questions("one", labels)
        annotations.seal(record)
        with patch.object(train, "load") as native:
            result = fit.update()
            native.assert_not_called()
        self.assertEqual(result["rounds"], 0)
        self.assertEqual(set(result["models"]), {"Round ended", "Reason for reset", "Player contact",
                         "Point scored", "Type of touch", "High contacts", "Body part", "Ball visibility"})
        data = train.read(self.artifact)
        self.assertEqual(data["answerExamples"], len(record["answers"]))
        self.assertEqual(data["answerChecks"], {})
        self.assertEqual(data["passModels"], {})
        self.assertEqual(data["answerFeatures"], record["answerFeatures"])
        self.assertNotIn("answers", data)
        self.assertFalse((self.root / "selection.json").exists())
        # A new score decision can be tested without asking for the same
        # recording again. No physical session contributes twice to checks.
        annotations.seal(self.questions("two", {"touch": ["new", "repeat"], "upper": ["head"]}, day=2))
        result = fit.update()
        self.assertIn("before this update", result["details"])
        checks = train.read(self.artifact)["answerChecks"]
        self.assertEqual(checks["Point scored"]["total"], 2)
        self.assertEqual(checks["High contacts"]["total"], 1)
        fit.update()
        self.assertEqual(train.read(self.artifact)["answerChecks"], {})
        annotations.seal(self.questions("three", {"touch": ["repeat"]}, day=2))
        fit.update()
        self.assertEqual(train.read(self.artifact)["answerChecks"], {})

    def test_only_confirmed_answers_teach_and_headers_do_not_imply_points(self):
        record = self.questions("one", {"upper": ["head", "none", "head", "none"],
                                        "touch": ["new", "repeat", "new", "repeat", "lift", "new"]})
        a = record["answers"]
        a[4]["skipped"] = True
        a[5]["confirmed"] = False
        a[6]["answer"] = "unsure"
        a[7]["features"] = [5.]
        a[8]["ambiguous"] = True
        a.extend([a[0], dict(a[9], answer="none")])
        annotations.seal(record)
        result = fit.update()
        self.assertEqual(result["models"], ["High contacts"])
        self.assertEqual(train.read(self.artifact)["answerExamples"], 4)
        self.assertNotIn("Point scored", result["details"])
        record["answerFeatures"] = list(reversed(fit.FEATURES))
        annotations.seal(record)
        self.assertEqual(fit.update()["models"], [])
        self.assertEqual(train.read(self.artifact)["answerExamples"], 0)

    def test_colour_summary_uses_only_consistent_visible_clicks(self):
        record = self.questions("one", {"ball": ["visible"] * 3 + ["hidden"] * 2})
        for a in record["answers"][:3]:
            a["sample"] = dict(quality=.9, chroma=.7, hue=220., support=25, spread=6.)
        annotations.seal(record)
        result = fit.update()
        self.assertEqual(result["models"], ["Ball visibility"])
        self.assertIn("Ball colour", result["details"])
        calibration = train.read(self.artifact)["ballCalibration"]
        self.assertEqual((calibration["support"], calibration["hidden"]), (3, 2))
        self.assertAlmostEqual(calibration["hue"], 220.)
        storage.save(train.used("one"), {"model": "reserved"})
        fit.update()
        self.assertEqual(train.read(self.artifact)["ballCalibration"], {})

    def test_voluntary_clicks_without_tracking_can_teach_colour_only(self):
        record = self.questions("one", {"ball": ["visible"] * 3 + ["hidden"] * 2,
                                        "touch": ["new", "repeat"] * 2,
                                        "reset": ["floor", "hand"] * 2})
        for a in record["answers"]:
            a.update(manual=True, features=[])
            if a["answer"] == "visible":
                a["sample"] = dict(quality=.9, chroma=.7, hue=220., support=25, spread=6.)
        annotations.seal(record)
        result = fit.update()
        self.assertEqual(result["models"], [])
        self.assertIn("ball colour", result["status"])
        self.assertIn("Saved without tracking · 13 marks", result["details"])
        data = train.read(self.artifact)
        self.assertEqual(data["untrackedAnswers"], 13)
        self.assertEqual(data["ballCalibration"]["support"], 3)
        self.assertEqual(data["ballCalibration"]["hidden"], 2)
        self.assertFalse(data["answerModels"])
        self.assertFalse(data["passModels"])

    def test_single_class_or_identical_cues_do_not_claim_training(self):
        sample = self.questions("one", {"touch": ["new"] * 4, "reset": ["hand", "still"] * 2})
        for answer in sample["answers"]:
            answer["features"] = [0.] * len(fit.FEATURES)
        annotations.seal(sample)
        result = fit.update()
        self.assertEqual(result["models"], [])
        self.assertIn("collecting examples", result["details"])

    def test_motion_totals_work_without_tracking_or_timed_labels(self):
        video = self.browser("solo", [0, 1, 4])
        first = annotations.seal(video)
        with patch.object(fit, "_pass_models", return_value={}), patch.object(train, "load") as native:
            pending = fit.update()
            self.assertEqual(pending["models"], [])
            self.assertIn("1 more full round", pending["status"])
            second = annotations.seal(self.browser("paired", [1, 2, 5], paired=True))
            done = fit.update()
            native.assert_not_called()
        self.assertEqual(done["models"], [fit.COUNT_NAME])
        self.assertEqual(done["rounds"], 6)
        data = train.read(self.artifact)
        self.assertTrue(data["practiceOnly"])
        self.assertEqual(data["countExamples"], 6)
        self.assertEqual(set(data["seals"]), {first["seal"], second["seal"]})
        features = [x for x, _ in fit._round_features(video["motion"], video["windows"])]
        estimates = [fit.estimate(data["countModel"], x) for x in features]
        self.assertLess(estimates[0], estimates[-1])
        self.assertNotIn(str(self.root), self.artifact.read_text())
        self.assertFalse(train.vault().exists())
        self.assertFalse((self.root / "selection.json").exists())

    def test_skips_edits_and_revisions(self):
        record = self.browser("old", [1, 4, 2, 6, 8, 1])
        record["windows"][0]["skipped"] = True
        record["windows"][1]["complete"] = False
        record["windows"][2]["scored"] = False
        record["motion"] = [[t, v] for t, v in record["motion"] if t < 9600 or t > 11600]
        annotations.seal(record)
        record["windows"][-1]["score"] = 2
        latest = annotations.seal(record)
        self.assertEqual(fit.update()["rounds"], 3)
        data = train.read(self.artifact)
        self.assertEqual(data["seals"], [latest["seal"]])
        self.assertEqual(data["countExamples"], 2)
        self.assertIsNone(data["countModel"])

    def test_missing_and_changed_recordings_revoke_practice_on_rebuild(self):
        first = annotations.seal(self.browser("old", [1, 2, 3, 5]))
        second = annotations.seal(self.browser("other", [1, 2, 3, 4], paired=True))
        self.assertEqual(fit.update()["rounds"], 8)
        Path(first["moviePath"]).unlink()
        Path(second["moviePath"]).write_bytes(b"edited")
        self.assertEqual(fit.update()["models"], [])
        self.assertEqual(train.read(self.artifact)["seals"], [])

    def test_motion_comparison_runs_before_fit_once_on_an_unseen_session(self):
        annotations.seal(self.browser("first", [1, 2, 4, 6]))
        self.assertEqual(fit.update()["comparison"], "")
        previous = train.read(self.artifact)["countModel"]
        second = self.browser("second", [0, 0, 0])
        second["recordedAt"] = 86400000  # Unlike startAt, calendar time spans sessions.
        rows = list(fit._round_features(second["motion"], second["windows"]))
        for i, (x, _) in enumerate(rows):
            second["windows"][i]["score"] = round(fit.estimate(previous, x)) + int(i == 1)
        annotations.seal(second)
        with patch.object(fit, "estimate", wraps=fit.estimate) as predict:
            result = fit.update()
        self.assertIn("2 of 3 rounds", result["comparison"])
        self.assertEqual([call.args[0] for call in predict.call_args_list[:3]], [previous] * 3)
        self.assertEqual(train.read(self.artifact)["countExamples"], 7)
        self.assertEqual(fit.update()["comparison"], "")

    def test_other_file_from_same_day_and_revisions_never_become_checks(self):
        annotations.seal(self.browser("first", [1, 2, 4, 6]))
        fit.update()
        other = self.browser("other", [5, 6], offset=10000)
        annotations.seal(other)
        self.assertEqual(fit.update()["comparison"], "")
        annotations.seal(other)
        self.assertEqual(fit.update()["comparison"], "")

    def test_corrupt_previous_estimate_does_not_block_learning(self):
        annotations.seal(self.browser("first", [1, 2, 4, 6]))
        fit.update()
        data = train.read(self.artifact)
        data["countModel"]["trees"] = [[dict(left=1, right=1, feature=0, threshold=9)] * 2]
        storage.save(self.artifact, data)
        annotations.seal(self.browser("second", [1, 3], offset=86400000))
        result = fit.update()
        self.assertEqual(result["comparison"], "")
        self.assertEqual(result["models"], [fit.COUNT_NAME])
        self.assertEqual(train.read(self.artifact)["countExamples"], 6)

    def test_held_out_revealed_and_used_sessions_never_opened(self):
        for i, split in enumerate(("validation", "test")):
            sample = self.browser(split, [1, 2], offset=(i+1) * 86400000)
            for w in sample["windows"]:
                w["stratum"] = "random"
            annotations.seal(dict(sample, split=split, passId="1"))
            annotations.seal(self.browser(f"related{i}", [1, 2], offset=sample["startAt"]))
        revealed = annotations.seal(self.browser("revealed", [1, 2]))
        annotations.reveal(revealed["sourceId"])
        annotations.seal(self.browser("consumed", [3, 4]))
        storage.save(train.used("consumed"), {"model": "other"})
        with patch.object(fit, "_unchanged") as opened:
            self.assertEqual(fit.update()["rounds"], 0)
            opened.assert_not_called()

    def test_untimed_zip_rounds_can_train_counts_but_never_native_passes(self):
        record = self.browser("legacy", [0, 2, 3, 5])
        movie = Path(record.pop("moviePath"))
        path = self.root / "legacy.zip"
        with ZipFile(path, "w") as archive:
            archive.write(movie, "game.mp4")
            archive.writestr("game.tracking.jsonl", b'{"type":"start","version":1}\n')
        annotations.seal(dict(record, path=str(path), team=True, legacy=False,
                              sourceId=storage.source_id(path)))
        with patch.object(train, "load") as native:
            self.assertEqual(fit.update()["models"], [fit.COUNT_NAME])
            native.assert_not_called()

    def test_fresh_mapped_points_train_real_native_classifiers_without_player_ids(self):
        start = 1_000_000
        log = self.root / "synthetic.tracking.jsonl"
        trace = test_training.synthetic(log, start, 24)
        path = self.root / "native.zip"
        clock = json.dumps(list(range(start, start + 25000, 50))).encode()
        movie = b"synthetic"
        with ZipFile(path, "w") as archive:
            archive.write(log, "game.tracking.jsonl")
            archive.writestr("game.mp4", movie)
            archive.writestr("laptop-frames.json", clock)
        w = annotations.window(0, 25000, "guided", [], [], clock="laptop-synced")
        taps = list(range(1000, 25000, 2000))
        w.update(touchesMs=taps, pointTapsMs=taps, score=len(taps), complete=True, edited=False)
        record = dict(path=str(path), team=True, legacy=False, passId="guided", onePass=True,
                      sourceId=storage.source_id(path), startAt=start, session="native", split="train",
                      videoSha256=hashlib.sha256(movie).hexdigest(),
                      clockSha256=hashlib.sha256(clock).hexdigest(), balls=[], windows=[w])
        annotations.seal(record)
        before = annotations.history()
        result = fit.update()
        self.assertEqual(result["models"], ["Logistic", "Gradient boosting", "Trajectory network"])
        self.assertEqual(annotations.history(), before)
        self.assertEqual(train.read(self.artifact)["passExamples"], len(trace["candidates"]))
        self.assertFalse(train.vault().exists())
        self.assertFalse((self.root / "selection.json").exists())
        w["edited"] = True
        annotations.seal(record)
        with patch.object(train, "load") as native:
            self.assertEqual(fit.update()["models"], [])
            native.assert_not_called()
