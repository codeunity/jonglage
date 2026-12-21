"""Short, independent training clips for the point-and-click reviewer."""
from bisect import bisect_left
from contextlib import ExitStack
from dataclasses import dataclass
from datetime import datetime
import os
from pathlib import Path
import time
from zipfile import BadZipFile

import cv2 as cv

import annotations as labels
import review
import storage


CLIP_SECONDS = 20
REPEAT_AFTER_MS = 6 * 60 * 60 * 1000


def _day(ms):
    return datetime.fromtimestamp(ms / 1000).strftime("%Y%m%d")


def _signature(path):
    stat = path.stat()
    return stat.st_dev, stat.st_ino, stat.st_mtime_ns, stat.st_size


@dataclass(frozen=True)
class Source:
    path: Path
    start: float
    capture: int | None
    clock: bool

    @classmethod
    def read(cls, path):
        if path.suffix.lower() == ".webm":
            log = path.with_suffix(".tracking.jsonl")
            meta = storage.header(log) if log.is_file() else {}
            if meta.get("team") is False:
                return None
            return cls(path, meta.get("at") or path.stat().st_mtime * 1000, None, False)
        if path.suffix.lower() != ".zip":
            return None
        meta = storage.header(path)
        if (meta.get("source") != "Jonglage desktop" or meta.get("team") is not True
                or meta.get("model")):
            return None
        return cls(path, meta["at"], meta.get("sessionStartAt"),
                   review.review_type(path) == "Team ZIP / scoring")

    def assignment(self, records, pilot_passed, media=None):
        """Check cheap metadata during listing and exact hashes before showing frames."""
        revealed = {r["sourceId"] for r in records if r["action"] == "reveal"}
        sessions = set()
        previous = []
        for r in records:
            if r["action"] != "seal":
                continue
            same = Path(r.get("moviePath", r["path"])) == self.path
            if media is not None:
                # This also handles a renamed ZIP or identical movie with another log.
                if r.get("videoSha256") == media.video_hash and r["sourceId"] != media.source:
                    return None
                same = same or r["sourceId"] == media.source
            if same:
                previous.append(r)
            # Older files have no capture ID. Keep their entire day together,
            # including any earlier reviews already assigned by hand.
            if self.capture is not None and r.get("sessionStartAt") is not None:
                related = self.capture == r["sessionStartAt"]
            else:
                related = r["startAt"] and _day(self.start) == _day(r["startAt"])
            if same or related:
                sessions.add(r["session"])
        if len(sessions) > 1:
            return None
        default = f"play-{self.capture}" if self.capture is not None else f"day-{_day(self.start)}"
        session = next(iter(sessions), default)
        if any(r["action"] == "seal" and r["session"] == session and
               (r["split"] != "train" or r["sourceId"] in revealed) for r in records):
            return None
        if not previous:
            return session, None
        first = previous[0]
        # Never reopen an expert's review or reveal annotations. A repeat is
        # offered once, on exactly the original sample, after a cooling-off period.
        if (pilot_passed or len(previous) != 1 or not first.get("quick")
                or first["passId"] != "1" or not first["windows"][0]["timed"]
                or time.time_ns() // 1_000_000 < first["savedAt"] + REPEAT_AFTER_MS):
            return None
        if media is not None and (
                first["sourceId"] != media.source or first["videoSha256"] != media.video_hash
                or first["clockSha256"] != media.clock_hash):
            return None
        return session, first


class Queue:
    """Keep only titles and metadata until a recording is actually opened."""
    def __init__(self, path=None):
        chosen = Path(path).resolve() if path else None
        paths = set(storage.RECORDINGS.glob("*.zip"))
        if folder := os.environ.get("JONGLAGE_FOOTAGE"):
            paths.update(Path(folder).glob("*.webm"))
        if chosen:
            paths.add(chosen)
        records = labels.history()
        passed = labels.pilot(records)["passed"]
        self._items = []
        self._resources = ExitStack()
        self.active = None
        self.count = 0
        for path in {p.resolve() for p in paths}:
            try:
                source = Source.read(path)
                if not source or not (assignment := source.assignment(records, passed)):
                    continue
                repeat = assignment[1] is not None
                date = datetime.fromtimestamp(source.start / 1000).strftime("%d %b %Y   %H:%M:%S")
                kind = "Watch again" if repeat else "Mark touches" if source.clock else "Count points"
                key = (source.path != chosen, not source.clock, repeat, -source.start, source.path)
                self._items.append((key, source, f"{date}    {kind}"))
            except (BadZipFile, OSError, ValueError, OverflowError, TypeError, KeyError):
                # An incomplete recording must not prevent opening a healthy one.
                continue
        self._items.sort(key=lambda i: i[0])
        self.notice = None
        if chosen and not any(item[1].path == chosen for item in self._items):
            self.notice = ("The selected replay is unavailable for practice. Use an unreviewed "
                           "Team video recorded with the standard rules.")

    def choices(self):
        return [label for _, _, label in self._items]

    def close(self):
        self.active = None
        self._resources.close()

    def open(self, index=0):
        self.close()
        if not 0 <= index < len(self._items):
            raise ValueError("Record a Team video first, then come back here.")
        source = self._items[index][1]
        with ExitStack() as stack:
            try:
                stamp = _signature(source.path)
                if Source.read(source.path) != source:
                    raise ValueError("This video changed. Open the reviewer again.")
                media = stack.enter_context(review.open_media(source.path))
                if _signature(source.path) != stamp:
                    raise ValueError("This video changed while opening. Try again.")
                if not media.legacy and not media.team:
                    raise ValueError("Choose a video recorded entirely in Team mode.")
                records = labels.history()
                assignment = source.assignment(records, labels.pilot(records)["passed"], media)
                if not assignment:
                    raise ValueError("This video is already reviewed or reserved. Choose another video.")
                self.active = Clip(self, source, media, *assignment)
            except (BadZipFile, cv.error, KeyError, TypeError) as error:
                raise ValueError("Could not read this recording. Try another video.") from error
            self._resources = stack.pop_all()
            return self.active

    def skip(self, index=0):
        self.close()
        if self._items:
            self._items.append(self._items.pop(index))

    def finish(self, source):
        self.close()
        self.count += 1
        self._items = [item for item in self._items if item[1] != source]


class Clip:
    def __init__(self, queue, source, media, session, first):
        self._queue, self._source, self._media = queue, source, media
        self.path = source.path
        self._session = session
        self.repeat = first is not None
        # Seed from the start clock alone. Reopening or skipping cannot
        # change the sample, and no tracking or scoring decision selects it.
        self._seed = first["seed"] if first else int(source.start)
        start, end, _ = (labels.intervals(first) if first else
                         labels.strata(media.duration, self._seed, CLIP_SECONDS, 1))[0]
        self._start, self._end = start, end
        self._offset = bisect_left(media.times, start)
        stop = bisect_left(media.times, end)
        if self._offset == stop:
            raise ValueError("No frames in this part of the recording. Try another video.")
        self._base = media.times[self._offset]
        self.times = [ms - self._base for ms in media.times[self._offset:stop]]
        self.timed = False
        if media.laptop and media.clock is not None:
            fresh = sum(1 for i in range(self._offset, stop)
                        if (age := media.age(i)) is not None and abs(age) <= 100)
            self.timed = 10 * fresh >= 9 * len(self.times)
        self._marks = {}
        self._undo = []
        self._stats = {p: _signature(p) for p in {self.path, media.path}}

    def frame(self, i):
        if self._queue.active is not self or not 0 <= i < len(self.times):
            raise ValueError("Choose an available frame.")
        return self._media.frame(self._offset + i)

    def mark(self, i, kind, player=None):
        if not self.timed or not 0 <= i < len(self.times):
            raise ValueError("This clip accepts a total only.")
        if kind not in ("legal", "lift", "floor", "hand"):
            raise ValueError("Choose a contact or the end of the round.")
        if kind == "legal" and (len(str(player)) != 1 or str(player) not in "123456789"):
            raise ValueError("Choose a player.")
        ms = self.times[i] + self._base
        self._undo.append((ms, self._marks.get(ms)))
        self._marks[ms] = dict(ms=ms, kind=kind, player=str(player) if kind == "legal" else "")

    def undo(self):
        if not self._undo:
            return False
        ms, previous = self._undo.pop()
        if previous is None:
            del self._marks[ms]
        else:
            self._marks[ms] = previous
        return True

    def _window(self, total=None):
        if total is not None:
            return labels.window(self._start, self._end,
                                 "guided" if self._media.legacy else "random", [], [], total=total)
        ends = [t for t, e in self._marks.items() if e["kind"] in ("floor", "hand")]
        return labels.window(self._start, self._end, "random", self._marks.values(), ends,
                             clock="laptop-preview")

    @property
    def events(self):
        return [dict(e, ms=e["ms"] - self._base) for e in self._window()["events"]]

    @property
    def score(self):
        return self._window()["score"]

    def save(self, total=None):
        if self._queue.active is not self:
            raise ValueError("Choose another clip to continue.")
        if not self.timed and total is None:
            raise ValueError("Enter the number of points in this clip.")
        media = self._media
        if (any(_signature(p) != stat for p, stat in self._stats.items())
                or storage.source_id(media.path) != media.source
                or (media.legacy and media.movie != media.path and storage.source_id(media.movie) != media.video_hash)):
            raise ValueError("The recording changed. Open the video again.")
        records = labels.history()
        assignment = self._source.assignment(records, labels.pilot(records)["passed"], media)
        if not assignment or assignment[0] != self._session or bool(assignment[1]) != self.repeat:
            raise ValueError("This recording was already reviewed or reserved. Choose another.")
        window = media.align(self._window(total))
        stale = not window["timed"] and total is None
        if stale:
            window = self._window(window["score"])
        row = dict(path=str(media.path), sourceId=media.source, session=self._session,
                   split="train", passId="guided" if media.legacy else "2" if self.repeat else "1",
                   startAt=media.start, videoSha256=media.video_hash, clockSha256=media.clock_hash,
                   sessionStartAt=media.session_start, seed=self._seed, team=media.team,
                   windows=[window], balls=[], quick=True)
        if media.legacy:
            row.update(legacy=True, moviePath=str(media.movie))
        labels.seal(row)
        self._queue.finish(self._source)
        count = window["score"]
        points = f"{count} point" + ("" if count == 1 else "s")
        if stale:
            return f"{points} saved. The camera timing was unclear, so only the total was kept."
        details = "with touch times" if window["timed"] else "as a total"
        return f"{points} saved {details} on this laptop."


def main(args):
    import guided_ui
    queue = Queue(args[0] if args else None)
    try:
        return guided_ui.run(queue)
    finally:
        queue.close()
