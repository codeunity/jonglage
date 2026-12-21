"""Compare detectors offline on manually labelled, consented laptop bursts."""
import argparse
from collections import defaultdict
import json
import os
from pathlib import Path
import tempfile
from time import perf_counter

import cv2
import numpy as np
from threadpoolctl import threadpool_limits

from replay_support import quantile, ratio, sources
import storage
from vision_models import (HEIGHT, WIDTH, build_detector, center_hue, detect, fit_models,
                           heat_detection, match, patch, temporal_map)


class Burst:
    def __init__(self, review):
        path = Path(review["path"]).resolve()
        if path.name != "burst.json" or path.parent.parent != (storage.ROOT / "bursts").resolve():
            raise ValueError("Expected a local laptop detector burst")
        meta = storage.header(path)
        if (meta.get("consent") is not True or meta.get("source") != "laptop"
                or meta["version"] != 1 or meta["stratum"] not in ("random", "hard")
                or (meta["width"], meta["height"]) != (WIDTH, HEIGHT)):
            raise ValueError("Expected consented 480 x 270 laptop frames")
        self.stratum, self.session = meta["stratum"], review["session"]
        self.start, self.frames = meta["sessionStartAt"], meta["frames"]
        self.folder = path.parent
        names = [f["file"] for f in self.frames]
        times = [f["at"] for f in self.frames]
        if (len(names) != 15 or len(set(names)) != 15
                or not np.isfinite(times).all()
                or any(not 0 < b - a <= 200 for a, b in zip(times, times[1:]))):
            raise ValueError("Expected one contiguous detector burst")
        # source_id also checks every relative PNG path before opening it.
        if storage.source_id(path) != review["sourceId"]:
            raise ValueError("Burst changed since review")
        self.labels = {}
        for item in review["balls"]:
            index = names.index(item["file"])
            if index in self.labels:
                raise ValueError("Duplicate label for one detector frame")
            ball = None
            if item.get("negative") is not True:
                x, y, r = (float(item[key]) for key in ("x", "y", "radius"))
                if not (0 <= x < WIDTH and 0 <= y < HEIGHT and 1 <= r <= HEIGHT / 2):
                    raise ValueError("Invalid manual ball centre or radius")
                ball = np.array([x, y, r])
            self.labels[index] = ball

    def images(self):
        result = []
        for frame in self.frames:
            data = (self.folder / frame["file"]).read_bytes()
            image = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
            if image is None or image.shape != (HEIGHT, WIDTH, 3):
                raise ValueError("Unexpected detector image size")
            result.append(image)
        return result


class Metrics:
    def __init__(self):
        self.positive = self.negative = self.detections = self.false_on_negative = 0
        self.errors, self.radius, self.times = [], [], []

    def add(self, ball, predicted, ms=None):
        self.positive += ball is not None
        self.negative += ball is None
        if ms is not None:
            self.times.append(ms)
        if predicted is not None:
            self.detections += 1
            self.false_on_negative += ball is None
            if match(ball, predicted):
                self.errors.append(np.linalg.norm(ball[:2] - predicted[:2]))
                self.radius.append(abs(ball[2] - predicted[2]))

    def report(self):
        cpu = quantile(self.times)
        return dict(positives=self.positive, negatives=self.negative,
                    matches=len(self.errors), detections=self.detections,
                    precision=ratio(len(self.errors), self.detections),
                    recall=ratio(len(self.errors), self.positive),
                    falsePositiveRateOnNegatives=ratio(self.false_on_negative, self.negative),
                    medianCenterPx=quantile(self.errors, .5), p95CenterPx=quantile(self.errors),
                    medianRadiusErrorPx=quantile(self.radius, .5),
                    p95RadiusErrorPx=quantile(self.radius), p95CpuMs=cpu,
                    meets5msP95=cpu <= 5 if cpu is not None else None)


def evaluate(validation, exe, hue, verifier, heatmap):
    results = defaultdict(lambda: defaultdict(Metrics))
    for burst in validation:
        images = burst.images()
        native = detect(exe, burst.frames, images, hue)
        for i, ball in burst.labels.items():
            scores = results[burst.stratum]
            row = burst.frames[i]
            if "result" in row:
                live = row["result"]
                logged = None if live is None else np.array(
                    [live["x"] * WIDTH, live["y"] * HEIGHT, live["r"] * WIDTH])
                scores["logged"].add(ball, logged)
            default, personalized = native[i]
            scores["native191"].add(ball, default[:3] if default[2] else None, default[3])
            candidate = personalized[:3] if personalized[2] else None
            scores["nativePersonalHue"].add(ball, candidate, personalized[3])
            if verifier is not None:
                started = perf_counter()
                if candidate is not None and not verifier.predict([patch(images[i], candidate)])[0]:
                    candidate = None
                ms = personalized[3] + (perf_counter() - started) * 1000
                scores["hueAndPatch"].add(ball, candidate, ms)
            if heatmap is not None:
                started = perf_counter()
                predicted = heat_detection(heatmap, temporal_map(images, i))
                scores["threeFrameMLP"].add(ball, predicted, (perf_counter() - started) * 1000)
    return {group: {k: v.report() for k, v in metrics.items()} for group, metrics in results.items()}


