"""One short clip at a time for practice or a guided scoring comparison."""
from bisect import bisect_left
from contextlib import ExitStack
from dataclasses import dataclass
from datetime import datetime
from functools import lru_cache
import json
import os
from pathlib import Path
import subprocess
import time
from zipfile import BadZipFile, ZipFile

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

    def assignment(self, records, pilot_passed, media=None, *, purpose="train", include_pending=False):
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
        if _consumed(session):
            return None
        if purpose != "train":
            # Never repurpose a labelled source, a related capture, or a
            # manually assigned session, even if a file has been renamed.
            if not self.clock or not pilot_passed or previous or sessions:
                return None
            if any(r.get("session") == session for r in records):
                return None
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
                or not include_pending and time.time_ns() // 1_000_000 < first["savedAt"] + REPEAT_AFTER_MS):
            return None
        if media is not None and (
                first["sourceId"] != media.source or first["videoSha256"] != media.video_hash
                or first["clockSha256"] != media.clock_hash):
            return None
        return session, first


@lru_cache(maxsize=1)
def _training_classes(inputs):
    """Cache two flags, never images or predictions. Invalidate on a new seal or file change."""
    import scoring
    import train
    seals = {seal for seal, _ in inputs}
    usable = [r for r in labels.history() if r["seal"] in seals]
    return frozenset(outcome for _, _, trace, windows in train.load(usable, skip_ineligible=True)
                     for _, outcome in scoring.examples(trace, windows))


def _consumed(session):
    if not (storage.ROOT / "used-tests").exists():
        return False
    import train
    return train.used(session).exists()


