"""Temporary synthetic films for the recording picker. No images from play."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile, ZIP_DEFLATED, ZIP_STORED

import cv2 as cv
import numpy as np

import annotations
import review
import storage
import video_library as library


class Library(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = Path(cls.enterClassContext(tempfile.TemporaryDirectory()))
        cls.movies = []
        for move in (False, True):
            movie = root / "game.mp4"
            out = cv.VideoWriter(str(movie), cv.VideoWriter_fourcc(*"mp4v"), 20, (1280, 720))
            if not out.isOpened():
                raise RuntimeError("Cannot create synthetic movie")
            try:
                for i in range(72):
                    image = np.zeros((720, 1280, 3), np.uint8)
                    image[:64, :10 * i] = 255  # A changing header alone cannot establish motion.
                    cv.circle(image, (250 + 7 * i * move, 300), 45, (160, 255, 0), -1)
                    out.write(image)
            finally:
                out.release()
            cls.movies.append(movie.read_bytes())

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.root))
        self.enterContext(patch.object(storage, "RECORDINGS", self.root))
        self.enterContext(patch.dict(os.environ, JONGLAGE_FOOTAGE=""))

    def game(self, start, *, capture=None, timed=False, moving=True, team=True, switched=False,
             duration=3600, compress=False, same_movie=None):
        path = self.root / f"{start}.zip"
        rows = [dict(type="start", at=start, sessionStartAt=capture or start, team=team,
                     version=1, source="Jonglage desktop"),
                dict(type="camera", sourceOrder=0), dict(type="ball", time=start + 100)]
        if switched:
            rows.append(dict(type="mode", at=start + 500, team=False))
        rows.append(dict(type="stop", at=start + duration))
        with ZipFile(path, "w", ZIP_DEFLATED if compress else ZIP_STORED) as archive:
            # Give each otherwise identical synthetic film its own valid MP4 free box.
            tag = (same_movie or start).to_bytes(8, "big")
            archive.writestr("game.mp4", self.movies[moving] + b"\0\0\0\x10free" + tag)
            archive.writestr("game.tracking.jsonl", "\n".join(map(json.dumps, rows)))
            if timed:
                archive.writestr("laptop-frames.json", json.dumps([start + i * 50 for i in range(72)]))
        return path

    def seal(self, **kw):
        data = dict(path=str(self.root / "other.zip"), startAt=1000, session="original",
                    sourceId="another", passId="1", split="train", balls=[],
                    windows=[annotations.window(0, 3600, "random", [], [])])
        return annotations.seal({**data, **kw})

    def test_only_useful_team_videos_are_proposed(self):
        (self.root / "only.tracking.jsonl").write_text('{"type":"start","version":1}')
        (self.root / "incomplete.zip").write_bytes(b"invalid")
        with ZipFile(self.root / "no-movie.zip", "w") as archive:
            archive.writestr("game.tracking.jsonl", '{"type":"start","version":1}')
        self.game(1000, team=False)
        self.game(2000, switched=True)
        self.game(3000, moving=False)
        self.game(4000, duration=2950)
        old = self.game(5000, compress=True)
        best = self.game(6000, timed=True)
        self.game(7000, same_movie=5000)
        videos = library.discover()
        self.assertEqual(len(videos), 2)
        self.assertEqual(videos[0].path, best)
        self.assertTrue(videos[0].timed)
        self.assertFalse(videos[1].timed)
        self.assertTrue(all(v.paired and v.duration == 3600 for v in videos))
        self.assertFalse(list((self.root / "work").iterdir()))
        other = videos[1]
        self.assertEqual(library.discover(other.path)[0], other)
        with review.open_media(best) as media:
            self.assertTrue(library.eligible(videos[0], media))
            self.assertFalse(library.eligible(other, media))
        storage.save(self.root / "dismissed" / (other.video_hash + ".json"), {})
        self.assertEqual(library.discover(old), videos[:1])

    def test_never_offer_previously_reviewed_video_even_after_rename_or_repack(self):
        path = self.game(1000, timed=True)
        video, = library.discover()
        self.seal(path=str(path), sourceId=video.source, session=video.session,
                  videoSha256=video.video_hash, sessionStartAt=1000, quick=True, savedAt=0)
        self.assertFalse(library.eligible(video))
        path.rename(self.root / "new-name.zip")
        self.game(2000, same_movie=1000, compress=True)
        self.assertFalse(library.discover())

    def test_session_guards_refresh_even_with_cached_video(self):
        self.game(1100, capture=900)
        self.game(2100, capture=1900)
        self.game(3100, capture=2900)
        videos = library.discover()
        self.assertEqual(len(videos), 3)
        self.seal(sessionStartAt=900, split="test")
        self.seal(sessionStartAt=1900, session="practice", sourceId="practice")
        annotations.reveal("practice")
        self.seal(sessionStartAt=2900, session="custom-name", sourceId="custom")
        self.assertFalse(any(library.eligible(v) for v in videos))
        remaining, = library.discover()
        self.assertEqual(remaining.session, "custom-name")
        self.assertTrue(library.eligible(remaining))
        remaining.path.write_bytes(b"changed")
        self.assertFalse(library.eligible(remaining))

    def test_browser_times_grouping_and_duplicate_with_and_without_log(self):
        if not (shutil.which("ffmpeg") and shutil.which("ffprobe")):
            self.skipTest("FFmpeg tools are required for browser videos")
        folder = self.root / "browser"
        folder.mkdir()
        del os.environ["JONGLAGE_FOOTAGE"]
        storage.save(self.root / "footage.json", {"folder": str(folder)})
        movie = folder / ("long name " * 11 + "2023-02-13T10-30-10.webm")
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "testsrc2=size=1280x720:rate=8:duration=4", "-c:v", "libvpx",
                        "-deadline", "realtime", "-cpu-used", "8", str(movie)], check=True,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        decoded = review.LegacyWebM.decoded_clock(movie)
        self.assertEqual(library._vp8_clock(movie), decoded)
        with patch.object(review.LegacyWebM, "decoded_clock", side_effect=AssertionError("unexpected full decode")):
            video, = library.discover()
            self.assertEqual(library.webm_clock(movie), decoded)
        self.assertFalse(video.paired)
        self.assertEqual(video.start, datetime(2023, 2, 13, 10, 30, 10, tzinfo=timezone.utc).timestamp() * 1000)
        with review.open_media(movie) as media:
            self.assertTrue(library.eligible(video, media))
            self.assertEqual(video.duration, media.duration)
        copy = folder / "copy.webm"
        shutil.copyfile(movie, copy)
        with patch.object(library, "_vp8_clock", return_value=None), patch.object(
                review.LegacyWebM, "decoded_clock", return_value=decoded) as full:
            self.assertEqual(library.webm_clock(copy), decoded)
            full.assert_called_once_with(copy)
        log = movie.with_suffix(".tracking.jsonl")
        log.write_text('{"type":"start","version":1,"team":true,"at":901}\n{"type":"ball"}')
        self.assertFalse(library.eligible(video))
        paired, = library.discover()
        self.assertTrue(paired.paired)
        self.assertEqual(paired.path, movie)
        self.assertEqual(paired.session, video.session)
        self.assertNotEqual(paired.source, video.source)
        self.seal(sourceId=paired.source, session=paired.session, videoSha256=paired.video_hash,
                  moviePath=str(movie), path=str(log), startAt=901, recordedAt=paired.start)
        log.unlink()
        self.assertFalse(library.discover())
