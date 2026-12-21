"""Silent review of a desktop ZIP, a laptop burst or a legacy WebM."""
import argparse
from bisect import bisect_left
from contextlib import contextmanager
import copy
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile
import time
from zipfile import BadZipFile, ZipFile

import cv2 as cv
import numpy as np

import annotations as labels
import storage


TITLE = "Jonglage   /   Local teaching"
TEXT, DIM, GOLD, GREEN = (246, 245, 239), (178, 165, 149), (56, 175, 255), (166, 230, 96)
WIDTH, HEIGHT, TOP = 960, 540, 52


class Media:
    legacy = False

    def __init__(self, path):
        self.path = path
        self.source = storage.source_id(path)
        meta = storage.header(path)
        self.session_start = meta.get("sessionStartAt")
        self.burst = path.name == "burst.json"
        self.video_hash = None
        self.clock_hash = None
        self.clock = None
        self.team = meta.get("team") is True
        if self.burst:
            if (meta["version"] != 1 or meta["stratum"] not in ("random", "hard")
                    or meta.get("source") != "laptop" or meta.get("consent") is not True):
                raise ValueError("Expected a consented laptop burst")
            self.start = meta["startAt"]
            self.stratum = meta["stratum"]
            self.files = [frame["file"] for frame in meta["frames"]]
            self.times = [round(frame["at"] - self.start) for frame in meta["frames"]]
            if (not self.times or self.times[0] < 0 or len(set(self.files)) != len(self.files)
                    or any(a >= b for a, b in zip(self.times, self.times[1:]))):
                raise ValueError("Expected distinct frames in capture order")
            self.duration = self.times[-1] + 1
            self.laptop = True
        else:
            if meta.get("source") != "Jonglage desktop":
                raise ValueError("Only native Jonglage desktop mosaics can be masked safely")
            self.start = meta["at"]
            self.laptop = False
            self.stop = None
            for row in storage.rows(path):
                if row.get("type") == "camera" and row.get("sourceOrder") == 0:
                    self.laptop = True
                elif row.get("type") == "stop":
                    self.stop = row["at"]
                elif row.get("type") == "mode" and not row.get("team"):
                    self.team = False

    def open_video(self, movie):
        self.movie = movie
        with ZipFile(self.path) as archive:
            clips = [f for f in archive.infolist() if f.filename.endswith(".mp4")]
            if len(clips) != 1 or clips[0].filename[:-4] + ".tracking.jsonl" not in archive.namelist():
                raise ValueError("Expected one native MP4 with its matching tracking log")
            clocks = [f for f in archive.infolist() if f.filename == "laptop-frames.json"]
            if clocks:
                if len(clocks) != 1 or clocks[0].file_size > 4 * 1024 * 1024:
                    raise ValueError("Invalid laptop frame metadata")
                data = archive.read(clocks[0])
                self.clock_hash = hashlib.sha256(data).hexdigest()
                self.clock = json.loads(data)
            digest = hashlib.sha256()
            with archive.open(clips[0]) as src, movie.open("xb") as dst:
                while block := src.read(1024 * 1024):
                    digest.update(block)
                    dst.write(block)
            self.video_hash = digest.hexdigest()
        # src/record.rs writes one silent video track at 20 fps, even if a mic
        # track was muxed later. VideoCapture reads images without playing audio.
        self.video = cv.VideoCapture(str(movie), cv.CAP_FFMPEG)
        size = self.video.get(cv.CAP_PROP_FRAME_WIDTH), self.video.get(cv.CAP_PROP_FRAME_HEIGHT)
        count = int(self.video.get(cv.CAP_PROP_FRAME_COUNT))
        if size != (1280, 720) or self.video.get(cv.CAP_PROP_FPS) != 20 or count < 1:
            raise ValueError("Expected a native 1280 x 720, 20 fps desktop video")
        if self.clock_hash and (not isinstance(self.clock, list) or len(self.clock) != count or any(
                t is not None and (type(t) not in (int, float) or not math.isfinite(t)) for t in self.clock)):
            raise ValueError("Laptop frame clock does not match the video")
        self.duration = count * 50
        if self.stop is not None:
            # The last video frame may straddle the log's exclusive stop.
            self.duration = min(self.duration, math.floor(self.stop - self.start))
            if self.duration <= 0:
                raise ValueError("Empty recording")
        self.times = range(0, self.duration, 50)

    def age(self, i):
        if self.clock is None or self.clock[i] is None:
            return None
        return (self.start + self.times[i]) - self.clock[i]

    def align(self, w):
        """Retain the UI frame marks for revision. Publish only verified capture times."""
        if not w["timed"] or w["clock"] != "laptop-preview":
            return w
        window = dict(w, previewEvents=w["events"], previewEndsMs=w["endsMs"],
                      previewTouchesMs=w["touchesMs"])

        def reject(reason):
            return dict(window, timed=False, touchesMs=None, timeRejection=reason)

        if self.clock is None:
            return reject("No laptop clock")
        if not self.laptop or not self.team:
            return reject("Need Team laptop")
        lo, hi = w["fromMs"], w["toMs"]
        marks = sorted(set(w["endsMs"]) | {e["ms"] for e in w["events"]})
        frames = range(bisect_left(self.times, lo), bisect_left(self.times, hi))
        stale = sum(1 for i in frames if (age := self.age(i)) is None or abs(age) > 100)
        if not w["touchesMs"] and stale:
            return reject("Stale negative")
        if 10 * stale > len(frames):
            return reject("Low freshness")
        mapped = {}
        previous = -1
        for ms in marks:
            i = ms // 50
            age = self.age(i)
            if age is None or abs(age) > 100:
                return reject("Stale frame")
            t = round(self.clock[i] - self.start)
            if not lo <= t < hi:
                return reject("Outside interval")
            if t <= previous:
                return reject("Repeated frame")
            mapped[ms] = previous = t
        return dict(window, clock="laptop-synced",
                    events=[dict(e, ms=mapped[e["ms"]]) for e in w["events"]],
                    endsMs=[mapped[t] for t in w["endsMs"]],
                    touchesMs=[mapped[t] for t in w["touchesMs"]])

    def frame(self, i):
        if self.burst:
            image = cv.imread(str(self.path.parent / self.files[i]), cv.IMREAD_COLOR)
            if image is None or image.shape[:2] != (270, 480):
                raise ValueError("Expected a 480 x 270 teaching frame")
        else:
            if int(self.video.get(cv.CAP_PROP_POS_FRAMES)) != i:
                self.video.set(cv.CAP_PROP_POS_FRAMES, i)
            ok, image = self.video.read()
            if not ok or int(self.video.get(cv.CAP_PROP_POS_FRAMES)) != i + 1:
                raise ValueError("Could not decode the requested video frame")
            image[:64] = 0  # Mask both score and calls before any resizing or display.
        return image


