"""Synthetic-only tests. No cameras, local recordings or live game required."""
import json
from pathlib import Path
import shutil
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import MagicMock, patch

import cv2
import numpy as np

import replay
from replay_geometry import Lens, reproject
from replay_support import sources
import storage
import vision
from vision_models import temporal_map


def camera(key):
    lens = dict(width=960, height=540, fx=640., fy=640., cx=480., cy=270.,
                distortion=[.01, -.02, .0001, .001, 0],
                rotation=[[1., 0, 0], [0, -1., 0], [0, 0, -1.]],
                translation=[1.25 * (1 - key), 1.3, 4.])
    return dict(type="camera", camera=key, width=480, height=270, calibrationV1=lens)


def record(path, split):
    return dict(path=str(path), session=split + "-session", split=split, passId="1",
                sourceId=storage.source_id(path), windows=[], balls=[])


def log(folder, split, origin=1e6):
    path = folder / f"{split}.tracking.jsonl"
    cameras = [camera(i) for i in range(3)]
    rows = [dict(type="start", at=origin, version=1), *cameras]
    lenses = [Lens.from_camera(c) for c in cameras]
    for i in range(135):
        t = i * 33.
        point = [.5 * np.sin(.003 * t), 1.2 + .3 * np.cos(.005 * t), 0.]
        for key, lens in enumerate(lenses):
            x, y = lens.project(point)
            value = dict(x=x / 480, y=y / 270, r=.014, confidence=.95, hit=False)
            rows.append(dict(type="ball", camera=key, time=t + origin,
                             value=None if 20 <= i < 24 else value))
    path.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    result = record(path, split)
    result["windows"] = [dict(timed=True, fromMs=0, toMs=4300,
                              events=[dict(ms=200, kind="legal")])]
    return result


def burst(folder, split, hue=100, origin=1000, stratum="random"):
    path = folder / "bursts" / split / "burst.json"
    path.parent.mkdir(parents=True)
    color = cv2.cvtColor(np.uint8([[[hue, 250, 220]]]), cv2.COLOR_HSV2BGR)[0, 0].tolist()
    frames, labels = [], []
    for i in range(15):
        frame = np.full((270, 480, 3), 75, np.uint8)
        name = f"{i:03}.png"
        if i < 10:
            x, y = 55 + i * 8, 120 + i
            cv2.circle(frame, (x, y), 8, color, -1)
            labels.append(dict(file=name, x=x + .5, y=y + .5, radius=8))
        elif i < 14:
            labels.append(dict(file=name, negative=True))
        (path.parent / name).write_bytes(cv2.imencode(".png", frame)[1].tobytes())
        frames.append(dict(file=name, at=origin + i * 33., result=None))
    storage.save(path, dict(version=1, source="laptop", consent=True, frames=frames,
                            stratum=stratum, sessionStartAt=origin, startAt=origin,
                            width=480, height=270))
    return dict(record(path, split), balls=labels)


