"""Synthetic training recordings only. No camera, microphone or playback."""
from io import BytesIO
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import numpy as np

import annotations
import review
import storage
import timing


class Timing(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.enterContext(patch.object(storage, "ROOT", self.root))

    def test_tile_freeze_threshold_gaps_and_dark_frames(self):
        frame = np.full((720, 1280, 3), [22, 17, 12], np.uint8)
        layout = timing.layout([dict(camera=i, aspect=16/9, order=i) for i in range(2)])
        self.assertEqual(set(layout), {0, 1})
        tile = timing.Tile()
        x, y, w, h = layout[0]
        tile.add(0, frame, layout[0])
        frame[y:y+h, x:x+w] = 100
        tile.add(50, frame, layout[0])
        tile.add(100, frame, layout[0])
        self.assertEqual(tile.report()["longRepeats"], 0)
        tile.add(150, frame, layout[0])
        tile.add(300, frame, layout[0])
        frame[y:y+h, x:x+w] = 120
        tile.add(350, frame, layout[0])
        report = tile.report()
        self.assertEqual(report["unmapped"], 1)
        self.assertEqual(report["longestRepeatMs"], 100)
        self.assertEqual(report["longRepeats"], 1)
        self.assertEqual(report["rejectionRate"], .5)

    def test_no_access_to_unreviewed_or_holdout_zip(self):
        path = self.root / "test.zip"
        holdout = dict(split="test", passId="1", path=str(path))
        with patch.object(annotations, "latest", return_value=[holdout]), patch.object(review, "open_media") as opened:
            with self.assertRaises(ValueError):
                timing.report(path, True)
            opened.assert_not_called()

    def test_audio_energy_and_ambiguous_peak_rejection(self):
        pcm = np.zeros(16000, dtype="<i2")
        pcm[1600:1610] = 16000
        self.assertEqual(timing.peaks(BytesIO(pcm.tobytes())), [102.5])
        w = dict(fromMs=0, toMs=1000, timed=True, touchesMs=[100, 410, 500, 900])
        summary = timing.offsets([102.5, 460], [w, dict(w, timed=False)])
        self.assertEqual(summary["medianPeakMinusLabelMs"], 2.5)
        self.assertEqual((summary["matched"], summary["ambiguous"], summary["missing"]), (1, 2, 1))

    @unittest.skipUnless(shutil.which("ffmpeg"), "Optional FFmpeg integration")
    def test_muxed_single_laptop_clock_and_audio_opt_in(self):
        movie = self.root / "take.mp4"
        path = self.root / "take.zip"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=0x0c1116:size=1280x720:rate=20:duration=1,"
                        "drawbox=x=86:y=93:w=1107:h=623:c=white:t=fill",
                        "-f", "lavfi", "-i", "aevalsrc=if(eq(n\\,8000)\\,1\\,0):s=16000:d=1",
                        "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", str(movie)],
                       check=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        rows = [dict(type="start", at=500, source="Jonglage desktop", version=1, team=True),
                dict(type="camera", at=500, camera=0, sourceOrder=0, width=480, height=270),
                dict(type="stop", at=1470)]
        with ZipFile(path, "w") as archive:
            archive.write(movie, "take.mp4")
            archive.writestr("take.tracking.jsonl", "\n".join(map(json.dumps, rows)))
            archive.writestr("laptop-frames.json", json.dumps([None] + [500 + 50 * i for i in range(1, 20)]))
        with review.open_media(path) as media:
            self.assertEqual(media.duration, 970)
            window = annotations.window(0, media.duration, "random",
                                        [dict(ms=500, player="1", kind="legal")], [], clock="laptop-preview")
            annotations.seal(dict(sourceId=media.source, videoSha256=media.video_hash, path=str(path),
                                  clockSha256=media.clock_hash, startAt=media.start, split="train",
                                  passId="1", session="one", team=True, windows=[media.align(window)], balls=[]))
        with patch.object(timing, "audio_peaks") as read_audio:
            report = timing.report(path)
            read_audio.assert_not_called()
        self.assertTrue(report["singleLaptop"])
        self.assertEqual(report["laptopClock"]["rejectionRate"], .05)
        self.assertGreater(report["tiles"][0]["longestRepeatMs"], 100)
        audio = timing.report(path, True)["audio"]
        self.assertEqual(audio["matched"], 1)
        self.assertLess(abs(audio["medianPeakMinusLabelMs"]), 15)
        self.assertEqual(len(annotations.history()), 1)


if __name__ == "__main__":
    unittest.main()
