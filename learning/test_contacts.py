"""Causality, association and replay parity on generated observations."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import contacts
import storage


def person(x, color):
    landmarks = [dict(x=x / 480, y=.5, visibility=0.) for _ in range(33)]
    for i, y in ((11, 110), (12, 110), (15, 70), (23, 160), (24, 160),
                 (25, 200), (27, 240)):
        landmarks[i].update(y=y / 270, visibility=.9)
    return dict(id=0, landmarks=landmarks, shirt=color)


def recording(folder, split):
    path = folder / f"{split}.tracking.jsonl"
    rows = [dict(type="start", at=0, version=1, split=split),
            dict(type="camera", at=0, camera=0, width=480, height=270)]
    events = []
    for ms, x, y, kind, player in [(100, 200, 200, "legal", "A"),
                                   (500, 260, 200, "repeat", "A"),
                                   (900, 200, 200, "legal", "B"),
                                   (1300, 200, 70, "hand", ""),
                                   (1700, 218, 232, "floor", "")]:
        # Two players cross while hidden. Tracker IDs have no information.
        left, right = [255, 0, 0], [0, 0, 255]
        if ms >= 500:
            left, right = right, left
        stamp = dict(at=ms - 5, time=ms - 20, receivedAt=ms - 9, camera=0)
        rows.append(dict(stamp, type="pose", value=[person(200, left), person(260, right)]))
        ball = dict(x=x / 480, y=y / 270, r=8 / 480, confidence=.95)
        rows.append(dict(stamp, type="ball", value=ball))
        events.append(dict(ms=ms, kind=kind, player=player))
    path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
    window = dict(events=events, fromMs=0, toMs=1800, timed=True, stratum="random", endsMs=[])
    return dict(path=str(path), session=split + "-session", split=split, passId="1",
                sourceId=storage.source_id(path), windows=[window], startAt=0)


class ContactStudy(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        folder = Path(tmp.name)
        root = patch.object(storage, "ROOT", folder)
        root.start()
        self.addCleanup(root.stop)
        self.train, self.validation = [recording(folder, s) for s in ("train", "validation")]
        self.trace = dict(parity=True, cleanTeam=True, start=0, duration=1800)

    def test_association_uses_training_shirts_and_groups_sessions(self):
        with patch.object(contacts.train, "export", return_value=self.trace):
            result = contacts.experiment([self.train, self.validation])
        self.assertEqual(result["position"]["meanSessionAccuracy"], .5)
        self.assertEqual(result["positionAndShirt"]["meanSessionAccuracy"], 1.)
        self.assertEqual(result["distanceLogistic"]["sessions"], 1)
        self.assertEqual(result["distanceRule"]["meanSessionAccuracy"], 1.)
        self.assertEqual(result["distanceLogistic"]["classes"]["hand"]["count"], 1)
        json.dumps(result, allow_nan=False)

    def test_timing_and_epoch_boundary(self):
        path = self.train["path"]
        rows = list(storage.rows(path))
        rows.insert(4, dict(type="camera", camera=0, width=480, height=270, at=300))
        with patch.object(storage, "rows", return_value=rows):
            snapshots = dict(contacts.measurements(path, [90, 100, 500]))
        self.assertEqual(snapshots[90], {})  # Captured at 80 but processed at 95.
        self.assertTrue(snapshots[100])
        self.assertFalse(snapshots[100].keys() & snapshots[500].keys())

    def test_failed_parity_and_unidentified_players(self):
        with patch.object(contacts.train, "export", return_value=dict(self.trace, parity=False)):
            with self.assertRaisesRegex(ValueError, "exact live replay"):
                contacts.experiment([self.train])
        for event in self.train["windows"][0]["events"]:
            event["player"] = ""
        with patch.object(contacts.train, "export", return_value=self.trace):
            result = contacts.experiment([self.train, self.validation])
        self.assertIn("Skipped", result["association"])
        self.assertNotIn("positionAndShirt", result)


if __name__ == "__main__":
    unittest.main()
