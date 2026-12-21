"""Use synthetic local movies to exercise the quick teaching path end to end."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import annotations as labels
import guided
import storage
import test_review


class Guided(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.fixture = test_review.Teaching()
        self.fixture.root = self.root
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.enterContext(patch.object(storage, "RECORDINGS", self.root))
        self.enterContext(patch.dict(os.environ, JONGLAGE_FOOTAGE=""))

    def queue(self, path=None):
        queue = guided.Queue(path)
        self.addCleanup(queue.close)
        return queue

    def video(self, start=1000, capture=900, clock=True):
        times = [start + t * 50 for t in range(6)] if clock else None
        path = self.fixture.mosaic(True, times)
        alternate = path.with_name(f"video-{start}.zip")
        with ZipFile(path) as src, ZipFile(alternate, "w") as dst:
            for name in src.namelist():
                data = src.read(name)
                if name.endswith(".jsonl"):
                    rows = [json.loads(row) for row in data.splitlines()]
                    rows[0].update(at=start, sessionStartAt=capture)
                    data = "\n".join(map(json.dumps, rows))
                dst.writestr(name, data)
        path.unlink()
        return alternate

    def test_native_video_hides_calls_and_preserves_original_resolution(self):
        path = self.video()
        queue = self.queue()
        clip = queue.open()
        self.assertEqual(clip.path, path)
        self.assertEqual(clip.times, [0, 50, 100, 150, 200, 250])
        image = clip.frame(0)
        self.assertEqual(image.shape, (720, 1280, 3))
        self.assertFalse(image[:64].any())
        self.assertTrue(clip.timed)
        self.assertFalse(clip.repeat)
        for i, action in enumerate([("lift",), ("legal", 1), ("legal", 1),
                                    ("legal", 2), ("floor",), ("legal", 2)]):
            clip.mark(i, *action)
        self.assertEqual(clip.score, 3)
        self.assertEqual([e["kind"] for e in clip.events],
                         ["lift", "legal", "repeat", "legal", "floor", "legal"])
        clip.mark(4, "legal", 2)
        self.assertEqual(clip.score, 2)
        self.assertTrue(clip.undo())
        self.assertEqual(clip.score, 3)
        self.assertIn("saved", clip.save())
        self.assertFalse(queue.choices())
        self.assertFalse(self.queue().choices())
        self.assertFalse(list((self.root / "work").iterdir()))
        with self.assertRaises(ValueError):
            clip.save()
        record, = labels.history()
        self.assertEqual((record["session"], record["split"], record["passId"]), ("play-900", "train", "1"))
        self.assertEqual(record["windows"][0]["touchesMs"], [50, 150, 250])
        self.assertEqual(record["windows"][0]["endsMs"], [200])

    def test_repeat_is_later_new_blind_pass_then_done(self):
        self.video()
        first = self.queue().open()
        first.mark(1, "legal", 1)
        first.save()
        saved = labels.history()[0]["savedAt"]
        with patch("time.time_ns", return_value=(saved + guided.REPEAT_AFTER_MS) * 1_000_000):
            repeat = self.queue().open()
            self.assertTrue(repeat.repeat)
            self.assertEqual(repeat.events, [])
            repeat.mark(1, "legal", 2)
            repeat.save()
            self.assertFalse(self.queue().choices())
        self.assertEqual(labels.pilot()["matched"], 1)
        self.assertEqual([r["passId"] for r in labels.history()], ["1", "2"])

    def test_totals_even_if_timing_is_unusable(self):
        self.video(clock=False)
        clip = self.queue().open()
        self.assertFalse(clip.timed)
        with self.assertRaises(ValueError):
            clip.mark(0, "floor")
        with self.assertRaises(ValueError):
            clip.save()
        clip.save(0)
        w = labels.history()[0]["windows"][0]
        self.assertEqual(w["totalOnly"], 0)
        self.assertFalse(w["timed"])

    def test_summary_does_not_invent_contact_times(self):
        self.video()
        clip = self.queue().open()
        clip.mark(1, "legal", 1)
        clip.save(5)
        w = labels.history()[0]["windows"][0]
        self.assertEqual((w["score"], w["events"], w["touchesMs"]), (5, [], None))

    def test_duplicate_laptop_frame_keeps_only_the_human_count(self):
        self.fixture.mosaic(True, [1000, 1050, 1050, 1150, 1200, 1250])
        clip = self.queue().open()
        clip.mark(1, "legal", 1)
        clip.mark(2, "legal", 2)
        self.assertIn("only the total", clip.save())
        w = labels.history()[0]["windows"][0]
        self.assertEqual((w["totalOnly"], w["events"], w["touchesMs"]), (2, [], None))

    def test_variable_rate_webm_total_and_related_tracking_source(self):
        path = self.fixture.webm()
        log = path.with_suffix(".tracking.jsonl")
        log.write_text('{"type":"start","at":1200,"version":1,"team":true}\n')
        with patch.dict(os.environ, JONGLAGE_FOOTAGE=str(path.parent)):
            clip = self.queue().open()
            self.assertFalse(clip.timed)
            self.assertEqual(clip.times, [0, 100, 400, 950])
            self.assertFalse(clip.frame(2)[:64].any())
            clip.save(4)
            self.assertFalse(self.queue().choices())
        record, = labels.history()
        self.assertEqual((record["path"], record["moviePath"]), (str(log), str(path)))
        self.assertEqual((record["passId"], record["windows"][0]["totalOnly"]), ("guided", 4))

    def test_selection_and_skip_do_not_save(self):
        old = self.video(clock=False)
        fresh = self.video(start=2000)
        self.assertEqual(self.queue().open().path, fresh)
        queue = self.queue(old)
        self.assertEqual(queue.open().path, old)
        queue.skip()
        self.assertEqual(queue.open().path, fresh)
        self.assertEqual(labels.history(), [])
        self.assertTrue(self.queue(self.root / "missing.zip").notice)

    def test_same_capture_uses_existing_manual_assignment(self):
        self.video()
        labels.seal(self.fixture.record(path=str(self.root / "other.zip"), sessionStartAt=900))
        self.queue().open().save(4)
        self.assertEqual([r["session"] for r in labels.history()], ["day-one", "day-one"])

    def test_unrelated_log_cannot_reopen_reserved_footage(self):
        import hashlib
        path = self.video()
        with ZipFile(path) as take:
            digest = hashlib.sha256(take.read("source.mp4")).hexdigest()
        labels.seal(self.fixture.record(path=str(self.root / "reserved.zip"), split="test",
                                        sessionStartAt=500, videoSha256=digest))
        with self.assertRaisesRegex(ValueError, "reserved"):
            self.queue().open()
        self.assertEqual(len(labels.history()), 1)

    def test_holdout_and_revealed_capture_never_offered(self):
        self.video()
        labels.seal(self.fixture.record(path=str(self.root / "other.zip"), split="validation",
                                        sessionStartAt=900))
        self.assertFalse(self.queue().choices())
        self.video(start=8000, capture=2000)
        labels.seal(self.fixture.record(path=str(self.root / "other1.zip"), session="other",
                                        sourceId="another", sessionStartAt=2000))
        labels.reveal("another")
        self.assertFalse(self.queue().choices())

    def test_conflicting_annotation_while_open_fails_closed(self):
        self.video()
        clip = self.queue().open()
        labels.seal(self.fixture.record(path=str(self.root / "other.zip"), split="test", sessionStartAt=900))
        with self.assertRaises(ValueError):
            clip.save(4)
        self.assertEqual(len(labels.history()), 1)

    def test_changed_file_blocks_save(self):
        path = self.video()
        clip = self.queue().open()
        with ZipFile(path, "a") as out:
            out.writestr("extra", "modified")
        with self.assertRaisesRegex(ValueError, "recording changed"):
            clip.save(4)
        self.assertFalse(labels.history())


if __name__ == "__main__":
    unittest.main()