def pose_diagnostics(validation, full):
    """Optional independent-frame comparison. Visibility is not landmark accuracy."""
    try:
        import mediapipe as mp
    except ImportError as error:
        raise ValueError("--pose-full requires the optional Python mediapipe package") from error
    lite = Path(__file__).resolve().parents[1] / "public/mediapipe/pose_landmarker_lite.task"
    if not full.is_file() or full.read_bytes() == lite.read_bytes():
        raise ValueError("Supply a local Pose Landmarker Full .task file distinct from Lite")
    results = {}
    vision = mp.tasks.vision
    for name, model in (("lite", lite), ("full", full)):
        options = vision.PoseLandmarkerOptions(
            base_options=mp.tasks.BaseOptions(model_asset_path=str(model.resolve())),
            num_poses=6, min_pose_detection_confidence=.15, min_pose_presence_confidence=.45)
        times, counts, visible = [], [], []
        with vision.PoseLandmarker.create_from_options(options) as detector:
            for burst in validation:
                for image in burst.images():
                    frame = mp.Image(image_format=mp.ImageFormat.SRGB,
                                     data=cv2.cvtColor(image, cv2.COLOR_BGR2RGB))
                    start = perf_counter()
                    poses = detector.detect(frame).pose_landmarks
                    times.append((perf_counter() - start) * 1000)
                    counts.append(len(poses))
                    for pose in poses:
                        visible.extend((pose[j].visibility or 0.) >= .5 for j in range(25, 33))
        results[name] = dict(frames=len(times), peoplePerFrame=ratio(sum(counts), len(times)),
                             lowerLegVisibility=ratio(sum(visible), len(visible)),
                             p95CpuMs=quantile(times))
    return results


def object_diagnostics(validation):
    """Run the shipped obstruction model with its separate ball category."""
    import mediapipe as mp
    model = Path(__file__).resolve().parents[1] / "public/mediapipe/efficientdet_lite0.task"
    vision = mp.tasks.vision
    options = vision.ObjectDetectorOptions(
        base_options=mp.tasks.BaseOptions(model_asset_path=str(model)),
        category_allowlist=["sports ball"], score_threshold=.15, max_results=1)
    results = defaultdict(Metrics)
    with vision.ObjectDetector.create_from_options(options) as detector:
        for burst in validation:
            images = burst.images()
            for i, ball in burst.labels.items():
                start = perf_counter()
                frame = mp.Image(image_format=mp.ImageFormat.SRGB,
                                 data=cv2.cvtColor(images[i], cv2.COLOR_BGR2RGB))
                detections = detector.detect(frame).detections
                predicted = None
                if detections:
                    box = detections[0].bounding_box
                    predicted = np.array([box.origin_x + box.width / 2, box.origin_y + box.height / 2,
                                          (box.width + box.height) / 4])
                results[burst.stratum].add(ball, predicted, (perf_counter() - start) * 1000)
    return {key: scores.report() for key, scores in results.items()}


def experiment(reviews, pose_full=None):
    train, validation, captures = [], [], {}
    missing = 0
    for record in sources(reviews, bursts=True):
        try:
            burst = Burst(record)
        except FileNotFoundError:
            # Reviews survive deletion. A changed digest still aborts the study.
            missing += 1
            continue
        if captures.setdefault(burst.start, burst.session) != burst.session:
            raise ValueError("Bursts from one capture must share one physical session")
        (train if record["split"] == "train" else validation).append(burst)
    report = dict(purpose="Offline only. Centre hit within max(3 px, manual radius).",
                  timing="CPU inference on decoded frames, 5 ms p95 target. Logged times unavailable.",
                  skippedMissingBursts=missing, trainSessions=len({b.session for b in train}),
                  validationSessions=len({b.session for b in validation}))
    if not train and not validation:
        return dict(report, status="No consented laptop burst reviews")
    hues = []
    for burst in train:
        images = burst.images()
        for i, ball in burst.labels.items():
            if ball is not None and (angle := center_hue(images[i], ball)) is not None:
                hues.append(angle)
    hue = float(np.median(hues)) if hues else 191.
    with tempfile.TemporaryDirectory(prefix="jonglage-detector-") as tmp, threadpool_limits(limits=1):
        exe = build_detector(tmp)
        verifier, heatmap, counts = fit_models(train, exe, hue)
        report.update(trainLabels=counts, hueDegrees=hue, hueVotes=len(hues),
                      validation=evaluate(validation, exe, hue, verifier, heatmap))
        if heatmap is None:
            report["status"] = "Need both positive and negative training labels for learned models"
        if pose_full is not None:
            report["poseDiagnostics"] = pose_diagnostics(validation, pose_full)
            report["efficientDet"] = object_diagnostics(validation)
    return report


def main():
    import annotations
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pose-full", type=Path,
                        help="Also compare Lite with a local Full .task via optional mediapipe")
    args = parser.parse_args()
    if "LOCALAPPDATA" in os.environ and args.pose_full is None:
        default = Path(os.environ["LOCALAPPDATA"]) / "Jonglage/learning-assets/pose_landmarker_full.task"
        if default.is_file():
            args.pose_full = default
    try:
        print(json.dumps(experiment(annotations.latest(), args.pose_full), indent=2, allow_nan=False))
    except (ValueError, KeyError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
