"""Find playable practice recordings without scheduling second reviews."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from dataclasses import dataclass, replace
from datetime import datetime, timezone
from functools import lru_cache
import hashlib
import json
import lzma
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
from zipfile import BadZipFile, ZipFile, ZIP_STORED
import zlib

import cv2 as cv

import annotations
import guided
import review
import storage


@dataclass(frozen=True)
class Video:
    path: Path
    start: float
    duration: int
    session: str
    video_hash: str
    source: str
    reason: str
    timed: bool
    paired: bool


def _browser_start(path):
    # recorder.js names files in UTC. The tracking header uses a relative
    # browser clock and is unsuitable for display or calendar grouping.
    try:
        stamp = datetime.strptime(path.stem[-19:], "%Y-%m-%dT%H-%M-%S")
        return int(stamp.replace(tzinfo=timezone.utc).timestamp() * 1000)
    except ValueError:
        return int(path.stat().st_mtime * 1000)


def _history():
    records = [dict(r) for r in annotations.history()]
    for r in records:
        if r["action"] != "seal":
            continue
        if r.get("recordedAt"):
            r["startAt"] = r["recordedAt"]
        elif r.get("moviePath") and Path(r["moviePath"]).is_file():
            r["startAt"] = _browser_start(Path(r["moviePath"]))
    return records


def _paths(preferred):
    folders = [storage.RECORDINGS]
    folder = os.environ.get("JONGLAGE_FOOTAGE")
    if folder is None:
        try:
            folder = json.loads((storage.ROOT / "footage.json").read_bytes())["folder"]
        except (OSError, KeyError, TypeError, ValueError):
            pass
    if isinstance(folder, str) and folder:
        folders.append(Path(folder))
    paths = {preferred} if preferred else set()
    for root in folders:
        try:
            for path in root.iterdir():
                if path.suffix.lower() in (".webm", ".zip") and path.is_file():
                    paths.add(path.resolve())
        except OSError:
            continue
    return paths


def _moving(cap, duration):
    """Reject blank and frozen footage. Ignore the scoreboard and camera labels."""
    for offset in (0, duration // 3, 2 * duration // 3):
        if offset:
            cap.set(cv.CAP_PROP_POS_MSEC, offset)
        previous = None
        changes = 0
        for i in range(24):
            if not cap.grab():
                break
            if i % 3:
                continue
            ok, frame = cap.retrieve()
            if not ok or frame.shape[:2] != (720, 1280):
                return False
            small = cv.resize(frame[96:], (160, 80), interpolation=cv.INTER_AREA)
            grey = cv.cvtColor(small, cv.COLOR_BGR2GRAY)
            if previous is not None:
                diff = cv.absdiff(previous, grey)
                # Require movement across multiple frames. Ignore global fades.
                moved = cv.countNonZero(cv.threshold(diff, 18, 255, cv.THRESH_BINARY)[1])
                if 20 <= moved < 0.8 * grey.size:
                    changes += 1
                if changes >= 2:
                    return True
            previous = grey
    return False


def _vp8_clock(path):
    """Fast path for the browser recorder's unlaced, visible VP8 frames."""
    result = subprocess.run([
        "ffprobe", "-v", "error", "-protocol_whitelist", "file", "-select_streams", "v:0",
        "-show_entries", "packet=pts_time,dts_time,duration_time,pos,flags:stream=codec_name,width,height",
        "-of", "json", str(path)], stdin=subprocess.DEVNULL, capture_output=True, check=True, timeout=30,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    info = json.loads(result.stdout)
    packets = info["packets"]
    stream = info["streams"][0]
    if (result.stderr or stream["codec_name"] != "vp8" or not packets
            or (stream["width"], stream["height"]) != (1280, 720)):
        return None
    times = []
    with path.open("rb") as f:
        for packet in packets:
            if packet["pts_time"] != packet["dts_time"] or packet["flags"] not in ("K__", "___"):
                return None
            # Matroska block: one-byte track #1, signed timestamp, flags.
            # Require no lacing and VP8 show_frame. Other block layouts and
            # invisible reference frames require the full decoder's frame PTS.
            f.seek(int(packet["pos"]))
            hdr = f.read(14)
            if len(hdr) != 14 or hdr[0] != 0x81 or hdr[3] & 6 or not hdr[4] & 16:
                return None
            key = (hdr[4] & 1) == 0
            if (not times and not key) or key != packet["flags"].startswith("K"):
                return None
            if key and (hdr[7:10] != b"\x9d\x01\x2a" or struct.unpack("<HH", hdr[10:]) != (1280, 720)):
                return None
            ms = round(float(packet["pts_time"]) * 1000)
            if (not times and ms != 0) or (times and ms <= times[-1]):
                return None
            times.append(ms)
    tail = round(float(packets[-1].get("duration_time", 0)) * 1000)
    return times, times[-1] + max(1, tail)


@lru_cache(maxsize=32)
def _clock(path, signature):
    try:
        clock = _vp8_clock(path)
    except (OSError, KeyError, IndexError, ValueError, TypeError, OverflowError, subprocess.SubprocessError):
        clock = None
    if not clock:
        clock = review.LegacyWebM.decoded_clock(path)
    if guided._signature(path) != signature:
        raise ValueError("The recording changed while opening.")
    return clock


def webm_clock(path):
    """Presentation timestamps for navigation, never capture times for scoring."""
    times, duration = _clock(path, guided._signature(path))
    return times.copy(), duration


@contextmanager
def _movie(archive, entry):
    """Read the uncompressed native movie in place with FFmpeg's subfile protocol."""
    if entry.compress_type == ZIP_STORED:
        with Path(archive.filename).open("rb") as f:
            f.seek(entry.header_offset + 26)
            start = entry.header_offset + 30 + sum(struct.unpack("<HH", f.read(4)))
        url = f"subfile,,start,{start},end,{start + entry.file_size},,:{archive.filename}"
        cap = cv.VideoCapture(url, cv.CAP_FFMPEG)
        try:
            if cap.isOpened():
                yield cap
                return
        finally:
            cap.release()
    # Repacked archives and FFmpeg builds without subfile support.
    work = storage.ROOT / "work"
    work.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=work) as directory:
        path = Path(directory) / "review.mp4"
        with archive.open(entry) as src, path.open("xb") as dst:
            shutil.copyfileobj(src, dst, 1024 * 1024)
        cap = cv.VideoCapture(str(path), cv.CAP_FFMPEG)
        try:
            yield cap
        finally:
            cap.release()


