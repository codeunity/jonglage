"""Training-only timing diagnostics. No changes to labels or evaluation tolerance."""
import argparse
from bisect import bisect_left
from collections import Counter
import json
import math
from pathlib import Path
import subprocess

import cv2 as cv
import numpy as np

import annotations
import review
import storage


FRAME_MS = 50
FREEZE_MS = 100


def camera_spans(path, start):
    """Approximate the recorder's active views. Each crop is checked against the image."""
    spans = []
    current = {}
    for row in storage.rows(path):
        if row.get("type") == "camera":
            t = row["at"] - start
            order = row.get("sourceOrder")
            laptop = order == 0 or row.get("name") == "Laptop"
            view = dict(camera=row["camera"], order=0 if laptop else order, laptop=laptop,
                        aspect=row["width"] / row["height"], begin=t, end=t)
            current[row["camera"]] = view
            spans.append(view)
        elif row.get("type") == "ball" and row["camera"] in current:
            current[row["camera"]]["end"] = row["at"] - start
    return spans


def layout(views):
    """Match src/record.rs draw(), including mixed portrait and landscape rows."""
    if not views:
        return {}
    if len(views) > 1 and (any(v["order"] is None for v in views) or
                           len(set(v["order"] for v in views)) != len(views)):
        return {}  # Earlier logs may not identify tile order.
    views = sorted(views, key=lambda v: v["order"])
    rows = math.floor(math.sqrt(656 * sum(v["aspect"] for v in views) / 1280) + .5)
    rows = min(len(views), max(1, rows))
    height = 656 // rows
    boxes = {}
    for i in range(rows):
        count = math.ceil(len(views) / (rows - i))
        line, views = views[:count], views[count:]
        aspect = sum(v["aspect"] for v in line)
        h = min(height - 33, (1280 - (count + 1) * 8) / aspect)
        y = 64 + i * height + 25 + (height - 25 - int(h)) // 2
        x = (1280 - int(h * aspect) - (count - 1) * 8) // 2
        for view in line:
            width = int(h * view["aspect"])
            boxes[view["camera"]] = (x, y, width, int(h))
            x += width + 8
    return boxes


def signature(frame, box):
    if not box:
        return None
    x, y, w, h = box
    if min(w, h) < 16:
        return None
    # Neutral recorder gutters should border the image on both sides.
    sides = frame[y + 4:y + h - 4, [x - 4, x + w + 3], :].astype(np.int16)
    if np.mean(np.abs(sides - [22, 17, 12]) > 15) > .05:
        return None
    small = cv.resize(frame[y:y+h, x:x+w], (160, 90), interpolation=cv.INTER_AREA)
    gray = cv.cvtColor(small, cv.COLOR_BGR2GRAY)
    if np.mean(cv.absdiff(gray, 16) > 12) < .02:
        return None
    return gray


class Tile:
    def __init__(self):
        self.previous = self.last = self.box = None
        self.samples = self.unknown = self.compared = self.repeated = 0
        self.run = self.longest = self.rejected = self.freezes = 0

    def add(self, ms, frame, box):
        self.samples += 1
        image = signature(frame, box)
        if image is None:
            self.unknown += 1
        same = False
        if (image is not None and self.previous is not None and box == self.box
                and ms - self.last == FRAME_MS):
            self.compared += 1
            delta = cv.absdiff(image, self.previous)
            same = cv.mean(delta)[0] < .6 and np.mean(delta > 5) < .001
        self.run = self.run + FRAME_MS if same else 0
        self.repeated += int(same)
        self.longest = max(self.longest, self.run)
        if self.run == FREEZE_MS:
            self.freezes += 1
            self.rejected += FREEZE_MS // FRAME_MS
        elif self.run > FREEZE_MS:
            self.rejected += 1
        self.previous, self.last, self.box = image, ms, box

    def report(self):
        return dict(frames=self.samples, comparisons=self.compared, unmapped=self.unknown,
                    repeatedMs=self.repeated * FRAME_MS, longestRepeatMs=self.longest,
                    longRepeats=self.freezes, longRepeatMs=self.rejected * FRAME_MS,
                    rejectedFrames=self.unknown + self.rejected,
                    rejectionRate=(self.unknown + self.rejected) / self.samples)