class Experiments(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name).resolve()
        root = patch.object(storage, "ROOT", self.folder)
        root.start()
        self.addCleanup(root.stop)

    def test_splits_guard_source_and_session_skip_repeats_and_test(self):
        train = dict(session="play", sourceId="a", split="train", path="a.tracking.jsonl")
        test = dict(session="other", sourceId="b", split="test", path="missing.tracking.jsonl")
        self.assertEqual(sources([train, dict(train, passId="2"), train, test]), [train])
        with self.assertRaisesRegex(ValueError, "physical session"):
            sources([train, dict(test, session="play")])
        with self.assertRaisesRegex(ValueError, "conflicting"):
            sources([train, dict(test, sourceId="a")])

    def test_raw_mask_cannot_leak_into_context(self):
        track = np.array([[t, t / 4, .0007 * t * t, 10.] for t in range(0, 300, 30)])
        before = replay.features(replay.anchors(track, 90, 210), 150.)
        np.testing.assert_allclose(before[0], track[5, 1:3])
        track[3:7, 1:] = 99999
        after = replay.features(replay.anchors(track, 90, 210), 150.)
        for a, b in zip(before, after):
            np.testing.assert_array_equal(a, b)

    def test_calibrated_reprojection_excludes_held_out_camera(self):
        lenses = {k: Lens.from_camera(camera(k)) for k in range(3)}
        pixels = {k: lens.project([.2, 1.2, -.3]) for k, lens in lenses.items()}
        actual = pixels[0]
        pixels[0] = np.array([100., 1.])
        np.testing.assert_allclose(reproject(lenses, pixels, 0), actual, atol=.001)
        self.assertIsNone(reproject(lenses, {0: actual, 1: pixels[1]}, 0))
        self.assertIsNone(Lens.from_camera(dict(camera(0), width=600)))

    def test_replay_trains_and_reports_held_out_errors(self):
        train = log(self.folder, "train")
        validation = log(self.folder, "validation", 2e6)
        report = replay.experiment([train, validation])
        self.assertGreater(report["trainObservedGaps"], 0)
        for name in ("linear", "physics", "temporalMLP", "linearHeldOut3D", "physicsHeldOut3D", "temporalMLPHeldOut3D"):
            scores = report["validation"][name]
            self.assertIn("contact", scores)
            self.assertIn("flight", scores)
            self.assertIn("observed", scores)
            self.assertGreater(scores["all"]["coverage"], .5)
        json.dumps(report, allow_nan=False)
        Path(train["path"]).write_text("", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "changed"):
            replay.experiment([train])

    def test_vision_refuses_unknown_sources_and_changed_frames(self):
        train = burst(self.folder, "train")
        path = Path(train["path"])
        meta = storage.header(path)
        for invalid in [dict(consent=False), dict(source="phone"), dict(width=1280)]:
            storage.save(path, dict(meta, **invalid))
            with self.assertRaisesRegex(ValueError, "consented"):
                vision.Burst(train)
        storage.save(path, meta)
        (path.parent / "001.png").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "changed"):
            vision.Burst(train)

    def test_temporal_map_has_history_but_no_future(self):
        images = [np.zeros((270, 480, 3), np.uint8) for _ in range(4)]
        before = temporal_map(images, 2)
        images[3][:] = 255
        np.testing.assert_array_equal(before, temporal_map(images, 2))
        images[0][:] = 255
        self.assertFalse(np.array_equal(before, temporal_map(images, 2)))

    def test_deleted_sources_are_reported_and_skipped(self):
        review = burst(self.folder, "train")
        Path(review["path"]).unlink()
        self.assertEqual(vision.experiment([review])["skippedMissingBursts"], 1)
        review = log(self.folder, "validation")
        Path(review["path"]).unlink()
        self.assertEqual(replay.experiment([review])["skippedMissingLogs"], 1)

    def test_optional_pose_diagnostics_use_identical_validation_frames(self):
        # Exercise the optional adapter without fetching a Full model or runtime.
        module = MagicMock()
        detector = module.tasks.vision.PoseLandmarker.create_from_options.return_value.__enter__.return_value
        detector.detect.return_value = SimpleNamespace(
            pose_landmarks=[[SimpleNamespace(visibility=.8)] * 33])
        validation = vision.Burst(burst(self.folder, "validation"))
        full = self.folder / "full.task"
        full.write_bytes(b"synthetic stub")
        with patch.dict("sys.modules", {"mediapipe": module}):
            report = vision.pose_diagnostics([validation], full)
        self.assertEqual(detector.detect.call_count, 30)
        for name in ("lite", "full"):
            self.assertEqual(report[name]["frames"], 15)
            self.assertEqual(report[name]["lowerLegVisibility"], 1.)

    @unittest.skipUnless(shutil.which("rustc"), "Native detector comparison requires rustc")
    def test_train_only_hue_and_detector_comparison(self):
        train = burst(self.folder, "train")
        validation = burst(self.folder, "validation", 98, 5000, "hard")
        report = vision.experiment([train, validation, dict(train, passId="2")])
        self.assertAlmostEqual(report["hueDegrees"], 200., delta=1.)
        self.assertEqual(report["trainLabels"], dict(positives=10, negatives=4))
        self.assertNotIn("random", report["validation"])
        scores = report["validation"]["hard"]
        self.assertEqual(scores["native191"]["matches"], 10)
        for name in ("native191", "nativePersonalHue", "hueAndPatch", "threeFrameMLP"):
            self.assertEqual(scores[name]["negatives"], 4)  # Frame 15 was never labelled.
            self.assertIsNotNone(scores[name]["p95CpuMs"])
        json.dumps(report, allow_nan=False)


if __name__ == "__main__":
    unittest.main()