def _native(path, meta, stop, laptop):
    with ZipFile(path) as archive:
        movies = [e for e in archive.infolist() if e.filename.endswith(".mp4")]
        clocks = [e for e in archive.infolist() if e.filename == "laptop-frames.json"]
        if (len(movies) != 1 or movies[0].filename[:-4] + ".tracking.jsonl" not in archive.namelist()
                or len(clocks) > 1 or (clocks and clocks[0].file_size > 4 * 1024 * 1024)):
            return None
        with _movie(archive, movies[0]) as cap:
            count = int(cap.get(cv.CAP_PROP_FRAME_COUNT))
            duration = count * 50
            if stop is not None:
                duration = min(duration, math.floor(stop - meta["at"]))
            if duration < 3000 or cap.get(cv.CAP_PROP_FPS) != 20 or not _moving(cap, duration):
                return None
        timed = False
        if clocks:
            clock = json.loads(archive.read(clocks[0]))
            if not isinstance(clock, list) or len(clock) != count or any(
                    t is not None and (type(t) not in (int, float) or not math.isfinite(t)) for t in clock):
                return None
            fresh = sum(t is not None and abs(meta["at"] + 50 * i - t) <= 100 for i, t in enumerate(clock))
            timed = laptop and 10 * fresh >= 9 * count
        with archive.open(movies[0]) as src:
            return duration, hashlib.file_digest(src, "sha256").hexdigest(), timed


