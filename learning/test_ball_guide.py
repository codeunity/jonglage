"""Mouse-only ball lessons with synthetic, consent-marked photos."""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from PySide6.QtCore import QPointF, Qt
from PySide6.QtGui import QFontDatabase
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication

import annotations as labels
import ball_guide as guide
import storage
from test_experiments import burst
import vision


class BallGuide(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with patch.dict(os.environ, QT_QPA_PLATFORM="offscreen"):
            cls.app = QApplication.instance() or QApplication([])
        if os.name == "nt":
            for name in ("segoeui", "segoeuib", "seguisb"):
                QFontDatabase.addApplicationFont(str(Path(os.environ["SystemRoot"]) / "Fonts" / (name + ".ttf")))

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.root))

    def window(self):
        w = guide.BallGuide()
        self.addCleanup(w.close)
        w.resize(820, 540)
        w.show()
        self.app.processEvents()
        return w

    @staticmethod
    def point(photo, x, y):
        rect, factor = photo.target()
        return (rect.topLeft() + QPointF(x, y) * factor).toPoint()

    def click(self, widget, x=None, y=None):
        self.assertTrue(widget.isEnabled() and widget.isVisible())
        if x is None:
            QTest.mouseClick(widget, Qt.MouseButton.LeftButton)
        else:
            QTest.mouseClick(widget, Qt.MouseButton.LeftButton, pos=self.point(widget, x, y))
        self.app.processEvents()

    def test_mouse_lesson_resumes_and_preserves_geometry(self):
        burst(self.root, "train")
        w = self.window()
        self.assertFalse(w.edit.isVisible())
        self.click(w.photo, 111, 127)
        self.assertTrue(w.reset.isVisible())
        self.assertFalse(labels.history())
        self.click(w.reset)
        self.click(w.photo, 111, 127)
        QTest.mouseMove(w.photo, self.point(w.photo, 119, 127))
        self.click(w.photo, 119, 127)
        self.assertEqual(guide.status()["marked"], 1)
        saved, = labels.latest()
        self.assertEqual(saved["windows"], [])
        self.assertEqual(saved["split"], "train")
        sample = vision.Burst(saved)
        self.assertEqual(list(sample.labels), [7])
        for value, expected in zip(sample.labels[7], (111, 127, 8), strict=True):
            self.assertAlmostEqual(value, expected, delta=.8)
        self.click(w.skip)
        self.click(w.empty)
        self.assertTrue(w.more.isVisible())
        self.assertFalse(w.photo.isVisible())
        self.assertEqual(guide.status()["negatives"], 1)
        self.assertEqual(guide.status()["available"], 13)
        self.click(w.edit)
        self.click(w.skip)
        self.assertEqual(guide.status()["negatives"], 1)
        self.click(w.edit)
        QTest.mousePress(w.photo, Qt.MouseButton.LeftButton, pos=self.point(w.photo, 55, 120))
        QTest.mouseRelease(w.photo, Qt.MouseButton.LeftButton, pos=self.point(w.photo, 63, 120))
        self.app.processEvents()
        self.assertEqual(len(labels.history()), 3)
        self.assertEqual(guide.status()["positives"], 2)
        self.assertEqual(guide.status()["available"], 13)
        self.click(w.done)
        other = self.window()
        self.assertEqual(other.queue[0][1], "000.png")
        self.click(other.empty)
        self.assertEqual(guide.status()["marked"], 3)

    def test_reserved_sessions_and_invalid_samples_never_appear(self):
        for index, split in enumerate(("validation", "test", "train")):
            origin = 1000 * (index + 1)
            data = burst(self.root, split, origin=origin)
            labels.seal(dict(data, startAt=origin, sessionStartAt=origin))
            if split == "train":
                labels.reveal(data["sourceId"])
        for index, overrides in enumerate((dict(consent=False), dict(source="phone"), dict(width=16))):
            path = Path(burst(self.root, str(index), origin=8000 + index)["path"])
            storage.save(path, dict(storage.header(path), **overrides))
        self.assertFalse(self.window().photo.isVisible())
        self.assertEqual(guide.status()["available"], 0)
        self.assertEqual(guide.comparison_reviews(), [])

    def test_changed_or_reserved_after_open_fails_closed(self):
        data = burst(self.root, "train")
        sample, = guide.library()
        (Path(data["path"]).parent / "012.png").write_bytes(b"changed")
        with self.assertRaises(ValueError):
            sample.answer("007.png", None)
        self.assertFalse(labels.history())
        other = burst(self.root, "second", origin=5000)
        sample = guide.library()[0]
        labels.seal(dict(other, sessionStartAt=5000, startAt=5000, split="test"))
        with self.assertRaises(ValueError):
            sample.answer("007.png", None)
        self.assertEqual(len(labels.history()), 1)

    def test_comparison_keeps_physical_sessions_together_and_training_only(self):
        burst(self.root, "one", origin=1000)
        burst(self.root, "two", origin=2000)
        path = Path(burst(self.root, "three", origin=3000)["path"])
        storage.save(path, dict(storage.header(path), sessionStartAt=2000))
        for sample in guide.library():
            sample.answer("007.png", (111, 127, 8))
            sample.answer("011.png", None)
        before = labels.latest()
        self.assertTrue(all(r["split"] == "train" for r in before))
        rows = guide.comparison_reviews()
        self.assertEqual([r["split"] for r in rows], ["validation", "validation", "train"])
        self.assertEqual(guide.status(), dict(available=39, marked=6, sessions=2,
                         trainSessions=1, validationSessions=1, positives=3, negatives=3,
                         trainPositives=1, trainNegatives=1))
        self.assertTrue(all(len(vision.Burst(r).labels) == 2 for r in rows))
        self.assertEqual(labels.latest(), before)
        w = self.window()
        for _ in range(3):
            self.click(w.skip)
        self.click(w.compare)
        check = QApplication.instance().current_guide
        self.addCleanup(check.close)
        self.assertTrue(check.isVisible())
        self.assertEqual(check.start.text(), "Check photos")
        self.assertFalse(w.isVisible())

    def test_scan_does_not_duplicate_or_overwrite_existing_answers(self):
        burst(self.root, "train")
        first, = guide.library()
        stale, = guide.library()
        first.answer("007.png", None)
        with self.assertRaises(ValueError):
            stale.answer("006.png", (18, 30, 7))
        self.assertEqual(guide.status()["marked"], 1)
        self.assertFalse(guide.status()["validationSessions"])
