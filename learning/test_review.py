"""Synthetic, headless checks for the native teaching interface and label chain."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import cv2 as cv
import numpy as np

import annotations as labels
import review
import storage


def event(ms, kind="legal", player="1"):
    return dict(ms=ms, kind=kind, player=player)


class Teaching(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.enterContext(patch.object(storage, "RECORDINGS", self.root))

    def record(self, **kw):
        row = dict(sourceId="take", path=str(self.root / "take.zip"), startAt=1000,
                   session="day-one", split="train", passId="1", balls=[], seed=4,
                   windows=[labels.window(0, 9000, "random", [], [])])
        return {**row, **kw}

    def test_strata(self):
        intervals = labels.strata(50000, 13, 5, 5)
        self.assertEqual(intervals, labels.strata(50000, 13, 5, 5))
        for i, (start, end, kind) in enumerate(intervals):
            self.assertTrue(i * 10000 <= start < end <= (i + 1) * 10000)
            self.assertEqual((end - start, kind), (5000, "random"))
        self.assertEqual(labels.strata(184, 13, 5, 5), [(0, 184, "random")])

    def test_team_rule_recomputed_after_split_join(self):
        events = [event(25, "lift"), event(50), event(100), event(125, "floor", ""),
                  event(150), event(200, player="2"), event(225, "hand", "2")]
        def result(ends, total=None):
            return labels.window(0, 250, "random", reversed(events), ends, total=total,
                                 clock="laptop-preview")
        window = result([125, 225])
        self.assertEqual(window["touchesMs"], [50, 150, 200])
        self.assertEqual([e["kind"] for e in window["events"]],
                         ["lift", "legal", "repeat", "floor", "legal", "legal", "hand"])
        self.assertEqual(result([225])["touchesMs"], [50, 200])
        self.assertIsNone(result([], 8)["touchesMs"])
        self.assertEqual(result([], 8)["score"], 8)
        events.append(event(240, "unsure"))
        self.assertFalse(result([])["scored"])
        self.assertFalse(result([], 4)["timed"])
        with self.assertRaises(ValueError):
            result([250])

    def test_immutable_revisions_and_reveal(self):
        with self.assertRaises(ValueError):
            labels.reveal("take")
        initial = labels.seal(self.record())
        second = labels.seal(self.record())
        self.assertEqual(second["previous"], initial["seal"])
        self.assertEqual(labels.latest(), [second])
        self.assertEqual(labels.reveal("take")["target"], second["seal"])
        with self.assertRaisesRegex(ValueError, "guided"):
            labels.seal(self.record())
        labels.seal(self.record(passId="guided", windows=[labels.window(0, 50, "guided", [], [])]))
        self.assertEqual(len(labels.latest()), 2)
        path = Path(initial["ledger"])
        data = json.loads(path.read_text())
        data["split"] = "test"
        path.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "Broken"):
            labels.latest()

    def test_leakage_and_frozen_holdout(self):
        labels.seal(self.record(split="validation", sessionStartAt=1234))
        for update in (dict(session="alias"), dict(sourceId="another"),
                       dict(sourceId="b", session="alias", sessionStartAt=1234),
                       dict(split="validation"), dict(split="test", passId="2")):
            with self.assertRaises(ValueError):
                labels.seal(self.record(**update))
        with self.assertRaises(ValueError):
            labels.reveal("take")

    def timing(self, delta, **kw):
        events = [event(100 + i * 300 + delta, player=str(i % 2 + 1)) for i in range(20)]
        w = labels.window(0, 7000, "random", events, [], clock="laptop-synced")
        return self.record(windows=[w], team=True, **kw)

    def test_repeatability_gates_timed_holdout(self):
        test = self.timing(0, session="day-two", split="test", sourceId="other")
        with self.assertRaisesRegex(ValueError, "pilot"):
            labels.seal(test)
        labels.seal(self.timing(0))
        self.assertFalse(labels.timing_passed())
        labels.seal(self.timing(50, passId="2"))
        self.assertTrue(labels.timing_passed())
        self.assertEqual(labels.pilot()["matched"], 20)
        self.assertEqual(labels.pilot()["p95Ms"], 50)
        labels.seal(test)
        self.assertEqual(labels._pair([10, 100], [100]), (0,))
        self.assertEqual(labels._pair([100], [226]), ())

    def test_pilot_rejects_high_disagreement_and_cherry_picked_revisions(self):
        labels.seal(self.timing(0))
        labels.seal(self.timing(100, passId="2"))
        labels.seal(self.timing(0, passId="2"))
        self.assertFalse(labels.timing_passed())
        self.assertEqual(labels.pilot()["p95Ms"], 100)

    def test_pilot_counts_unmatched_contacts_and_ignores_bursts(self):
        for pass_id in ("1", "2"):
            labels.seal(self.timing(0, passId=pass_id, sourceId="short", path=str(self.root / "burst.json")))
        self.assertEqual(labels.pilot()["matched"], 0)
        labels.seal(self.timing(0))
        repeat = self.timing(0, passId="2")
        # Add three unpaired contacts to isolate the agreement threshold.
        original = repeat["windows"][0]["events"]
        repeat["windows"] = [labels.window(0, 7000, "random",
                             original + [event(6100, player="1"), event(6400, player="2"),
                                         event(6700, player="1")], [], clock="laptop-synced")]
        labels.seal(repeat)
        report = labels.pilot()
        self.assertEqual(report["matched"], 20)
        self.assertAlmostEqual(report["agreement"], 20 / 23)
        self.assertFalse(report["passed"])

    def mosaic(self, laptop, clock=None):
        movie = self.root / "source.mp4"
        out = cv.VideoWriter(str(movie), cv.VideoWriter_fourcc(*"mp4v"), 20, (1280, 720))
        self.assertTrue(out.isOpened())
        try:
            for i in range(6):
                frame = np.full((720, 1280, 3), 25 * (i + 1), np.uint8)
                frame[:64] = 255
                out.write(frame)
        finally:
            out.release()
        path = self.root / "take.zip"
        rows = [dict(type="start", at=1000, version=1, score=987, team=True, source="Jonglage desktop"),
                dict(type="camera", camera=0, width=480, height=270, sourceOrder=0 if laptop else 5),
                dict(type="decision", time=1100, kind="ignored", evidence="never display")]
        with ZipFile(path, "w") as archive:
            archive.write(movie, "source.mp4")
            archive.writestr("source.tracking.jsonl", "\n".join(map(json.dumps, rows)))
            if clock is not None:
                archive.writestr("laptop-frames.json", json.dumps(clock))
        return path

    def test_picker_distinguishes_timed_sources_from_totals_and_ball_labels(self):
        self.assertIn("no video", review.review_type(self.root / "example.tracking.jsonl"))
        self.assertIn("total only", review.review_type(self.root / "old.webm"))
        self.assertIn("Vision", review.review_type(self.root / "burst.json"))
        self.assertIn("total only", review.review_type(self.mosaic(True)))
        self.assertIn("total only", review.review_type(self.mosaic(False, [None] * 6)))
        self.assertIn("scoring", review.review_type(self.mosaic(True, [1000 + t*50 for t in range(6)])))

    def test_mosaic_blind_seeking_and_seal(self):
        path = self.mosaic(True, [1000, 1030, 1080, 1120, 1180, 1220])
        with review.open_media(path) as media:
            self.assertEqual(media.duration, 300)
            late = media.frame(5)
            self.assertFalse(late[:64].any())
            self.assertGreater(late[200, 200, 0], media.frame(1)[200, 200, 0])
            record = self.record(sourceId=media.source, videoSha256=media.video_hash)
            ui = review.Review(media, record, [(0, 300, "random")])
            self.assertIsNone(ui.calls)
            self.assertEqual(ui.draw().shape, (736, 1280, 3))
            for key in "ldkdkdf":
                ui.handle(key)
            with self.assertRaises(ValueError):
                ui.commit()
            ui.handle("v")
            ui.handle("\r")
            saved = ui.commit()
            self.assertEqual(saved["windows"][0]["touchesMs"], [30])
            self.assertEqual(saved["windows"][0]["endsMs"], [120])
            self.assertTrue(saved["clockSha256"])
            ui.mouse(cv.EVENT_LBUTTONDOWN, 575, 610, 0, None)
            self.assertEqual(ui.ms, 150)
            revision = review.Review(media, record, [(0, 300, "random")], saved)
            self.assertIn(50, revision.draft["events"])
            self.assertEqual(revision.draft["ends"], {150})
            self.assertEqual(review.reveal(media), [(100, "ignored")])
        self.assertFalse(media.video.isOpened())
        self.assertFalse(media.movie.exists())

    def test_exact_capture_clock_rejections(self):
        with review.open_media(self.mosaic(True)) as media:
            w = labels.window(0, 300, "random", [event(50)], [], clock="laptop-preview")
            self.assertEqual(media.align(w)["timeRejection"], "No laptop clock")
            media.clock = [1000, 990, 1090, 1140, 1190, 1240]
            self.assertEqual(media.align(w)["timeRejection"], "Outside interval")
            media.clock[1] = 1000
            duplicate = labels.window(0, 300, "random", [event(0), event(50)], [], clock="laptop-preview")
            self.assertEqual(media.align(duplicate)["timeRejection"], "Repeated frame")
            media.clock[3] = None
            self.assertEqual(media.align(w)["timeRejection"], "Low freshness")
            empty = labels.window(0, 300, "random", [], [], clock="laptop-preview")
            self.assertEqual(media.align(empty)["timeRejection"], "Stale negative")
            media.clock = [1000 + ms for ms in range(0, 500, 50)]
            media.times = range(0, 500, 50)
            media.clock[-1] = None
            self.assertTrue(media.align(dict(w, toMs=500))["timed"])  # 90% exactly
            media.clock[1], media.clock[-1] = None, 1450
            self.assertEqual(media.align(dict(w, toMs=500))["timeRejection"], "Stale frame")

    def test_movie_and_clock_cannot_change_across_sources(self):
        labels.seal(self.record(videoSha256="video", clockSha256="clock"))
        with self.assertRaisesRegex(ValueError, "different tracking"):
            labels.seal(self.record(sourceId="other", videoSha256="video"))
        with self.assertRaisesRegex(ValueError, "clock changed"):
            labels.seal(self.record(videoSha256="video", clockSha256="another"))
        with self.assertRaisesRegex(ValueError, "clock"):
            with review.open_media(self.mosaic(True, [1, 2])):
                self.fail("Incomplete frame clocks must not be used")

    def test_phone_tiles_are_totals_only(self):
        with review.open_media(self.mosaic(False)) as media:
            ui = review.Review(media, self.record(), [(0, 300, "random")])
            for key in "kv\r":
                ui.handle(key)
            self.assertIsNone(ui.result(0)["touchesMs"])
            self.assertEqual(ui.result(0)["score"], 1)

    def test_manual_log_total_stays_guided_without_contact_times(self):
        path = self.root / "synthetic.tracking.jsonl"
        rows = [dict(type="start", at=1000, version=1, score=4),
                dict(type="decision", at=1250, kind="count"), dict(type="stop", at=1500)]
        path.write_text("\n".join(map(json.dumps, rows)), encoding="utf-8")
        with patch("builtins.print"):
            review.main([str(path), "--session", "a", "--guided", "0.1:0.4", "--total", "5"])
        row, = labels.latest()
        self.assertEqual((row["passId"], row["split"]), ("guided", "train"))
        w, = row["windows"]
        self.assertEqual((w["fromMs"], w["toMs"], w["score"]), (100, 400, 5))
        self.assertIsNone(w["touchesMs"])
        self.assertFalse(w["events"])
        with patch("builtins.print"):
            review.main([str(path), "--session", "a", "--guided", "0.4:0.5", "--total", "0"])
        self.assertEqual([w["score"] for w in labels.latest()[0]["windows"]], [5, 0])

    def webm(self):
        if not (shutil.which("ffmpeg") and shutil.which("ffprobe")):
            self.skipTest("FFmpeg and FFprobe required for WebM")
        folder = self.root / "browser"
        folder.mkdir()
        movie = folder / "test.webm"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "testsrc2=size=1280x720:rate=20:duration=1", "-vf",
                        r"select=eq(n\,0)+eq(n\,2)+eq(n\,8)+eq(n\,19),setpts=PTS+5",
                        "-fps_mode:v", "vfr", "-c:v", "libvpx", "-deadline", "realtime",
                        "-cpu-used", "8", str(movie)], check=True,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        return movie

    def test_webm_variable_rate_seeking_and_manual_total(self):
        movie = self.webm()
        with patch.dict(os.environ, JONGLAGE_FOOTAGE=str(movie.parent)), patch.object(review, "choose", return_value=0):
            self.assertEqual(review.select_path(), movie)
        with review.open_media(movie) as media:
            self.assertEqual(media.times, [0, 100, 400, 950])
            first = media.frame(0)
            self.assertFalse(first[:64].any())
            late = media.frame(3)
            self.assertFalse(np.array_equal(first, late))
            frame = media.frame(1)
            self.assertEqual(round(media.video.get(cv.CAP_PROP_POS_MSEC)), 100)
            self.assertFalse(np.array_equal(first, frame))
            ui = review.Review(media, self.record(path=str(movie), sourceId=media.source,
                               videoSha256=media.video_hash, passId="guided"), [(0, media.duration, "guided")])
            ui.draw()
            ui.handle("m")
            self.assertEqual(ui.ms, 950)
            ui.handle("j")
            self.assertEqual(ui.ms, 0)
            for key in "kkdlvhfkdex\r":
                ui.handle(key)
            self.assertFalse(ui.draft["events"])
            saved = ui.commit()
            self.assertEqual(saved["path"], saved["moviePath"])
            self.assertEqual(saved["sourceId"], saved["videoSha256"])
            self.assertEqual(saved["windows"][0]["score"], 2)
            with self.assertRaises(ValueError):
                review.reveal(media)
        self.assertFalse(media.video.isOpened())
        self.assertFalse((self.root / "work").exists())

    def test_webm_sibling_legacy_contract_and_training_only(self):
        movie = self.webm()
        log = movie.with_suffix(".tracking.jsonl")
        log.write_text('{"type":"start","at":1200,"version":1,"team":true}\n'
                       '{"type":"decision","kind":"count","score":43}\n', encoding="utf-8")
        args = SimpleNamespace(session="anon", split="test", pass_id=None, reveal=False, guided=None, seed=0)
        with review.open_media(movie) as media:
            with self.assertRaisesRegex(ValueError, "training"):
                review.run(args, media)
            args.split = None
            def finish(ui):
                with patch.object(review, "prompt", return_value="7"):
                    ui.handle("t")
                ui.handle("\r")
                return ui.commit()
            with patch.object(review.Review, "run", finish), patch.object(review, "choose", return_value=0), patch("builtins.print"):
                review.run(args, media)
        saved, = labels.latest()
        self.assertTrue(saved["legacy"])
        self.assertEqual((saved["split"], saved["passId"]), ("train", "guided"))
        self.assertEqual((saved["path"], saved["moviePath"], saved["startAt"]), (str(log), str(movie), 1200))
        self.assertEqual(saved["sourceId"], storage.source_id(log))
        self.assertEqual(saved["videoSha256"], storage.source_id(movie))
        w, = saved["windows"]
        self.assertEqual((w["timed"], w["touchesMs"], w["events"], w["endsMs"]), (False, None, [], []))
        self.assertEqual((w["totalOnly"], w["score"]), (7, 7))

    def test_burst_clock_ball_and_empty_frame(self):
        path = self.root / "bursts" / "sample" / "burst.json"
        path.parent.mkdir(parents=True)
        frames = []
        for i in range(15):
            name = f"{i:03}.png"
            cv.imwrite(str(path.parent / name), np.zeros((270, 480, 4), np.uint8))
            frames.append(dict(file=name, at=1000 + i * 37.25, result=None))
        storage.save(path, dict(version=1, consent=True, source="laptop", width=480, height=270,
                                frames=frames, stratum="hard", sessionStartAt=700, startAt=1000))
        with review.open_media(path) as media:
            record = self.record(path=str(path), sourceId=media.source, sessionStartAt=700)
            ui = review.Review(media, record, [(0, media.duration, media.stratum)])
            ui.mouse(cv.EVENT_LBUTTONDOWN, 200, review.TOP + 120, 0, None)
            ui.mouse(cv.EVENT_LBUTTONUP, 216, review.TOP + 120, 0, None)
            ui.handle("d")
            self.assertEqual(ui.ms, 37)
            ui.handle("n")
            ui.handle("b")
            ui.handle("u")
            ui.draw()
            saved = ui.commit()
        self.assertEqual(saved["balls"], [dict(file="000.png", x=100, y=60, radius=8),
                                          dict(file="001.png", negative=True)])
        self.assertEqual(saved["windows"][0]["stratum"], "hard")
        self.assertFalse(labels.latest()[0]["windows"])  # No fabricated zero-contact window.


if __name__ == "__main__":
    unittest.main()
