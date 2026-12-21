"""Synthetic practice sessions and mouse-only checks in an isolated folder."""
import json
import os
from pathlib import Path
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

from PySide6.QtCore import Qt
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication

import annotations
import experiment_guide as guide
import storage
import test_experiments
import test_proposals
import train


class Checks(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.enterContext(patch.object(storage, "RECORDINGS", self.root))

    def log(self, name, stamp):
        record = test_proposals.take(self.root, name, stamp)
        path = Path(record["path"])
        lines = path.read_text().splitlines()
        lines[0] = json.dumps(dict(json.loads(lines[0]), sessionStartAt=stamp))
        path.write_text("\n".join(lines))
        return dict(record, sourceId=storage.source_id(path), sessionStartAt=stamp,
                    balls=[], windows=[annotations.window(0, 1000, "random", [], [], total=1)])

    def test_auto_replay_reads_closed_logs_without_labels(self):
        self.log("first", 10000)
        self.assertIn("two occasions", guide.check("replay").title)
        self.log("second", 20000)
        result = guide.check("replay")
        self.assertIn("gaps checked", result.title)
        self.assertIn("Straight line", result.details)
        self.assertEqual(annotations.history(), [])
        self.assertIn("match", guide.check("parity").title)

    def test_reserved_and_related_sources_never_used_for_diagnostics(self):
        training = self.log("train", 10000)
        annotations.seal(training)
        for i, split in enumerate(("test", "validation"), 2):
            held = self.log(split, i * 10000)
            annotations.seal(held)
            self.log(split + "-copy", i * 10000)
        exposed = self.log("exposed", 40000)
        annotations.seal(dict(exposed, split="train"))
        annotations.reveal(exposed["sourceId"])
        training_rows, known, blocked = guide._practice()
        self.assertEqual([r["session"] for r in training_rows], [training["session"]])
        with patch.object(storage, "source_id", wraps=storage.source_id) as hashed:
            candidates = guide._logs(known, blocked, 2)
            hashed.assert_called_once_with(Path(training["path"]))
        self.assertEqual(len(candidates), 1)
        storage.save(train.used(training["session"]), {})
        self.assertEqual(guide._logs(*guide._practice()[1:], 2), [])

    def test_practice_comparison_does_not_change_scoring_splits(self):
        records = [dict(test_proposals.take(self.root, name, stamp), split="train", sessionStartAt=stamp)
                   for name, stamp in (("first", 10000), ("second", 20000))]
        with patch.object(train, "study", side_effect=AssertionError("Unexpected validation read")):
            result = guide._touches("proposals", records)
        self.assertIn("touches noticed", result.title)
        self.assertEqual([r["split"] for r in records], ["train", "train"])

    def test_image_check_compares_only_permitted_sessions(self):
        first = test_experiments.burst(self.root, "train")
        second = test_experiments.burst(self.root, "validation", origin=9000)
        with patch("ball_guide.comparison_reviews", return_value=[first, second]), \
                patch("shutil.which", return_value="rustc"), \
                patch("vision.experiment", return_value=dict(validation=dict(random=dict(
                    native191=dict(positives=10, matches=9, detections=11))))) as experiment:
            result = guide.check("vision")
            self.assertIn("9 of 10", result.details)
            self.assertEqual(experiment.call_args.args[0], [first, second])

    def test_timing_never_uses_audio(self):
        path = self.root / "example.zip"
        path.touch()
        review = dict(path=str(path), startAt=1000, passId="1", windows=[dict(stratum="random")])
        with patch("timing.report", return_value=dict(laptopClock=None)) as report:
            guide._timing([review])
            report.assert_called_once_with(path, audio=False)

    def test_empty_checks_offer_short_safe_next_steps(self):
        for kind in guide.CHECKS:
            result = guide.check(kind)
            self.assertTrue(result.note)
            self.assertLess(len(result.note), 135)
            self.assertNotIn(str(self.root), result.note)
        self.assertEqual(guide.check("totals").next_tool, "guided")
        self.assertEqual(guide.check("contacts").next_tool, "coach")

    def test_click_through_duplicate_run_and_close(self):
        with patch.dict(os.environ, QT_QPA_PLATFORM="offscreen"):
            app = QApplication.instance() or QApplication([])
        window = guide.CheckWindow("replay")
        window.show()
        self.addCleanup(window.close)

        def wait(predicate):
            stop = time.monotonic() + 8
            while not predicate():
                app.processEvents()
                self.assertLess(time.monotonic(), stop)
                time.sleep(.005)
            app.processEvents()

        def click(widget):
            self.assertTrue(widget.isEnabled() and widget.isVisible())
            QTest.mouseClick(widget, Qt.MouseButton.LeftButton)
            app.processEvents()

        ready = threading.Event()
        def delayed(kind):
            ready.wait(2)
            return guide.Result("Checked", "Practice only", "Extra information")

        with patch.object(guide, "check", side_effect=delayed) as action:
            click(window.start)
            window.activate()
            self.assertFalse(window.choose.isEnabled())
            ready.set()
            wait(lambda: window.work is None)
            action.assert_called_once_with("replay")
            self.assertFalse(window.scroll.isVisible())
            click(window.toggle)
            self.assertTrue(window.scroll.isVisible())
            window.select("vision")
            ready.clear()
            click(window.start)
            window.close()
            self.assertFalse(window.isVisible())
            ready.set()
            wait(lambda: window.work is None)
        self.assertFalse((self.root / "experiment.lock").exists())
