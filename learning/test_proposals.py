"""Synthetic, independently labelled proposal streams. Requires the native release."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import annotations
import proposals
import storage


def take(folder, split, start):
    path = folder / f"{split}.tracking.jsonl"
    rows = [dict(type="start", at=start, team=True, score=0, version=1, tickVersion=1),
            dict(type="camera", at=start, camera=0, sourceOrder=0, width=480, height=270)]
    touches = [500 + i * 1000 for i in range(6)]
    for offset in range(0, 6000, 40):
        y = .68 - .0006 * abs(offset % 1000 - 500)
        t = start + offset
        ball = dict(x=.45, y=y, r=.014, confidence=.9, hit=False, hitTime=None)
        rows.append(dict(type="ball", time=t, at=t + 15, receivedAt=t + 8, camera=0, value=ball))
    rows.append(dict(type="tick", at=start + 6050))
    # Native replay sees six unconfirmed single-view turns. Preserve the logger
    # decisions for the parity gate independently of the manual targets.
    for offset in range(520, 6000, 1000):
        rows.append(dict(type="decision", at=start + 6050, time=start + offset,
                         kind="ignored", views=1, score=0))
    rows.append(dict(type="stop", at=start + 6100))
    path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
    window = dict(timed=True, stratum="random", fromMs=0, toMs=6000, touchesMs=touches)
    return dict(session=split + "-play", passId="1", path=str(path), sourceId=storage.source_id(path),
                split=split, startAt=start, windows=[window])


class Proposals(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        root = patch.object(storage, "ROOT", self.folder)
        root.start()
        self.addCleanup(root.stop)

    def test_no_late_measurements(self):
        track = np.array([[t, 25, 30, 5, .9, t + 5] for t in (50, 135, 200, 265, 350)], float)
        window = dict(fromMs=180, toMs=220)
        self.assertEqual(len(list(proposals.sequences(track, window))), 1)
        track[-1, -1] = 401
        self.assertEqual(list(proposals.sequences(track, window)), [])

    def test_one_to_one_and_negative_minutes(self):
        windows = [("a", dict(touchesMs=[500], fromMs=0, toMs=30000), [375, 625]),
                   ("b", dict(touchesMs=[], fromMs=0, toMs=30000), [6000])]
        report = proposals.metrics(windows)
        self.assertEqual(report["matched"], 1)
        self.assertEqual(report["falseProposalsPerMinute"], 2.)
        self.assertEqual(proposals.emit([1000, 1010, 1280, 1020]), [1000, 1280])

    def test_native_baseline_and_blind_alternatives(self):
        training = take(self.folder, "train", 1e6)
        validation = take(self.folder, "validation", 2e6)
        ignored = dict(validation, sourceId="unused", split="test", session="sealed", path="absent")
        guided = dict(training, passId="guided", path="absent")
        with patch.object(annotations, "latest", return_value=[training, validation, ignored, guided]):
            report = proposals.experiment()
            self.assertNotIn("reversal", proposals.experiment(trigger=0.)["validation"])
        self.assertEqual(report["trainRules"]["matched"], 0)
        self.assertEqual(report["validation"]["reversal"]["matched"], 6)
        self.assertEqual(report["validation"]["temporalMLP"]["sessions"], 1)
        self.assertGreater(report["validation"]["temporalMLP"]["candidateRecall"], .5)
        json.dumps(report, allow_nan=False)


if __name__ == "__main__":
    unittest.main()
