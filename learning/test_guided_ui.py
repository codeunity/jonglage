"""Use real mouse clicks, a private temporary vault and synthetic Team ZIPs."""
import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch

from PySide6.QtCore import QPoint, Qt
from PySide6.QtGui import QFontDatabase
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QPushButton

import annotations as labels
import guided
import guided_ui
import storage
import test_review


class TeachingWindow(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with patch.dict(os.environ, QT_QPA_PLATFORM="offscreen"):
            cls.app = QApplication.instance() or QApplication([])
        if os.name == "nt":
            # The offscreen Windows plugin has no system font lookup.
            for name in ("segoeui", "segoeuib", "seguisb"):
                QFontDatabase.addApplicationFont(str(Path(os.environ["SystemRoot"]) / "Fonts" / (name + ".ttf")))

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.enterContext(patch.object(storage, "RECORDINGS", self.root))
        self.enterContext(patch.dict(os.environ, JONGLAGE_FOOTAGE=""))

    def video(self, timed=True):
        fixture = test_review.Teaching()
        fixture.root = self.root
        path = fixture.mosaic(True, [1000 + t * 50 for t in range(6)] if timed else None)
        return path.rename(self.root / ("new.zip" if timed else "old.zip"))

    def open(self, path=None):
        self.window = window = guided_ui.TeachingWindow(guided.Queue(path))
        self.addCleanup(window.close)
        window.resize(950, 550)
        window.show()
        self.wait()
        return window

    def wait(self, condition=None):
        deadline = time.monotonic() + 10
        while self.window.work or (condition and not condition()):
            self.assertLess(time.monotonic(), deadline)
            self.app.processEvents()
            time.sleep(.005)
        self.app.processEvents()

    def click(self, widget):
        if isinstance(widget, str):
            widget, = [b for b in self.window.findChildren(QPushButton) if b.text() == widget and b.isVisible()]
        self.assertTrue(widget.isEnabled() and widget.isVisible())
        QTest.mouseClick(widget, Qt.MouseButton.LeftButton)
        self.wait()

    def test_timed_video_and_clickable_contacts(self):
        self.video()
        w = self.open()
        self.assertTrue(w.timed)
        self.assertFalse(w.save.isEnabled())
        self.assertTrue(w.slow.isChecked())
        self.assertEqual((w.video.image.width(), w.video.image.height()), (1280, 720))
        self.assertEqual(w.video.image.pixelColor(10, 10).red(), 0)
        self.click("Lift")
        self.click(w.next)
        self.click("Player 1")
        self.click(w.next)
        self.click("Player 1")
        self.assertIn("repeat", w.last.text())
        self.click(w.next)
        self.click(w.add)
        self.click("Player 3")
        self.click("Hand")
        self.click(w.undo)
        self.click(w.next)
        self.click("Floor")
        self.click(w.next)
        self.assertIn("laptop", w.prompt.text())
        self.assertEqual(w.clip.score, 2)
        self.click(w.save)
        self.assertTrue(w.done.isVisible())
        record, = labels.history()
        self.assertEqual(record["windows"][0]["touchesMs"], [50, 150])
        self.assertFalse(list((self.root / "work").iterdir()))

    def test_old_video_playback_count_and_skip(self):
        self.video(False)
        self.video()
        w = self.open()
        self.click(w.skip)
        self.assertFalse(w.touches.isVisible() or w.switch.isVisible())
        self.click(w.play)
        self.wait(lambda: w.reached_end)
        self.assertEqual(w.play.text(), "Replay")
        self.click(w.skip)
        self.assertTrue(w.timed)
        self.assertFalse(w.reached_end)
        self.assertEqual(w.clip.events, [])
        self.click(w.skip)
        self.click(w.play)
        self.wait(lambda: w.reached_end)
        self.click(w.plus)
        self.click(w.plus)
        self.click(w.minus)
        self.click(w.save)
        self.assertEqual(labels.history()[0]["windows"][0]["totalOnly"], 1)

    def test_save_just_a_total_on_unclear_video(self):
        self.video()
        w = self.open()
        self.click("Player 1")
        self.click(w.switch)
        self.assertEqual(w.total.value(), 1)
        self.click(w.plus)
        QTest.mouseClick(w.seek, Qt.MouseButton.LeftButton, pos=QPoint(w.seek.width() - 3, 10))
        self.assertEqual(w.i, 5)
        self.click(w.save)
        record, = labels.history()
        self.assertFalse(record["windows"][0]["timed"])
        self.assertEqual(record["windows"][0]["totalOnly"], 2)

    def test_empty_and_unavailable_selection(self):
        w = self.open()
        self.assertTrue(w.done.isVisible())
        self.assertFalse(w.change.isVisible())
        w.close()
        self.video()
        unavailable = self.open(self.root / "not-present.zip")
        self.assertIsNone(unavailable.clip)
        self.assertTrue(unavailable.change.isVisible())
        self.assertEqual(labels.history(), [])

    def test_close_while_opening_does_not_read_closed_decoder(self):
        self.video()
        window = guided_ui.TeachingWindow(guided.Queue())
        window.show()
        window.close()
        self.app.processEvents()
        self.assertIsNone(window.clip)
        self.assertFalse(list((self.root / "work").iterdir()))
        self.assertEqual(labels.history(), [])