def _signature(path):
    files = [path]
    if path.suffix.lower() == ".webm":
        log = path.with_suffix(".tracking.jsonl")
        if log.is_file():
            files.append(log)
    return tuple(guided._signature(p) for p in files)


@lru_cache(maxsize=256)
def _probe(path, signature):
    """Cache only small metadata and hashes. Never cache pixels or assignments."""
    browser = path.suffix.lower() == ".webm"
    log = path.with_suffix(".tracking.jsonl") if browser else path
    paired = log.is_file()
    stop, laptop, tracked = None, False, False
    if paired:
        meta = storage.header(log)
        if meta.get("team") is False or meta.get("model"):
            return None
        if not browser and (meta.get("source") != "Jonglage desktop" or meta.get("team") is not True):
            return None
        for row in storage.rows(log):
            kind = row.get("type")
            if kind == "mode" and not row.get("team"):
                return None
            if kind == "stop":
                stop = row["at"]
            if kind == "camera" and row.get("sourceOrder") == 0:
                laptop = True
            if kind in ("ball", "decision"):
                tracked = True
    if browser:
        times, duration = webm_clock(path)
        if len(times) < 12 or duration < 3000:
            return None
        cap = cv.VideoCapture(str(path), cv.CAP_FFMPEG)
        try:
            if not _moving(cap, duration):
                return None
        finally:
            cap.release()
        start, capture, timed = _browser_start(path), None, False
        digest = storage.source_id(path)
    else:
        start, capture = meta["at"], meta.get("sessionStartAt")
        result = _native(path, meta, stop, laptop)
        if not result:
            return None
        duration, digest, timed = result
    if type(start) not in (int, float) or not math.isfinite(start):
        return None
    datetime.fromtimestamp(start / 1000)
    if capture is not None and (type(capture) not in (int, float) or not math.isfinite(capture)):
        return None
    source = storage.source_id(log) if paired else digest
    if signature != _signature(path):
        return None
    reason = "Clear timing" if timed else "With tracking" if tracked else "Video only"
    return Video(path, start, duration, "", digest, source, reason, timed, paired), capture, tracked


def _available(path, history):
    try:
        if path.suffix.lower() not in (".webm", ".zip") or not path.is_file():
            return None
        result = _probe(path, _signature(path))
        if not result:
            return None
        video, capture, tracked = result
        # Passing True disables all pilot repeats, including a previous quick
        # review under an earlier filename or with a different tracking log.
        source = guided.Source(path, video.start, capture, video.timed)
        assignment = source.assignment(history, True, video)
        if not assignment:
            return None
        return replace(video, session=assignment[0]), tracked
    except (OSError, ValueError, TypeError, OverflowError, AttributeError, IndexError, KeyError,
            BadZipFile, subprocess.SubprocessError, struct.error, cv.error, RuntimeError,
            EOFError, zlib.error, lzma.LZMAError):
        return None


def eligible(video, media=None):
    """Revalidate the selected file and its assignment before display and save."""
    if media is not None and (media.video_hash != video.video_hash or media.source != video.source):
        return False
    current = _available(video.path, _history())
    return bool(current and current[0] == video)


def discover(preferred=None):
    """Prefer well-timed games, then short tracked games. Show each movie once."""
    selected = Path(preferred).resolve() if preferred else None
    history = _history()
    # Start reading large native logs while the other worker probes WebMs.
    paths = sorted(_paths(selected), key=lambda p: p.suffix.lower() != ".zip")
    with ThreadPoolExecutor(max_workers=2) as pool:
        candidates = [item for item in pool.map(lambda p: _available(p, history), paths) if item]

    def rank(item):
        video, tracked = item
        return (not video.timed, not tracked, not video.paired, video.duration, -video.start, video.path)

    seen = set()
    videos = []
    for video, _ in sorted(candidates, key=rank):
        if (storage.ROOT / "dismissed" / (video.video_hash + ".json")).is_file():
            continue
        if video.video_hash not in seen and video.source not in seen:
            seen.update((video.video_hash, video.source))
            videos.append(video)
    videos.sort(key=lambda video: video.path != selected)
    return videos