class LegacyWebM:
    """Browser preview PTS support navigation only. Never infer capture times."""
    legacy = True
    burst = laptop = False
    clock = clock_hash = session_start = None

    def __init__(self, movie):
        self.movie = movie
        log = movie.with_suffix(".tracking.jsonl")
        self.path = log if log.is_file() else movie
        meta = storage.header(log) if self.path == log else {}
        self.start = meta.get("at", 0)
        self.team = meta.get("team") is True
        self.video_hash = storage.source_id(movie)
        self.source = storage.source_id(log) if self.path == log else self.video_hash
        from video_library import webm_clock
        self.times, self.duration = webm_clock(movie)
        self.video = cv.VideoCapture(str(movie), cv.CAP_FFMPEG)
        self.next = 0

    @staticmethod
    def decoded_clock(movie):
        """Fallback for WebMs without a verified one-packet-per-frame clock."""
        probe = subprocess.run([
            "ffprobe", "-v", "error", "-protocol_whitelist", "file", "-select_streams", "v:0",
            "-show_frames", "-show_entries",
            "frame=best_effort_timestamp_time,duration_time,pkt_duration_time,width,height",
            "-of", "json", str(movie)], stdin=subprocess.DEVNULL, capture_output=True,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if probe.returncode:
            raise ValueError("FFprobe could not read this WebM")
        frames = json.loads(probe.stdout).get("frames", [])
        if not frames or any((f["width"], f["height"]) != (1280, 720) for f in frames):
            raise ValueError("Expected a 1280 x 720 browser recording")
        pts = [float(f["best_effort_timestamp_time"]) for f in frames]
        times = [round((t - pts[0]) * 1000) for t in pts]
        if any(b < a for a, b in zip(times, times[1:])):
            raise ValueError("WebM presentation times are out of order")
        tail = frames[-1].get("duration_time", frames[-1].get("pkt_duration_time", 0))
        return times, times[-1] + max(1, round(float(tail) * 1000))

    def frame(self, i):
        # A VFR WebM can lack both cues and duration. OpenCV estimates a seek
        # from nominal FPS, so verify its PTS and decode forward on a miss.
        if i < self.next or i > self.next + 30:
            self.video.set(cv.CAP_PROP_POS_MSEC, self.times[i])
            if self.video.grab():
                t = round(self.video.get(cv.CAP_PROP_POS_MSEC))
                j = bisect_left(self.times, t)
                if j <= i and self.times[j] == t and self.times[j:j+2] != [t, t]:
                    self.next = j + 1
                else:
                    self.next = -1
            else:
                self.next = -1
            if self.next < 0:
                self.video.open(str(self.movie), cv.CAP_FFMPEG)
                self.next = 0
        while self.next <= i:
            if not self.video.grab():
                raise ValueError("Incomplete WebM frame sequence")
            self.next += 1
        ok, image = self.video.retrieve()
        if (not ok or image.shape[:2] != (720, 1280) or
                round(self.video.get(cv.CAP_PROP_POS_MSEC)) != self.times[i]):
            raise ValueError("WebM frame did not match its presentation timestamp")
        image[:64] = 0  # public/recorder.js puts calls and the score in this header.
        return image

    def align(self, w):
        if w["totalOnly"] is None:
            raise ValueError("Enter a manual total with T before sealing")
        return labels.window(w["fromMs"], w["toMs"], "guided", [], [], total=w["totalOnly"])


@contextmanager
def open_media(path):
    if path.suffix.lower() == ".webm":
        media = LegacyWebM(path)
        try:
            yield media
        finally:
            media.video.release()
        return
    if path.name != "burst.json" and path.suffix.lower() != ".zip":
        raise ValueError("Select a native ZIP with video, a WebM or a burst.json")
    media = Media(path)
    if media.burst:
        yield media
    else:
        work = storage.ROOT / "work"
        work.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="review-", dir=work) as directory:
            try:
                media.open_video(Path(directory) / "original-may-contain-audio.mp4")
                yield media
            finally:
                if hasattr(media, "video"):
                    media.video.release()