def freshness(media, windows):
    spans = camera_spans(media.path, media.start)
    tiles = {}
    unmapped = 0
    for w in windows:
        for i in range(bisect_left(media.times, w["fromMs"]), bisect_left(media.times, w["toMs"])):
            ms = media.times[i]
            active = {v["camera"]: v for v in spans if v["begin"] <= ms < v["end"] + 1500}
            boxes = layout(list(active.values()))
            if not active:
                unmapped += 1
                continue
            frame = media.frame(i)
            for camera, view in active.items():
                tiles.setdefault((camera, view["laptop"]), Tile()).add(ms, frame, boxes.get(camera))
    ages = [media.age(i) for w in windows for i in range(
        bisect_left(media.times, w["fromMs"]), bisect_left(media.times, w["toMs"]))]
    measured = [a for a in ages if a is not None]
    stale = sum(abs(a) > 100 for a in measured)
    clock = dict(frames=len(ages), missing=len(ages) - len(measured), stale=stale,
                 rejectionRate=(len(ages) - len(measured) + stale) / len(ages) if ages else None,
                 medianAgeMs=float(np.median(measured)) if measured else None,
                 p95AgeMs=float(np.percentile(measured, 95)) if measured else None)
    return dict(thresholdMs=FREEZE_MS, singleLaptop=bool(spans) and all(v["laptop"] for v in spans),
                laptopClock=clock if media.clock is not None else None,
                excludedWindows=dict(Counter(w["timeRejection"] for w in windows if "timeRejection" in w)),
                framesWithoutCamera=unmapped,
                tiles=[dict(camera=c, laptop=laptop, **tile.report()) for (c, laptop), tile in tiles.items()],
                interpretation="Repeated or static images are a proxy. Motion cannot establish capture time.")


def peaks(stream):
    """Short high-frequency attacks, 5 ms blocks. Keep only the energy envelope."""
    energy = []
    while chunk := stream.read(160 * 200):
        blocks = len(chunk) // 160
        if blocks:
            samples = np.frombuffer(chunk, "<i2", count=blocks * 80).astype(np.float32).reshape(-1, 80)
            energy.extend(np.sqrt(np.mean(np.diff(samples, axis=1) ** 2, axis=1)))
    envelope = np.asarray(energy)
    times = []
    for i in range(1, len(envelope)):
        level = envelope[i]
        if level < 40 or level < 1.8 * envelope[i - 1]:
            continue
        if level < max(envelope[max(0, i - 10):i + 11]):
            continue
        if level >= 3 * np.median(envelope[max(0, i - 40):i + 41]):
            times.append(i * 5 + 2.5)
    return times


def audio_peaks(movie):
    cmd = ["ffmpeg", "-nostdin", "-loglevel", "error", "-i", str(movie), "-map", "0:a:0",
           "-vn", "-af", "aresample=async=1:first_pts=0", "-ac", "1", "-ar", "16000",
           "-f", "s16le", "pipe:1"]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as proc:
        times = peaks(proc.stdout)
        if proc.wait():
            raise ValueError("No decodable microphone track in this training recording")
    return times


def offsets(times, windows):
    """Reject ambiguous pairs in either direction. Never promote a peak to a contact."""
    tolerance = annotations.TOLERANCE_MS
    deltas = []
    total = missing = ambiguous = 0
    for w in windows:
        if not w["timed"]:
            continue
        candidates = [t for t in times if w["fromMs"] <= t < w["toMs"]]
        contacts = w["touchesMs"]
        total += len(contacts)
        for contact in contacts:
            near = [t for t in candidates if abs(t - contact) <= tolerance]
            if not near:
                missing += 1
            elif len(near) != 1 or sum(abs(t - near[0]) <= tolerance for t in contacts) != 1:
                ambiguous += 1
            else:
                deltas.append(near[0] - contact)
    return dict(contacts=total, matched=len(deltas), missing=missing, ambiguous=ambiguous,
                rejectionRate=1 - len(deltas) / total if total else None,
                medianPeakMinusLabelMs=float(np.median(deltas)) if deltas else None,
                p95AbsoluteMs=float(np.percentile(np.abs(deltas), 95)) if deltas else None,
                toleranceMs=tolerance, interpretation="Sounds can include speech or game effects. Diagnostic only.")


def report(path, audio=False):
    path = path.resolve()
    # Require a known training path before opening any media, including its ZIP directory.
    records = [r for r in annotations.latest() if r["split"] == "train" and r["passId"] == "1"
               and Path(r["path"]).resolve() == path]
    if len(records) != 1 or path.suffix.lower() != ".zip":
        raise ValueError("Select a sealed blind training ZIP")
    record = records[0]
    windows = [w for w in record["windows"] if w["stratum"] == "random"]
    if not windows:
        raise ValueError("No random training windows")
    with review.open_media(path) as media:
        if (record["sourceId"] != media.source or record["videoSha256"] != media.video_hash or
                record.get("clockSha256") != media.clock_hash):
            raise ValueError("Recording changed since blind review")
        result = freshness(media, windows)
        if audio:
            if not any(w["timed"] and w["touchesMs"] for w in windows):
                raise ValueError("No blind timed training contacts for comparison")
            result["audio"] = offsets(audio_peaks(media.movie), windows)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    parser.add_argument("--audio", action="store_true", help="Opt in to transient analysis of the recorded mic")
    args = parser.parse_args()
    try:
        print(json.dumps(report(args.path, args.audio), indent=2))
    except (OSError, ValueError) as error:
        parser.error(str(error))
