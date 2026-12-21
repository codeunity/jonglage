"""Editable replay marks. Only viewer actions can change a score or teach a label."""
from bisect import bisect_left, bisect_right
from collections import Counter, OrderedDict
from contextlib import ExitStack
import json

import cv2 as cv

import annotations
import lesson_prompts
import review
import storage
import video_library


ENDINGS = {"floor": "Ball dropped", "hand": "Hand touch", "other": "Other reset",
           "finish": "Video ended", "skip": "Unclear"}
BOUNDARIES = {"floor", "hand", "other", "skip"}
SCORES = {"point", "repeat", "lift", "none"}
CONTACTS = {"foot", "knee", "head", "body", "face", "groin", "ceiling", "none"}
BALL = {"visible", "hidden"}
RESETS = BOUNDARIES | {"still"}
GROUPS = (SCORES, CONTACTS, BALL, RESETS)


def draft(video):
    return storage.ROOT / "in-progress" / (video.video_hash + ".json")


def _stamp(path):
    stat = path.stat()
    return (stat.st_size, stat.st_mtime_ns, stat.st_ino)


def _kind(action, cue):
    proposed = cue["kind"] if cue else None
    if action in BALL:
        return "ball"
    if action in RESETS:
        return "upper" if action == "hand" and proposed == "upper" else "reset"
    if (proposed == "upper" and action in ("face", "head", "none")
            or proposed == "face" and action in ("face", "head", "body", "none")
            or proposed == "groin" and action in ("groin", "knee", "foot", "body", "none")
            or proposed == "body" and action == "none"):
        return proposed
    if action in SCORES:
        return "touch"
    return "upper" if action == "ceiling" else "body"


def _order(mark):
    # A point and a drop may share a frame. The drop closes that round last.
    return mark["ms"], mark["action"] in BOUNDARIES, mark["id"]


def _empty():
    return dict(score=0, taps=[], edited=False)