def blank():
    return np.full((736, 1280, 3), (33, 25, 19), dtype=np.uint8)


def text(canvas, s, x, y, color=TEXT, scale=.54):
    cv.putText(canvas, s, (x, y), cv.FONT_HERSHEY_SIMPLEX, scale, color, 1, cv.LINE_AA)


class Cancel(Exception):
    pass


def key(delay=30):
    code = cv.waitKeyEx(delay)
    try:
        visible = cv.getWindowProperty(TITLE, cv.WND_PROP_VISIBLE)
    except cv.error:
        visible = 0  # Win32 already destroyed the window.
    if code == 27 or visible < 1:
        raise Cancel()
    arrows = {2424832: "a", 2555904: "d", 2490368: "w", 2621440: "s"}
    return arrows.get(code, chr(code).lower() if 0 < code < 128 else "")


def prompt(title, subtitle, default="", allowed="abcdefghijklmnopqrstuvwxyz0123456789-_."):
    value = default
    while True:
        canvas = blank()
        text(canvas, title, 64, 210, GOLD, .9)
        text(canvas, subtitle, 64, 266)
        text(canvas, value + "_", 64, 352, GREEN, .8)
        text(canvas, "Enter to continue     Backspace to edit     Esc to cancel", 64, 500, DIM)
        cv.imshow(TITLE, canvas)
        k = key()
        if k in ("\r", "\n"):
            return value
        if k == "\b":
            value = value[:-1]
        elif k in allowed and len(value) < 64:
            value += k