class _Plan:
    """Derive the next task from sealed answers. No separate wizard state."""
    def __init__(self, records, *, new_clip=False, prior_sources=None):
        reviews = [r for r in records if r["action"] == "seal" and r.get("team")
                   and Path(r["path"]).name != "burst.json"]
        videos = [r for r in reviews if Path(r["path"]).is_file() and not _consumed(r["session"])]
        pilot = labels.pilot(videos)
        self.matched = pilot["matched"]
        # A partial archive must pass both with and without missing evidence,
        # matching train.fit. Normally the two sets are identical.
        self.passed = pilot["passed"] and (len(videos) == len(reviews) or labels.pilot(reviews)["passed"])
        self.purpose = "train"
        self.tests = 0
        self.wait_until = None
        self.complete = False
        self.stage = "practice"
        if not self.passed:
            return
        # A timing check alone does not imply there are trainable pass
        # candidates. Ask for more practice before setting any sessions aside.
        latest = {(r["sourceId"], r["passId"]): r for r in videos
                  if r["split"] == "train" and r["passId"] != "2"}
        inputs = tuple((r["seal"], _signature(Path(r["path"]))) for r in latest.values()
                       if any(w["timed"] for w in r["windows"]))
        if _training_classes(inputs) != {0, 1}:
            return
        validation = False
        tests = set()
        for r in videos:
            if r["split"] == "train" or r["passId"] != "1":
                continue
            for w in r["windows"]:
                if w["stratum"] != "random" or not w["timed"] or w["clock"] != "laptop-synced":
                    continue
                if r["split"] == "validation":
                    validation |= bool(w["score"])
                else:
                    self.complete |= len(w["endsMs"]) >= 2
                    if w["score"]:
                        tests.add(r["session"])
        self.tests = len(tests)
        self.stage = self.purpose = "test" if validation else "validation"
        if validation and self.tests >= 2 and self.complete:
            # A fresh recording still deserves a review. After a comparison
            # without a gain, collect new examples before suggesting another fit.
            unchanged = prior_sources is not None and all(
                r["sourceId"] in prior_sources for r in videos if r["split"] != "test"
                and any(w["timed"] for w in r["windows"]))
            if new_clip or unchanged:
                self.stage, self.purpose = "practice", "train"
            else:
                self.stage = "ready"

    def assignment(self, source, records, media=None):
        if self.stage == "ready" or not source.clock:
            return None
        now = time.time_ns() // 1_000_000
        assignment = source.assignment(records, self.passed, media, purpose=self.purpose,
                                       include_pending=True)
        if not assignment:
            return None
        first = assignment[1]
        if first and (due := first["savedAt"] + REPEAT_AFTER_MS) > now:
            self.wait_until = min(self.wait_until or due, due)
            return None
        return assignment

    def summary(self, available):
        if self.stage == "ready":
            title = "Ready to compare"
            detail = "Train on this laptop and keep the live referee unchanged."
        elif self.stage == "validation":
            title = "One comparison clip"
            detail = ("Check a clip from a separate session to compare scoring methods." if available else
                      "Record a separate Team session with the laptop camera.")
        elif self.stage == "test":
            title = "One final check" if self.tests else "Save a clip for the final check"
            if self.tests >= 2 and not self.complete:
                detail = "Use another session with two round endings so a full round can be checked."
            else:
                detail = ("Check a clip from a separate session to set it aside for testing." if available else
                          "Record a new Team session with the laptop camera.")
        elif self.stage == "repeat":
            title = "Watch a clip again"
            detail = "Mark the touches once more to check how closely your timings agree."
        elif self.stage == "wait":
            title = "Take a break"
            when = datetime.fromtimestamp(((self.wait_until + 59999) // 60000) * 60).strftime("%a at %H:%M")
            detail = f"Your next timing check is available {when}."
        elif self.passed:
            title = "A little more practice"
            detail = "Check a clip with both passes and repeat kicks." if available else (
                "Record a Team round with passes and repeat kicks.")
        else:
            title = "Check a short clip" if available else "Record a Team round"
            detail = ("Mark the touches you see in the laptop view." if available else
                      "Use Video only with the laptop camera on, then come back here.")
        return dict(stage=self.stage, title=title, detail=detail, available=available,
                    matched=self.matched, tests=self.tests)


@lru_cache(maxsize=128)
def _can_time(source, signature):
    """Cache only eligibility for an unchanged recording, never frames or predictions."""
    import classifiers
    with ZipFile(source.path) as archive:
        if sum(n.endswith(".mp4") for n in archive.namelist()) != 1:
            return False
        clock = json.loads(archive.read("laptop-frames.json"))
    if not isinstance(clock, list):
        return False
    trace = classifiers.export(source.path)
    if not trace["cleanTeam"] or not trace["parity"] or trace["start"] != source.start:
        return False
    duration = min(len(clock) * 50, int(trace["duration"]))
    lo, hi, _ = labels.strata(duration, int(source.start), CLIP_SECONDS, 1)[0]
    frames = range((lo + 49) // 50, (hi + 49) // 50)
    fresh = sum(clock[i] is not None and abs(source.start + i * 50 - clock[i]) <= 100 for i in frames)
    return bool(frames) and 10 * fresh >= 9 * len(frames)


def progress(path=None):
    """Read-only recommendation for the next scoring step."""
    queue = Queue(path, coach=True)
    return queue.plan.summary(bool(queue.choices()))


class Queue:
    """Keep only titles and metadata until a recording is actually opened."""
    def __init__(self, path=None, *, coach=False, prior_sources=None):
        chosen = Path(path).resolve() if path else None
        self.coach = coach
        paths = {chosen} if coach and chosen else set(storage.RECORDINGS.glob("*.zip"))
        if not coach and (folder := os.environ.get("JONGLAGE_FOOTAGE")):
            paths.update(Path(folder).glob("*.webm"))
        if chosen and not coach:
            paths.add(chosen)
        records = labels.history()
        self._options = dict(new_clip=bool(chosen), prior_sources=prior_sources)
        self.plan = _Plan(records, **self._options) if coach else None
        self.purpose = self.plan.purpose if coach else "train"
        passed = labels.pilot(records)["passed"] if not coach else self.plan.passed
        self._items = []
        self._resources = ExitStack()
        self.active = None
        self.count = 0
        repeating = False
        for path in {p.resolve() for p in paths}:
            try:
                source = Source.read(path)
                if not source:
                    continue
                assignment = (self.plan.assignment(source, records) if coach else
                              source.assignment(records, passed))
                if not assignment or (coach and not _can_time(source, _signature(source.path))):
                    continue
                repeat = assignment[1] is not None
                repeating |= repeat
                date = datetime.fromtimestamp(source.start / 1000).strftime("%d %b %Y   %H:%M:%S")
                kind = "Watch again" if repeat else "Mark touches" if source.clock else "Count points"
                key = (source.path != chosen, not source.clock, not repeat if coach else repeat,
                       -source.start, source.path)
                self._items.append((key, source, f"{date}    {kind}"))
            except (BadZipFile, OSError, ValueError, OverflowError, TypeError, KeyError,
                    subprocess.SubprocessError):
                # An incomplete recording must not prevent opening a healthy one.
                continue
        self._items.sort(key=lambda i: i[0])
        self.notice = None
        if coach:
            if repeating:
                self.plan.stage = "repeat"
            elif not self._items and self.plan.wait_until:
                self.plan.stage = "wait"
            if not self._items:
                self.notice = self.plan.summary(False)["detail"]
                if chosen and self.plan.stage not in ("ready", "wait"):
                    self.notice = "This video isn't suitable for the next check. Try a new Team recording."
        elif chosen and not any(item[1].path == chosen for item in self._items):
            self.notice = ("The selected replay is unavailable for practice. Use an unreviewed "
                           "Team video recorded with the standard rules.")
        self.stage = self.plan.stage if coach else "practice"

    def assignment(self, source, media):
        records = labels.history()
        if not self.coach:
            return source.assignment(records, labels.pilot(records)["passed"], media)
        # A concurrent review or consumed test can change the next task. Never
        # convert a clip already on the screen to a different purpose.
        plan = _Plan(records, **self._options)
        if self.purpose != plan.purpose:
            return None
        return plan.assignment(source, records, media)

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
                assignment = self.assignment(source, media)
                if not assignment:
                    raise ValueError("This video is already reviewed or reserved. Choose another video.")
                if self.coach and not _can_time(source, stamp):
                    raise ValueError("Try a new Team video with a clear laptop view.")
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
        self._items = [] if self.coach else [item for item in self._items if item[1] != source]


class Clip:
    def __init__(self, queue, source, media, session, first):
        self._queue, self._source, self._media = queue, source, media
        self.path = source.path
        self.purpose = queue.purpose
        self.recorded = datetime.fromtimestamp(source.start / 1000).strftime("%d %b %Y at %H:%M")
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
        if queue.coach and not self.timed:
            raise ValueError("Try a new Team video with a clear laptop view.")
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
        assignment = self._queue.assignment(self._source, media)
        if not assignment or assignment[0] != self._session or bool(assignment[1]) != self.repeat:
            raise ValueError("This recording was already reviewed or reserved. Choose another.")
        window = media.align(self._window(total))
        if self.purpose != "train" and not window["timed"]:
            raise ValueError("The camera timing was unclear. Nothing was reserved. Try another clip.")
        stale = not window["timed"] and total is None
        if stale:
            window = self._window(window["score"])
        row = dict(path=str(media.path), sourceId=media.source, session=self._session,
                   split=self.purpose, passId="guided" if media.legacy else "2" if self.repeat else "1",
                   startAt=media.start, videoSha256=media.video_hash, clockSha256=media.clock_hash,
                   sessionStartAt=media.session_start, seed=self._seed, team=media.team,
                   windows=[window], balls=[], quick=True)
        if media.legacy:
            row.update(legacy=True, moviePath=str(media.movie))
        labels.seal(row)
        self._queue.finish(self._source)
        count = window["score"]
        points = f"{count} point" + ("" if count == 1 else "s")
        if self.purpose != "train":
            return f"{points} saved for a separate check on this laptop."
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
