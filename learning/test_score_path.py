"""Use small synthetic movies, temporary labels and the real Rust replay checker."""
import json
import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import annotations as labels
import guided
import storage
import test_review
import test_training
import train


class ScorePath(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.enterContext(patch.object(storage, "RECORDINGS", self.root))
        self.enterContext(patch.dict(os.environ, JONGLAGE_FOOTAGE=""))
        fixture = test_review.Teaching()
        fixture.root = self.root
        path = fixture.mosaic(True)
        path.unlink()
        self.movie = (self.root / "source.mp4").read_bytes()

    def queue(self, path=None, coach=True):
        queue = guided.Queue(path, coach=coach)
        self.addCleanup(queue.close)
        return queue

    def video(self, t, *, capture=None, with_clock=True, fresh=True, tick=True, movie_id=None):
        path = self.root / f"{t}.zip"
        head = dict(type="start", at=t, version=1, score=0, team=True, tickVersion=1,
                    sessionStartAt=capture, source="Jonglage desktop")
        rows = [head, dict(type="camera", camera=0, sourceOrder=0, width=480, height=270)]
        if tick:
            rows.append(dict(type="tick", at=t + 150))
        rows.append(dict(type="stop", at=t + 300))
        with ZipFile(path, "w") as archive:
            # A standard MP4 free box distinguishes the synthetic source bytes.
            tag = (movie_id or t).to_bytes(8, "big")
            archive.writestr("source.mp4", self.movie + b"\0\0\0\x10free" + tag)
            archive.writestr("source.tracking.jsonl", "\n".join(map(json.dumps, rows)))
            if with_clock:
                clock = [t + 50 * i - (0 if fresh else 250) for i in range(6)]
                archive.writestr("laptop-frames.json", json.dumps(clock))
        return path

    def pilot(self, repeat=True):
        path = self.root / "practice.tracking.jsonl"
        test_training.synthetic(path, 100000)
        events = [dict(ms=(k + 1) * 1000, kind="legal", player=str(1 + (k // (2 if repeat else 1)) % 2))
                  for k in range(44)]
        w = labels.window(0, 45000, "random", events, [], clock="laptop-synced")
        for n in ("1", "2"):
            labels.seal(dict(sourceId=storage.source_id(path), path=str(path), session="p",
                             split="train", startAt=100000, sessionStartAt=99000,
                             passId=n, windows=[w], balls=[], team=True))
        self.assertTrue(labels.timing_passed())

    def check_clip(self, purpose, *, complete=True):
        queue = self.queue()
        clip = queue.open()
        self.assertEqual(clip.purpose, purpose)
        if complete:
            clip.mark(0, "floor")
        clip.mark(2, "legal", 1)
        clip.mark(4, "floor")
        clip.save()
        self.assertFalse(queue.choices())
        return clip

    def test_wait_and_repeat_reuse_only_the_original_sample(self):
        self.assertFalse(guided.progress()["available"])
        self.video(1000, capture=900)
        self.assertEqual(guided.progress()["stage"], "practice")
        self.check_clip("train")
        first, = labels.history()
        self.assertEqual(guided.progress()["stage"], "wait")
        with patch("time.time_ns", return_value=(first["savedAt"] + guided.REPEAT_AFTER_MS) * 1000000):
            self.video(2000, capture=1900)
            self.assertEqual(guided.progress()["stage"], "repeat")
            clip = self.check_clip("train")
            self.assertTrue(clip.repeat)
            self.assertEqual(labels.intervals(first), labels.intervals(labels.history()[-1]))
            self.assertEqual(guided.progress()["matched"], 1)

    def test_no_old_clock_no_partial_or_manual_replay(self):
        old = self.video(1000, with_clock=False)
        self.video(2000, fresh=False)
        self.video(3000, tick=False)
        self.assertFalse(guided.progress()["available"])
        latest = self.video(5000, capture=4900)
        self.video(4000, capture=3900)
        self.assertTrue(self.queue(old).notice)
        self.assertFalse(self.queue(old).choices())
        self.assertEqual(self.queue().open().path, latest)
        self.assertEqual(self.queue(old, coach=False).open().path, old)

    def test_positive_only_training_stays_in_practice(self):
        self.pilot(repeat=False)
        self.assertEqual(guided.progress()["stage"], "practice")

    def test_independent_comparison_and_final_sessions(self):
        self.pilot()
        self.assertEqual(guided.progress()["stage"], "validation")
        self.video(150000, capture=99000)
        self.video(160000)  # No capture stamp, same local day.
        self.assertFalse(guided.progress()["available"])
        first = self.video(180000, capture=170000)
        self.check_clip("validation")
        self.assertTrue(self.queue(first, coach=False).notice)
        self.assertEqual(guided.progress()["stage"], "test")
        self.video(190000, capture=170000)
        self.assertFalse(guided.progress()["available"])
        self.video(200000, capture=199000)
        self.check_clip("test")
        self.assertEqual(guided.progress()["tests"], 1)
        self.video(210000, capture=209000)
        self.check_clip("test")
        status = guided.progress()
        self.assertEqual((status["stage"], status["tests"], status["matched"]), ("ready", 2, 22))
        self.assertFalse(status["available"])
        # A new teaching recording is still useful once a comparison is ready.
        # Existing reserved games remain hidden, including an unseen clip from
        # the same capture as a test.
        old = [r["sourceId"] for r in labels.history() if r["split"] != "test"]
        reserved = self.video(220000, capture=209000)
        self.assertFalse(self.queue(reserved).choices())
        extra = self.video(230000, capture=99000)
        again = guided.Queue(coach=True, prior_sources=old)
        self.addCleanup(again.close)
        self.assertEqual(again.stage, "practice")
        clip = self.queue(extra).open()
        self.assertEqual(clip.purpose, "train")
        clip.mark(2, "legal", 1)
        clip.save()
        self.assertEqual(guided.Queue(coach=True, prior_sources=old).stage, "ready")
        storage.save(train.used("play-199000"), {"model": "previous"})
        self.assertEqual(guided.progress()["stage"], "test")
        self.assertEqual(guided.progress()["tests"], 1)
        self.assertFalse(self.queue().choices())

    def test_cannot_relabel_or_reuse_test_after_open(self):
        self.pilot()
        self.video(210000, capture=209000)
        self.video(220000, capture=219000)
        queue = self.queue()
        clip = queue.open(1)
        with self.assertRaisesRegex(ValueError, "Nothing was reserved"):
            clip.save(total=3)
        self.check_clip("validation")
        with self.assertRaisesRegex(ValueError, "already reviewed or reserved"):
            clip.save()
        self.assertEqual(len(labels.history()), 3)

    def test_movie_alias_is_rejected_before_display(self):
        self.pilot()
        self.video(210000, capture=209000)
        self.check_clip("validation")
        self.video(220000, capture=219000, movie_id=210000)
        with self.assertRaisesRegex(ValueError, "reserved"):
            self.queue().open()

    def test_reserved_clip_requires_confirmation_before_display_and_final_save(self):
        from PySide6.QtCore import Qt
        from PySide6.QtTest import QTest
        from PySide6.QtWidgets import QPushButton
        import guided_ui
        import test_guided_ui

        test_guided_ui.TeachingWindow.setUpClass()
        self.pilot()
        self.video(210000, capture=209000)
        path = self.video(220000, capture=219000)
        window = guided_ui.TeachingWindow(self.queue())
        self.addCleanup(window.close)
        window.show()

        def wait():
            end = time.monotonic() + 10
            while window.work:
                self.assertLess(time.monotonic(), end)
                QTest.qWait(10)
            test_guided_ui.TeachingWindow.app.processEvents()

        def click(control):
            self.assertTrue(control.isVisible() and control.isEnabled())
            QTest.mouseClick(control, Qt.MouseButton.LeftButton)
            wait()

        wait()
        self.assertTrue(window.confirm.isVisible())
        self.assertFalse(window.video.isVisible())
        self.assertEqual(window.clip.path, path)
        self.assertEqual(len(labels.history()), 2)
        click(window.confirm)
        self.assertTrue(window.video.isVisible())
        self.assertFalse(window.switch.isVisible())
        click(window.next)
        click(next(b for b in window.findChildren(QPushButton) if b.text() == "Player 1"))
        for _ in range(4):
            click(window.next)
        self.assertIn("final", window.prompt.text())
        click(window.save)
        self.assertFalse(window.isVisible())
        saved = labels.history()[-1]
        self.assertEqual(saved["split"], "validation")
        self.assertEqual(saved["windows"][0]["touchesMs"], [50])
        self.assertEqual(guided.progress()["stage"], "test")


if __name__ == "__main__":
    unittest.main()