class Lesson:
    @classmethod
    def open(cls, video):
        with ExitStack() as stack:
            before = _stamp(video.path)
            media = stack.enter_context(review.open_media(video.path))
            if before != _stamp(video.path) or not video_library.eligible(video, media):
                raise ValueError("This video changed or was already reviewed.")
            lesson = cls(video, media)
            lesson.resources = stack.pop_all()
            return lesson

    def __init__(self, video, media):
        self.video, self.media = video, media
        self.resources = ExitStack()
        self.stamps = {p: _stamp(p) for p in (video.path, media.path)}
        self.contexts = {}
        self.points, self.hints, self.prompts = lesson_prompts.select(media, contexts=self.contexts)
        self._recent = OrderedDict()
        self.watched = []
        self.index = 0
        self.marks = []
        self._next_id = 1
        self.reached_end = False
        self.done = False
        self.motion = []
        self._prev = None
        self._undo = []
        self._saved_at = -1
        data = {}
        if draft(video).is_file():
            data = json.loads(draft(video).read_bytes())
            if (data.get("version") not in (1, 2) or data["source"] != media.source or
                    data["clock"] != media.clock_hash or data["duration"] != media.duration or
                    not 0 <= data["index"] < len(media.times)):
                raise ValueError("This draft belongs to a different recording.")
            self.index, self.done = data["index"], data["done"]
            self.motion = data["motion"]
            self.watched = data.get("watched", [])
            self.reached_end = self.last or self.done or data.get("reachedEnd", False)
            if data["version"] == 1:
                self._migrate(data)
            else:
                self.marks = data["marks"]
                self._next_id = data["nextId"]
                self._undo = data["undo"]
        self._rebuild()
        if self.done:
            # Summary corrections are deliberately untimed. Preserve them on Resume.
            self.rounds = data["rounds"]

    def _migrate(self, data):
        # Old drafts held taps, untimed score edits and explicit answers separately.
        # A question that was still open has no answer to import.
        rows = list(data["rounds"])
        if not self.done:
            rows.append(dict(data["current"], end=self.ms + 1, ending=None))
        ends = {a["boundary"]: a for a in data["answers"] if "boundary" in a}
        for i, row in enumerate(rows):
            ms = row["end"] - 1
            for t in row["taps"]:
                self.marks.append(self._mark(t, "point"))
            added = sum(a["answer"] == "new" and a["round"] == i for a in data["answers"])
            delta = row["score"] - len(row["taps"]) - added
            if delta or (row["edited"] and not added):
                self.marks.append(self._mark(ms, "adjust", delta=delta))
            if row["ending"] in BOUNDARIES:
                self.marks.append(self._mark(ms, row["ending"], label=ends.get(row["end"]),
                                             suggested=row.get("suggested", False)))
        for a in data["answers"]:
            if "boundary" not in a:
                action = "point" if a["answer"] == "new" else a["answer"]
                self.marks.append(self._mark(a["ms"], action, label=a, untimed=True))
        self.marks.sort(key=_order)
        for i, item in enumerate(self.marks, 1):
            item["id"] = i

    @property
    def ms(self):
        return self.media.times[self.index]

    @property
    def display_index(self):
        return self.index

    @property
    def display_ms(self):
        return self.ms

    @property
    def round_index(self):
        return bisect_right(self._ends, self.ms)

    @property
    def current(self):
        i = self.round_index
        return self.rounds[i] if i < len(self.rounds) else self._tail

    @property
    def start(self):
        return self.rounds[self.round_index - 1]["end"] if self.round_index else 0

    @property
    def last(self):
        return self.index == len(self.media.times) - 1

    def close(self):
        self._recent.clear()
        self.resources.close()

    @property
    def checkpoint_due(self):
        return abs(self.ms - self._saved_at) >= 5000

    @property
    def can_undo(self):
        return not self.done and bool(self._undo or self.marks)

    def checkpoint(self):
        storage.save(draft(self.video), dict(
            version=2, source=self.media.source, clock=self.media.clock_hash,
            duration=self.media.duration, index=self.index, reachedEnd=self.reached_end,
            marks=self.marks, nextId=self._next_id, rounds=self.rounds if self.done else [],
            done=self.done, undo=self._undo, watched=self.watched, motion=self.motion))
        self._saved_at = self.ms

    def index_at(self, ms):
        times = self.media.times
        i = min(bisect_left(times, ms), len(times) - 1)
        return i - 1 if i and ms - times[i-1] < times[i] - ms else i

    def _visit(self):
        # Half-open frame ranges. Watching a skipped section later closes
        # its gap. The position at Finish need not be the last frame.
        self.reached_end |= self.last
        if not self.watched:
            return  # Continuous playback until the first seek.
        lo, hi = self.index, self.index + 1
        i = bisect_left(self.watched, lo, key=lambda span: span[1])
        j = i
        while j < len(self.watched) and self.watched[j][0] <= hi:
            lo, hi = min(lo, self.watched[j][0]), max(hi, self.watched[j][1])
            j += 1
        self.watched[i:j] = [[lo, hi]]

    def covered(self, start, end):
        first = bisect_left(self.media.times, start)
        stop = bisect_left(self.media.times, end)
        return not self.watched or any(lo <= first and stop <= hi for lo, hi in self.watched)

    def seek(self, target):
        if self.done:
            return
        target = max(0, min(target, len(self.media.times) - 1))
        if target == self.index:
            return
        if not self.watched:
            self.watched = [[0, self.index + 1]]
        if target != self.index + 1:
            self._prev = None  # A jump is not ball movement.
        self.index = target
        self._visit()

    def cached(self, target):
        return target in self._recent

    def read_frame(self, target):
        # Reopening an older WebM for a small step back can require decoding
        # from the start. Cache only masked frames, bounded to ~64 MiB in RAM.
        if target not in self._recent:
            self._recent[target] = self.media.frame(target)
            if len(self._recent) > 24:
                self._recent.popitem(last=False)
        self._recent.move_to_end(target)
        return self._recent[target]

    def frame(self):
        image = self.read_frame(self.index)
        # Rewatching can fill an earlier gap. Never measure a jump or give
        # repeatedly watched sections extra weight in the motion estimate.
        if self._prev is None or self.ms >= self._prev[0] + 190:
            tiny = cv.resize(image[64:], (64, 36), interpolation=cv.INTER_AREA)
            gray = cv.cvtColor(tiny, cv.COLOR_BGR2GRAY)
            if self._prev is not None:
                i = bisect_left(self.motion, self.ms - 189, key=lambda sample: sample[0])
                if i == len(self.motion) or self.motion[i][0] > self.ms + 189:
                    value = float(cv.absdiff(self._prev[1], gray).mean())
                    self.motion.insert(i, [self.ms, value])
            elif self.ms == 0 and not self.motion:
                self.motion.append([0, 0.])
            self._prev = self.ms, gray
        return image

    def advance(self):
        if not self.last and not self.done:
            self.index += 1
            self._visit()

    def suggested(self, cue):
        """Suggestions are optional. Passing one never produces a label."""
        kind = cue["kind"]
        # A point says nothing about the body part, and vice versa.
        if kind == "ball":
            group = BALL
        elif kind == "reset":
            group = RESETS
        elif kind == "touch":
            group = SCORES | {"hand"}
        else:
            group = CONTACTS | {"hand"}
        tolerance = 850 if kind == "reset" else 550
        return not any(m["action"] in group and abs(m["ms"] - cue["ms"]) <= tolerance
                       for m in self.marks)

    def _mark(self, ms, action, **data):
        item = dict(ms=ms, action=action, id=self._next_id, **data)
        self._next_id += 1
        return item

    def _rebuild(self):
        """Repartition immutable marks by time after each edit, including on rewind."""
        self.rounds, self._ends, self.answers = [], [], []
        row, start = _empty(), 0
        for item in self.marks:
            action, ms = item["action"], item["ms"]
            # A legacy answer's evidence could precede the button press by
            # several frames. A new boundary may separate the two.
            if item.get("label") and item["label"]["ms"] >= start:
                label = dict(item["label"], round=len(self.rounds))
                if action in BOUNDARIES:
                    label["boundary"] = ms + 1
                self.answers.append(label)
            if action == "point":
                row["score"] += 1
                if item.get("untimed"):
                    row["edited"] = True
                else:
                    row["taps"].append(ms)
                    if item.get("suggested"):
                        row["edited"] = True
            elif action == "adjust":
                row["score"] += item["delta"]
                row["edited"] = True
            elif action in BOUNDARIES:
                row.update(start=start, end=ms + 1, ending=action, score=max(0, row["score"]),
                           suggested=item.get("suggested", False))
                self.rounds.append(row)
                self._ends.append(ms)
                row, start = _empty(), ms + 1
        row["score"] = max(0, row["score"])
        self._tail = row

    def _replace(self, added, removed):
        # Keep only the differences for Undo, including across saved drafts.
        self._undo.append([added["id"] if added else None, removed])
        self._undo = self._undo[-60:]
        if removed:
            ids = {m["id"] for m in removed}
            self.marks = [m for m in self.marks if m["id"] not in ids]
        if added:
            self.marks.append(added)
            self.marks.sort(key=_order)
        self._rebuild()
        return True

    def mark(self, action, *, ms=None, cue=None, **metadata):
        """Record an explicit action at a frame, independently of playback state."""
        if action == "new":
            action = "point"
        if self.done or not any(action in group for group in GROUPS):
            return False
        if ms is None:
            ms = self.ms
        if type(ms) is not int or not 0 <= ms < self.media.duration:
            return False
        # Choices in the same group replace each other at the exact same
        # instant. A body part, point and round ending remain independent.
        conflicts = set().union(*(group for group in GROUPS if action in group))
        replaced = [m for m in self.marks if m["ms"] == ms and m["action"] in conflicts]
        if action != "visible" and any(m["action"] == action for m in replaced):
            return False
        if cue and (self.index_at(cue["ms"]) != self.index_at(ms) or abs(cue["ms"] - ms) > 125):
            cue = None
        label = None
        if action != "skip":
            # Never rebind a ball click to the frame of a nearby suggestion.
            source = cue if cue else lesson_prompts.measure(self.contexts, ms)
            features = source.get("features", [])
            if action != "point" or features:
                label = dict(kind=_kind(action, cue), ms=ms, features=features,
                             answer="new" if action == "point" else action, manual=True)
                if source.get("reactionFeatures"):
                    label["reactionFeatures"] = source["reactionFeatures"]
                if action == "visible":
                    label.update({k: metadata[k] for k in ("x", "y", "sample") if k in metadata})
        return self._replace(self._mark(ms, action, label=label, suggested=bool(cue)), replaced)

    def point(self):
        return self.mark("point")

    def end(self, kind):
        return kind in BOUNDARIES and self.mark(kind)

    def correct(self, score):
        delta = score - self.current["score"]
        if self.done or not delta or score < 0 or self.ms < self.start:
            return False
        return self._replace(self._mark(self.ms, "adjust", delta=delta), [])

    def remove(self, mark_id):
        removed = [m for m in self.marks if m["id"] == mark_id]
        if self.done or not removed:
            return False
        return self._replace(None, removed)

    def undo(self):
        if not self.can_undo:
            return False
        if self._undo:
            added, removed = self._undo.pop()
            self.marks = [m for m in self.marks if m["id"] != added] + removed
            self.marks.sort(key=_order)
        else:
            latest = max(m["id"] for m in self.marks)
            self.marks = [m for m in self.marks if m["id"] != latest]
        self._rebuild()
        return True

    def finish(self):
        if self.done or not (self.last or self.reached_end):
            return
        self.reached_end = True
        # No phantom zero round after a drop on the last frame.
        start = self.rounds[-1]["end"] if self.rounds else 0
        if self._tail["score"] and start < self.media.duration:
            self.rounds.append(dict(self._tail, start=start, end=self.media.duration,
                                    suggested=False, ending="finish"))
        self.done = True

    def _window(self, row):
        start, end, kind = row["start"], row["end"], row["ending"]
        taps = row["taps"]
        reviewed = kind != "skip" and self.covered(start, end)
        ends = [end - 1] if kind in ("floor", "hand", "other") else []
        events = [dict(ms=end - 1, kind=kind, player="")] if kind in ("floor", "hand") else []
        w = annotations.window(start, end, "guided", events, ends,
                               total=row["score"], reviewed=reviewed)
        # Browser video PTS, manually changed totals and stale camera tiles
        # never become training examples with precise contact times.
        if (self.video.timed and self.media.clock is not None and not row["edited"]
                and reviewed and len(set(taps)) == len(taps) == row["score"]
                and not set(taps).intersection(ends) and all(start <= t < end for t in taps)):
            # Use real frame timestamps without inventing identities for players.
            # Confirming a suggested end is a category label. The original
            # referee's timing is not human evidence of the contact frame.
            exact = [] if row["suggested"] else events
            marks = [dict(ms=t, kind="point", player="") for t in taps] + exact
            mapped = self.media.align(dict(w, events=marks, endsMs=[] if row["suggested"] else ends,
                                           touchesMs=taps, timed=True,
                                           totalOnly=None, clock="laptop-preview"))
            if mapped["timed"]:
                mapped["events"] = [e for e in mapped["events"] if e["kind"] != "point"]
                mapped["previewEvents"] = exact
                w = mapped
        return dict(w, pointTapsMs=taps, ending=kind, complete=reviewed and kind != "finish",
                    skipped=kind == "skip", edited=row["edited"], prompted=row["suggested"])

    def seal(self):
        if not self.done:
            raise ValueError("Finish watching before saving.")
        media, video = self.media, self.video
        if (any(_stamp(p) != before for p, before in self.stamps.items())
                or not video_library.eligible(video, media)):
            raise ValueError("This recording changed or has already been saved.")
        windows = [self._window(r) for r in self.rounds]
        useful = [w for w in windows if w["scored"]]
        # Reflect edits made in the summary, including skipping a round
        # after answering a question. Never teach the discarded answer.
        # A lower corrected total tells us at least one +1 was mistaken, but
        # not which one. Retain the total without teaching ambiguous positives.
        points = Counter(bisect_left(self._ends, m["ms"]) for m in self.marks if m["action"] == "point")
        answers = []
        for a in self.answers:
            if a["round"] < len(self.rounds):
                r = self.rounds[a["round"]]
                if r["ending"] == "skip":
                    continue
                if a["answer"] == "new" and r["score"] < points[a["round"]]:
                    continue
                if "boundary" in a:
                    if a["kind"] != "reset" and r["ending"] != a["answer"]:
                        continue
                    a = dict(a, answer=r["ending"])
            answers.append(a)
        self.answers = answers
        if useful or answers:
            row = dict(sourceId=media.source, videoSha256=media.video_hash, path=str(media.path),
                       clockSha256=media.clock_hash, startAt=media.start, recordedAt=video.start,
                       sessionStartAt=media.session_start, session=video.session, team=media.team,
                       split="train", passId="guided", windows=windows, balls=[], onePass=True,
                       motion=self.motion, answers=answers, answerFeatures=list(lesson_prompts.FEATURES),
                       reactionFeatures=list(lesson_prompts.REACTION_FEATURES))
            if media.legacy:
                row.update(legacy=True, moviePath=str(media.movie))
            annotations.seal(row)
        else:
            storage.save(storage.ROOT / "dismissed" / (video.video_hash + ".json"),
                         dict(version=1, reason="no-clear-rounds"), exclusive=True)
        try:
            draft(video).unlink(missing_ok=True)
        except OSError:
            pass  # A completed seal takes precedence over a stale draft.
        return useful

    def comparison(self, windows):
        """Show the comparison only after saving, and only on reviewed intervals."""
        if not self.video.paired or not windows:
            return ""
        same = sum(w["score"] == sum(w["fromMs"] <= t < w["toMs"] for t in self.points)
                   for w in windows)
        return f"The recorded count matched yours in {same} of {len(windows)} rounds."