def choose(title, options):
    if not options:
        raise ValueError("No native recordings or teaching bursts found")
    i = 0
    while True:
        canvas = blank()
        text(canvas, title, 40, 62, GOLD, .82)
        text(canvas, "W / S move     A / D page     Enter select     Esc cancel", 40, 110, DIM)
        for n in range(i // 14 * 14, min((i // 14 + 1) * 14, len(options))):
            text(canvas, (">  " if n == i else "   ") + options[n][:96],
                 44, 168 + n % 14 * 38, GREEN if n == i else TEXT, .62)
        cv.imshow(TITLE, canvas)
        k = key()
        if k in ("\r", "\n"):
            return i
        i = max(0, min(len(options) - 1, i + {"w": -1, "s": 1, "a": -14, "d": 14}.get(k, 0)))


def review_type(path):
    """Explain what the source can teach without reading any saved calls."""
    if path.name == "burst.json":
        return "Vision / mark ball"
    if path.suffix.lower() == ".webm":
        return "WebM / total only"
    if path.suffix.lower() != ".zip":
        return "Log / no video"
    try:
        with ZipFile(path) as archive:
            if "laptop-frames.json" not in archive.namelist():
                return "Old ZIP / total only"
            meta = storage.header(path)
            if not meta.get("team") or meta.get("model"):
                return "ZIP / review only"
            clock = archive.getinfo("laptop-frames.json")
            if clock.file_size <= 4 * 1024 * 1024 and any(
                    t is not None for t in json.loads(archive.read(clock))):
                return "Team ZIP / scoring"
            return "ZIP / total only"
    except (OSError, ValueError, TypeError, BadZipFile):
        return "Unreadable ZIP"


def select_path():
    files = [*storage.RECORDINGS.glob("*.zip"), *storage.RECORDINGS.glob("*.tracking.jsonl"),
             *(storage.ROOT / "bursts").glob("*/burst.json")]
    if folder := os.environ.get("JONGLAGE_FOOTAGE"):
        files.extend(p for p in Path(folder).glob("*.webm") if p.is_file())
    files.sort(key=lambda f: f.stat().st_mtime, reverse=True)
    options = []
    for path in files:
        date = time.strftime("%Y-%m-%d   %H:%M:%S", time.localtime(path.stat().st_mtime))
        name = path.parent.name if path.name == "burst.json" else path.name
        options.append(f"{date}     {review_type(path):22}    {name}")
    return files[choose("For scoring, choose a Team ZIP. For Vision, choose a burst.", options)]


def log_total(args, path):
    """Manual report only. No time labels, reset hints or recorded score."""
    if args.reveal or args.split not in (None, "train") or args.pass_id not in (None, "guided"):
        raise ValueError("Tracking-only sources accept guided training totals only")
    start = storage.header(path)["at"]
    duration = math.ceil(max(row.get("at", start) for row in storage.rows(path)) - start)
    if duration <= 0:
        raise ValueError("Empty tracking interval")
    session = args.session or prompt("Physical session ID", "Guided training total. Use the same ID across related files.")
    if args.total is None:
        if not args.guided:
            args.guided = prompt("Time interval in seconds", "Enter start:end or leave blank for the whole log.",
                                 allowed="0123456789.:")
        args.total = int(prompt("Known Team total", "Exclude the starting lift. Saved calls remain hidden.",
                                allowed="0123456789"))
    lo, hi = 0, duration
    if args.guided:
        lo, hi = (round(float(s) * 1000) for s in args.guided.split(":"))
    if hi > duration:
        raise ValueError("Interval extends beyond the log")
    w = labels.window(lo, hi, "guided", [], [], total=args.total)
    return labels.seal(dict(sourceId=storage.source_id(path), path=str(path), session=session,
                            split="train", passId="guided", startAt=start, windows=[w], balls=[]))


def samples(args, media, prior):
    if prior and args.pass_id != "guided":
        return labels.intervals(prior)
    if args.pass_id == "guided":
        start, end = 0, media.duration
        if args.guided:
            start, end = (round(float(s) * 1000) for s in args.guided.split(":"))
        if not (0 <= start < end <= media.duration and
                bisect_left(media.times, start) < bisect_left(media.times, end)):
            raise ValueError("Guided interval must include at least one frame in this recording")
        return [(start, end, "guided")]
    if media.burst:
        return [(0, media.duration, media.stratum)]
    return labels.strata(media.duration, args.seed, args.seconds, args.strata)


class Review:
    def __init__(self, media, record, intervals, prior=None):
        self.media = media
        self.record = record
        self.intervals = intervals
        self.balls = {}
        self.drafts = []
        self.player = "1"
        self.history = []
        self.drag = None
        self.cached = None
        self.calls = None
        self.notice = ""
        if prior:
            self.balls = {ball["file"]: ball for ball in prior["balls"]}
        for n in range(len(intervals)):
            existing = prior["windows"][n] if prior else None
            events = existing.get("previewEvents", existing["events"]) if existing else []
            ends = existing.get("previewEndsMs", existing["endsMs"]) if existing else []
            clock = existing["clock"] if existing else ("laptop-capture" if media.burst else "")
            self.drafts.append(dict(
                events={e["ms"]: e for e in events}, ends=set(ends),
                reviewed=False, total=existing["totalOnly"] if existing else None,
                clock="laptop-preview" if clock == "laptop-synced" else clock))
        self.select(0)

    def select(self, n):
        self.n = n % len(self.intervals)
        start, end, _ = self.intervals[self.n]
        self.first = bisect_left(self.media.times, start)
        self.last = bisect_left(self.media.times, end) - 1
        self.draft = self.drafts[self.n]
        self.seek(self.first)

    def seek(self, frame):
        self.i = min(self.last, max(self.first, frame))
        self.ms = self.media.times[self.i]
        self.playing = False
        self.drag = None

    def result(self, n):
        draft = dict(self.drafts[n])
        draft["events"] = draft["events"].values()
        return labels.window(*self.intervals[n], **draft)

    def remember(self):
        self.history.append((self.n, self.i, copy.deepcopy(self.draft), self.balls.copy()))
        self.history = self.history[-100:]
        self.draft["reviewed"] = False
        self.playing = False

    def mark(self, kind):
        self.remember()
        events = self.draft["events"]
        ends = self.draft["ends"]
        if events.get(self.ms, {}).get("kind") in ("floor", "hand"):
            ends.discard(self.ms)
        if kind is None:
            events.pop(self.ms, None)
            return
        if kind in ("floor", "hand"):
            ends.add(self.ms)
        player = "" if kind in ("floor", "unsure") else self.player
        events[self.ms] = dict(ms=self.ms, kind=kind, player=player)

    def ball(self, **label):
        if self.media.burst:
            self.remember()
            name = self.media.files[self.i]
            if label:
                self.balls[name] = dict(file=name, **label)
            else:
                self.balls.pop(name, None)

    def mouse(self, event, x, y, flags, _):
        if event == cv.EVENT_LBUTTONDOWN and 0 <= x < WIDTH and TOP + HEIGHT <= y < TOP + HEIGHT + 36:
            times = self.media.times
            ms = times[self.first] + (times[self.last] - times[self.first]) * x / (WIDTH - 1)
            i = bisect_left(times, ms, self.first, self.last)
            self.seek(i - 1 if i > self.first and ms - times[i-1] < times[i] - ms else i)
        elif self.media.burst:
            if event == cv.EVENT_LBUTTONDOWN and 0 <= x < WIDTH and TOP <= y < TOP + HEIGHT:
                self.playing = False
                self.drag = x, y
            if self.drag and event == cv.EVENT_LBUTTONUP:
                cx, cy = self.drag
                radius = math.hypot(x - cx, y - cy) / 2
                self.drag = None
                if 1 <= radius <= 135:
                    self.ball(x=cx / 2, y=(cy - TOP) / 2, radius=round(radius, 2))

    def handle(self, k):
        if self.media.legacy:
            if k in ("j", "m"):
                target = self.ms + (1000 if k == "m" else -1000)
                self.seek(bisect_left(self.media.times, target))
                return
            if k in ("k", "x"):
                self.remember()
                self.draft["total"] = max(0, min(100000, (self.draft["total"] or 0) + (1 if k == "k" else -1)))
                return
            if k not in ("a", "d", " ", "u", "t", "\r", "\n"):
                return
        kinds = {"k": "legal", "r": "repeat", "f": "floor", "h": "hand", "l": "lift",
                 "?": "unsure", "/": "unsure", "x": None}
        if k in kinds:
            self.mark(kinds[k])
        elif k in "123456789" and k:
            self.player = k
        elif k in ("a", "d", "j", "m"):
            self.seek(self.i + {"a": -1, "d": 1, "j": -20, "m": 20}[k])
        elif k in ("[", "]"):
            self.select(self.n + (1 if k == "]" else -1))
        elif k == " ":
            if self.i == self.last:
                self.seek(self.first)
            self.playing = not self.playing and self.i < self.last
            if self.playing:
                self.deadline = time.monotonic() + (self.media.times[self.i+1] - self.ms) / 1000
        elif k == "e":
            self.remember()
            self.draft["ends"].symmetric_difference_update([self.ms])
        elif k == "n":
            self.ball(negative=True)
        elif k == "b":
            self.ball()
        elif k == "v" and not self.media.burst and self.media.laptop:
            self.remember()
            self.draft["clock"] = "" if self.draft["clock"] else "laptop-preview"
        elif k == "u" and self.history:
            n, frame, self.drafts[n], self.balls = self.history.pop()
            self.select(n)
            self.seek(frame)
        elif k == "t":
            self.playing = False
            instruction = ("Exclude the initial lift. Leave blank to clear the total." if self.media.legacy
                           else "Exclude the initial lift. Leave blank to use contacts.")
            value = prompt("Team total only", instruction, allowed="0123456789")
            if value and int(value) > 100000:
                raise ValueError("Total out of range")
            self.remember()
            self.draft["total"] = int(value) if value else None
        elif k in ("\r", "\n"):
            self.draft["reviewed"] = True
            self.playing = False
            if self.n + 1 < len(self.intervals):
                self.select(self.n + 1)

    def windows(self):
        return [self.media.align(self.result(n)) for n in range(len(self.intervals))]

    def commit(self):
        windows = self.windows()
        balls_only = self.balls and all(not w["events"] and w["totalOnly"] is None for w in windows)
        if not balls_only and not all(d["reviewed"] for d in self.drafts):
            raise ValueError("Confirm each window with Enter before sealing")
        if storage.source_id(self.media.path) != self.media.source:
            raise ValueError("Source changed during review")
        if self.media.legacy:
            if self.record["split"] != "train" or self.record["passId"] != "guided":
                raise ValueError("WebM supports guided training totals only")
            if self.media.path != self.media.movie and storage.source_id(self.media.movie) != self.media.video_hash:
                raise ValueError("Movie changed during review")
            self.record.update(legacy=True, moviePath=str(self.media.movie))
        return labels.seal(dict(self.record, windows=windows, balls=list(self.balls.values()),
                                clockSha256=self.media.clock_hash, team=self.media.team))

    def draw(self):
        if self.cached != self.i:
            self.image = cv.resize(self.media.frame(self.i), (WIDTH, HEIGHT))
            self.cached = self.i
        canvas = blank()
        canvas[TOP:TOP + HEIGHT, :WIDTH] = self.image
        if self.media.burst:
            ball = self.balls.get(self.media.files[self.i])
            if ball and ball.get("negative"):
                text(canvas, "No ball", 20, TOP + 36, GOLD, .8)
            elif ball:
                cv.circle(canvas, (round(2 * ball["x"]), TOP + round(2 * ball["y"])),
                          round(2 * ball["radius"]), GREEN, 2, cv.LINE_AA)
            if self.drag:
                cv.drawMarker(canvas, self.drag, GOLD, cv.MARKER_CROSS, 18)
        w = self.result(self.n)
        mode = "GUIDED" if self.record["passId"] == "guided" else "BLIND"
        done = sum(d["reviewed"] for d in self.drafts)
        title = "WEBM    GUIDED TRAINING" if self.media.legacy else f"{mode}    {self.record['split'].upper()}    Pass {self.record['passId']}"
        text(canvas, title, 18, 33, GOLD, .65)
        text(canvas, f"Window {self.n + 1} / {len(self.drafts)}    {done} confirmed", 368, 33)
        text(canvas, f"{self.ms / 1000:.3f} s      Frame {self.i + 1}", 717, 33)
        text(canvas, "CONFIRMED" if self.draft["reviewed"] else "IN REVIEW", 986, 33, GREEN, .66)
        heading = f"Player {self.player}    Team {w['score']}"
        if self.media.legacy:
            heading = "Enter total" if self.draft["total"] is None else f"Team {w['score']}"
        text(canvas, heading, 984, 86, TEXT, .72)
        if self.draft["total"] is not None:
            basis = "Entered total only"
        elif any(e["kind"] == "unsure" for e in w["events"]):
            basis = "Unsure - excluded"
        else:
            basis = {"laptop-preview": "Fresh laptop only", "laptop-capture": "Laptop frame clock",
                     "": "Totals only"}.get(w["clock"])
        if w["clock"] == "laptop-preview":
            status = self.media.align(labels.window(*self.intervals[self.n], w["events"],
                                                    w["endsMs"], clock=w["clock"], total=w["totalOnly"]))
            if "timeRejection" in status:
                basis = status["timeRejection"] + " - total"
        text(canvas, basis, 984, 121, GOLD)
        text(canvas, "WEBM   /   TRAINING" if self.media.legacy else "YOUR EVENTS", 984, 170, DIM)
        lines = {e["ms"]: f"{e['kind']}  {e['player']}" for e in w["events"]}
        for t in w["endsMs"]:
            lines[t] = lines.get(t, "") + "   end"
        times = sorted(lines)
        start = max(0, min(len(times) - 10, bisect_left(times, self.ms) - 5))
        for j, t in enumerate(times[start:start + 10]):
            text(canvas, f"{t / 1000:7.3f}  {lines[t]}", 978, 204 + j * 28, GREEN if t == self.ms else TEXT)
        if self.calls is not None:
            text(canvas, "REVEALED", 984, 506, GOLD)
            nearby = [(t, c) for t, c in self.calls if abs(t - self.ms) <= (0 if self.media.burst else 500)]
            for j, (t, call) in enumerate(sorted(nearby, key=lambda r: abs(r[0] - self.ms))[:3]):
                text(canvas, f"{t / 1000:.3f}   {call}"[:31], 984, 532 + 26 * j)
        elif self.media.burst:
            text(canvas, f"{len(self.balls)} / {len(self.media.files)} frames labelled", 984, 553, DIM)
        else:
            if self.media.clock is not None:
                age = self.media.age(self.i)
                message = "No laptop frame" if age is None else f"Laptop age {age:.0f} ms"
                text(canvas, message, 984, 489, GREEN if age is not None and abs(age) <= 100 else GOLD)
            text(canvas, "Exclude the starting lift.", 984, 522, DIM)
            text(canvas, "Next kick can score for", 984, 551, DIM)
            text(canvas, "the same player.", 984, 580, DIM)
        def x(t):
            lo, hi = self.media.times[self.first], self.media.times[self.last]
            return round((WIDTH - 1) * (t - lo) / max(1, hi - lo))
        cv.line(canvas, (0, 610), (WIDTH - 1, 610), DIM, 2)
        if self.media.burst:
            for i in range(self.first, self.last + 1):
                if self.media.files[i] in self.balls:
                    cv.circle(canvas, (x(self.media.times[i]), 610), 4, GREEN, -1)
        for t in times:
            cv.line(canvas, (x(t), 600), (x(t), 620), GOLD if t in w["endsMs"] else GREEN, 3)
        cv.circle(canvas, (x(self.ms), 610), 6, TEXT, -1)
        if self.media.legacy:
            text(canvas, "Space play/pause    A/D frame    J/M jump one second    Click timeline to seek    Esc exit", 15, 648)
            text(canvas, "T enter total    K add one    X subtract one    U undo    Enter confirm    S seal", 15, 679)
            text(canvas, self.notice or "Browser presentation times are for navigation only. Only the total is stored.",
                 15, 714, GOLD if self.notice else GREEN)
            return canvas
        text(canvas, "Space play/pause    A/D frame    J/M jump    [ / ] window    Click timeline to seek    Enter confirm    S seal    Esc exit", 15, 648)
        text(canvas, "1-9 player    K contact    R repeat    L lift    H hand    F floor    ? unsure    E split/join    X remove    U undo    T total", 15, 679)
        if self.media.burst:
            hint = "Drag from centre to edge to label a ball.   N no visible ball    B clear ball label    Leave ambiguous frames blank."
        elif self.media.clock is None:
            hint = "Legacy recording with no laptop frame clock. Totals only."
        elif self.media.laptop:
            hint = "V toggle timing only if all contacts were visible in a fresh Laptop tile.   Phone views supply totals only."
        else:
            hint = "Phone previews supply totals only. Use T to enter a total."
        text(canvas, self.notice or hint, 15, 714, GOLD if self.notice else GREEN)
        return canvas

    def run(self):
        cv.setMouseCallback(TITLE, self.mouse)
        while True:
            cv.imshow(TITLE, self.draw())
            k = key(8 if self.playing else 35)
            if k:
                self.notice = ""
                try:
                    if k == "s":
                        self.playing = False
                        cv.setMouseCallback(TITLE, lambda *_: None)
                        windows = self.windows()
                        timed = sum(w["timed"] for w in windows)
                        totals = sum(w["scored"] for w in windows) - timed
                        summary = f"Seal {timed} timed windows, {totals} totals and {len(self.balls)} ball labels?"
                        action = choose(summary,
                                        ["Continue editing", "Seal this review"])
                        cv.setMouseCallback(TITLE, self.mouse)
                        if action:
                            return self.commit()
                    else:
                        self.handle(k)
                except ValueError as exc:
                    self.notice = str(exc)
            if self.playing and time.monotonic() >= self.deadline:
                self.seek(self.i + 1)
                if self.i < self.last:
                    self.deadline += (self.media.times[self.i + 1] - self.ms) / 1000
                    self.playing = True


def reveal(media):
    """Only call after a seal. Record exposure before reading predictions."""
    if media.legacy:
        raise ValueError("WebM review never reveals predictions")
    labels.reveal(media.source)
    if media.burst:
        calls = []
        for t, frame in zip(media.times, storage.header(media.path)["frames"]):
            result = frame.get("result")
            label = "no detection" if not result else f"confidence {result['confidence']:.2f}"
            calls.append((t, label))
        return calls
    return [(round(row["time"] - media.start), row["kind"])
            for row in storage.rows(media.path) if row.get("type") == "decision"]


def run(args, media):
    if media.legacy:
        if args.reveal or args.split not in (None, "train") or args.pass_id not in (None, "guided"):
            raise ValueError("WebM supports guided training totals only")
        args.split, args.pass_id = "train", "guided"
    history = labels.history()
    existing = [r for r in history if r["action"] == "seal" and r["sourceId"] == media.source]
    same = [r for r in history if r["action"] == "seal" and media.session_start is not None
            and r.get("sessionStartAt") == media.session_start]
    known = (existing or same or [{}])[-1]
    session = args.session or known.get("session") or prompt(
        "Name this play session", "Try practice1. Reuse the ID for all files from this session. No names or spaces.")
    split = args.split or known.get("split")
    if not split:
        split = labels.SPLITS[choose("How should Jonglage use this session?", [
            "Train     Start here. Use these examples for practice.",
            "Validation     A different session to compare models. Locked after saving.",
            "Test     Reserve for the final check. Locked after saving."])]
    if args.guided or args.reveal:
        args.pass_id = "guided"
    if not args.pass_id and existing:
        args.pass_id = ("2", "1", "guided")[choose("Review pass", [
            "2     Independent blind timing repeat",
            "1     Revise your first review",
            "Guided correction     Excluded from the random sample"])]
    args.pass_id = args.pass_id or "1"
    labels.check_assignment(history, media.source, session, split, args.pass_id, media.session_start)
    blind = [r for r in existing if r["passId"] == "1"]
    prior = [r for r in existing if r["passId"] == args.pass_id]
    intervals = samples(args, media, blind[-1] if blind else None)
    if args.reveal and existing:
        prior = [existing[-1]]
        intervals = [(a, b, "guided") for a, b, _ in labels.intervals(prior[-1])]
    if prior and labels.intervals(prior[-1]) != intervals and not args.reveal:
        prior = []
    record = dict(path=str(media.path), sourceId=media.source, session=session, split=split,
                  passId=args.pass_id, startAt=media.start, videoSha256=media.video_hash,
                  sessionStartAt=media.session_start, seed=blind[0]["seed"] if blind else args.seed)
    review = Review(media, record, intervals, prior[-1] if prior else None)
    if args.reveal:
        review.calls = reveal(media)
    saved = review.run()
    print("Sealed", saved["seal"], flush=True)
    choices = ["Finish"]
    if split == "train" and args.pass_id == "1" and any(w["timed"] for w in saved["windows"]) and not media.burst:
        choices[0] = "Finish     Keep the calls hidden. Review this ZIP later as pass 2, then run Pilot."
    if split == "train" and args.pass_id != "guided":
        choices.append("Reveal recorded calls and correct as guided training data. Ends blind review of this source.")
    if choose("Sealed locally    " + saved["seal"][:16], choices):
        args.reveal = True
        run(args, media)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", nargs="?", type=Path)
    parser.add_argument("--session", help="Anonymous physical-session ID across all related sources")
    parser.add_argument("--split", choices=labels.SPLITS)
    parser.add_argument("--pass-id", choices=("1", "2", "guided"))
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--seconds", type=int, default=30, help="Random window duration")
    parser.add_argument("--strata", type=int, default=4, help="Number of time strata")
    parser.add_argument("--guided", metavar="START:END", help="Manual interval in seconds, training only")
    parser.add_argument("--total", type=int, help="Known Team total for a plain tracking log, training only")
    parser.add_argument("--reveal", action="store_true", help="End blind review of sealed training data")
    parser.add_argument("--pilot", action="store_true", help="Report blind timing repeatability and exit")
    args = parser.parse_args(argv)
    if args.pilot:
        print(json.dumps(labels.pilot(), indent=2))
        return
    if args.total is not None:
        if not args.path or not args.path.name.endswith(".tracking.jsonl") or not args.session:
            parser.error("--total requires a tracking log and --session")
        try:
            print("Sealed", log_total(args, args.path.resolve())["seal"])
        except (OSError, ValueError, KeyError) as exc:
            parser.error(str(exc))
        return
    cv.namedWindow(TITLE, cv.WINDOW_NORMAL | cv.WINDOW_KEEPRATIO)
    cv.resizeWindow(TITLE, 1152, 662)
    try:
        path = (args.path or select_path()).resolve()
        if path.name.endswith(".tracking.jsonl"):
            saved = log_total(args, path)
            choose("Sealed guided total    " + saved["seal"][:16], ["Finish"])
        else:
            with open_media(path) as media:
                run(args, media)
    except Cancel:
        return
    except (OSError, ValueError, KeyError, BadZipFile, cv.error) as exc:
        print("Review failed", exc, flush=True)
        try:
            choose("Cannot review this source", [str(exc)])
        except Cancel:
            pass
        raise SystemExit(1)
    finally:
        cv.destroyAllWindows()


if __name__ == "__main__":
    main()
