"""Click through scoring with temporary games, including the real offline fit."""
import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch

from PySide6.QtCore import Qt
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication

import annotations
import coach
import storage
import test_training
import train


class Coaching(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with patch.dict(os.environ, QT_QPA_PLATFORM="offscreen"):
            cls.app = QApplication.instance() or QApplication([])

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.enterContext(patch.object(storage, "RECORDINGS", self.root))
        self.enterContext(patch.dict(os.environ, JONGLAGE_FOOTAGE="", JONGLAGE_DASHBOARD="coach"))
        self.selection = self.root / "selection.json"

    def wait(self):
        end = time.monotonic() + 40
        while self.w.work or (self.w.review and self.w.review.work):
            self.assertLess(time.monotonic(), end)
            self.app.processEvents()
            time.sleep(.005)
        self.app.processEvents()

    def open(self, path=None):
        self.w = coach.Coach(path)
        self.addCleanup(self.w.close)
        self.w.show()
        self.wait()
        return self.w

    def click(self, text):
        w = self.w
        self.assertTrue(w.primary.isVisible(), w.question.text())
        self.assertEqual(w.primary.text(), text, w.hint.text())
        QTest.mouseClick(w.primary, Qt.MouseButton.LeftButton)
        self.wait()

    def test_setup_is_a_request_only(self):
        w = self.open()
        self.assertEqual(w.primary.text(), "Set up recording")
        self.assertFalse(w.menu.isVisible())
        self.assertFalse(self.selection.exists())
        self.assertEqual(annotations.history(), [])

    def test_new_clip_returns_to_coach_without_more_tasks(self):
        import test_score_path
        source = test_score_path.ScorePath()
        source.setUp()
        self.addCleanup(source.doCleanups)
        w = self.open(source.video(1000, capture=900))
        review = w.review
        self.assertTrue(review.isVisible())
        QTest.mouseClick(review.play, Qt.MouseButton.LeftButton)
        QTest.qWait(600)
        self.assertTrue(review.reached_end)
        QTest.mouseClick(review.save, Qt.MouseButton.LeftButton)
        self.wait()
        self.assertFalse(w.review)
        self.assertTrue(w.isVisible())
        self.assertIn("saved", w.caption.text())
        self.assertEqual(len(annotations.history()), 1)
        self.assertFalse(self.selection.exists())

    def test_compare_to_activation_and_restore(self):
        for i, split in enumerate(("train", "validation", "test", "test")):
            path = self.root / f"{i}.tracking.jsonl"
            start = (i + 1) * 1_000_000
            test_training.synthetic(path, start, rounds=True)
            events = [dict(ms=1000 + k * 1000 + 4000 * (k // 22), kind="legal",
                           player=str(((k // 2) if i == 0 else k) % 2)) for k in range(44)]
            w = annotations.window(0, 52000, "random", events, [25500, 51500], clock="laptop-synced")
            for n in (("1", "2") if i == 0 else ("1",)):
                annotations.seal(dict(sourceId=storage.source_id(path), path=str(path),
                                      session=f"s{i}", split=split, startAt=start, passId=n,
                                      windows=[w], balls=[], team=True))
        w = self.open()
        self.click("Compare methods")
        root = w.root
        self.assertFalse(self.selection.exists())
        self.assertFalse(train.receipt(root)["eligible"])
        self.click("Compare while playing")
        self.assertEqual(train.read(self.selection)["mode"], "shadow")
        self.click("Check progress")
        self.assertIn("0 of 100", w.question.text())
        test_training.synthetic(self.root / "shadow.tracking.jsonl", 9_000_000, 110, model=root / "model.json")
        self.click("Check again")
        self.assertFalse(train.used("s2").exists())
        self.click("Run final check")
        self.assertTrue(train.used("s2").exists())
        self.assertEqual(train.read(self.selection)["mode"], "shadow")
        self.click("Use for Team play")
        self.assertEqual(train.read(self.selection)["mode"], "active")
        w.load()
        self.wait()
        self.click("Restore standard rules")
        self.assertTrue(self.selection.exists())
        self.click("Restore rules")
        self.assertFalse(self.selection.exists())
