"""A whole recording, with a resumable count and an explicit end for each round."""
from bisect import bisect_left
from collections import OrderedDict
from contextlib import ExitStack
from copy import deepcopy
import json

import cv2 as cv

import annotations
import lesson_prompts
import review
import storage
import video_library


ENDINGS = {"floor": "Ball dropped", "hand": "Hand touch", "other": "Other reset",
           "finish": "Video ended", "skip": "Unclear"}
REACTIONS = ("face", "groin")
CONTACTS = ("body", "upper", *REACTIONS)


def draft(video):
    return storage.ROOT / "in-progress" / (video.video_hash + ".json")


def _stamp(path):
    stat = path.stat()
    return (stat.st_size, stat.st_mtime_ns, stat.st_ino)


def _due(cue):
    # Show the actual frame for a ball click. Allow time to see the outcome
    # of a touch, and time for a player to mark a drop without interruption.
    return cue["ms"] + {"ball": 0, "reset": 850, "face": 150, "groin": 150}.get(cue["kind"], 360)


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
        self.points, self.hints, prompts = lesson_prompts.select(media, contexts=self.contexts)
        self.prompts = sorted(prompts, key=_due)
        self._frames = {c["ms"]: min(bisect_left(media.times, c["ms"]), len(media.times) - 1)
                        for c in prompts}
        self._recent = OrderedDict()
        self.preview = None
        self.watched = []
        self.answers = []
        self.rounds = []
        self.current = _empty()
        self.index = 0
        self.seen = -1
        self.prompt = None
        self.done = False
        self.motion = []
        self._prev = None
        self._undo = []
        self._saved_at = -1
        if draft(video).is_file():
            data = json.loads(draft(video).read_bytes())
            if (data.get("version") != 1 or data["source"] != media.source or
                    data["clock"] != media.clock_hash or data["duration"] != media.duration or
                    not 0 <= data["index"] < len(media.times)):
                raise ValueError("This draft belongs to a different recording.")
            self.current = data["current"]
            self.rounds = data["rounds"]
            self.index, self.seen = data["index"], data["seen"]
            self.prompt, self.done = data["prompt"], data["done"]
            self.motion = data["motion"]
            self.answers = data["answers"]
            self._undo = data.get("undo", [])[-1:]
            self.watched = data.get("watched", [])

    @property
    def ms(self):
        return self.media.times[self.index]

    @property
    def anchor(self):
        if self.prompt and not self.prompt.get("manual"):
            return self._frames.get(self.prompt["ms"], self.index)
        return self.index

    @property
    def display_index(self):
        return self.anchor if self.preview is None else self.preview

    @property
    def display_ms(self):
        return self.media.times[self.display_index]

    @property
    def start(self):
        return self.rounds[-1]["end"] if self.rounds else 0

    @property
    def last(self):
        return self.index == len(self.media.times) - 1

    def close(self):
        self._recent.clear()
        self.resources.close()

    @property
    def checkpoint_due(self):
        return self.ms - self._saved_at >= 5000

    @property
    def can_undo(self):
        return bool(self.rounds or self.current["score"] or self._undo)

    def checkpoint(self):
        storage.save(draft(self.video), dict(
            version=1, source=self.media.source, clock=self.media.clock_hash,
            duration=self.media.duration, index=self.index, seen=self.seen, prompt=self.prompt,
            current=self.current, rounds=self.rounds, motion=self.motion, answers=self.answers,
            done=self.done, undo=self._undo[-1:], watched=self.watched))
        self._saved_at = self.ms

    def index_at(self, ms):
        times = self.media.times
        i = min(bisect_left(times, ms), len(times) - 1)
        return i - 1 if i and ms - times[i-1] < times[i] - ms else i

    def _visit(self):
        # Half-open frame ranges. Watching a skipped section later closes
        # its gap. A preview around a question never certifies new footage.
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

    def _before_mark(self, target):
        # Never insert a new round boundary ahead of an existing answer.
        last = max(self.start - 1, self.current["taps"][-1] if self.current["taps"] else -1,
                   self.answers[-1]["ms"] if self.answers else -1)
        return self.media.times[target] <= last

    def seek(self, target):
        if self.done:
            return
        target = max(0, min(target, len(self.media.times) - 1))
        self.preview = None
        if target == self.anchor:
            return
        if self.prompt or (target < self.index and self._before_mark(target)):
            self.preview = target
            return
        if not self.watched:
            self.watched = [[0, self.index + 1]]
        if abs(target - self.index) > 1:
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
        image = self.read_frame(self.display_index)
        if self.prompt or self.preview is not None:
            return image
        # Keep a motion measurement, never a copy of the picture. Sampling in
        # presentation time keeps a change of playback speed out of the model.
        if not self.motion or self.ms >= self.motion[-1][0] + 190:
            tiny = cv.resize(image[64:], (64, 36), interpolation=cv.INTER_AREA)
            gray = cv.cvtColor(tiny, cv.COLOR_BGR2GRAY)
            if self._prev is not None:
                self.motion.append([self.ms, float(cv.absdiff(self._prev, gray).mean())])
            elif not self.motion:
                self.motion.append([self.ms, 0.])
            self._prev = gray
        return image

    def _counted(self, ms):
        return any(abs(t - ms) <= 550 for t in self.current["taps"]) or self._answered(ms, ("new",))

    def _answered(self, ms, values):
        return any(a["round"] == len(self.rounds) and a["answer"] in values
                   and abs(a["ms"] - ms) <= 550 for a in self.answers)

    def _marked(self, ms):
        return self._answered(ms, REACTIONS)

    def mark_hit(self):
        if self.prompt or self.done or self.ms < self.start:
            return
        # Keep the frame the viewer clicked. Nearby measurements are optional,
        # especially on old recordings with no paired tracking data.
        context = lesson_prompts.nearby(self.contexts, self.ms)
        if not context or context["ms"] < self.start:
            context = dict(ms=self.ms, features=[])
        if self._marked(context["ms"]):
            return
        self.prompt = dict(context, kind="body", manual=True, parts=True,
                           counted=self._counted(context["ms"]) or self._counted(self.ms))

    def advance(self):
        if self.preview is not None:
            self.seek(self.preview + 1)
            return
        if self.last or self.prompt or self.done:
            return
        self.index += 1
        self._visit()
        for cue in self.prompts:
            due = _due(cue)
            if due > self.ms:
                if not self.last:
                    break
                if cue["kind"] not in REACTIONS:
                    continue
            if due <= self.seen:
                continue
            self.seen = due
            if (cue["ms"] < self.start or self.ms - due > 600
                    or not self.covered(cue["ms"], self.ms + 1)):
                continue
            if cue["kind"] not in REACTIONS and (
                    (self.rounds and cue["ms"] <= self.start + 850)
                    or self.ms >= self.media.duration - 200):
                continue
            if (cue["kind"] in CONTACTS or cue["kind"] == "touch") and self._marked(cue["ms"]):
                continue
            # A point already entered must never be added by a second question.
            counted = self._counted(cue["ms"])
            kind = "body" if counted and cue["kind"] == "touch" else cue["kind"]
            self.prompt = dict(cue, kind=kind, counted=counted)
            return

    def _remember(self):
        self._undo.append((len(self.rounds), deepcopy(self.current), len(self.answers)))
        self._undo = self._undo[-60:]

    def point(self):
        if self.ms < self.start or self.done:
            return
        self._remember()
        self.current["score"] += 1
        self.current["taps"].append(self.ms)
        if self.prompt:
            self.current["edited"] = True

    def correct(self, score):
        if self.current["score"] == score or self.done:
            return
        self._remember()
        self.current.update(score=score, edited=True)

    def undo(self):
        if self.done:
            return
        if self._undo:
            length, self.current, answers = self._undo.pop()
            del self.rounds[length:]
            del self.answers[answers:]
        elif self.rounds and not self.current["score"]:
            previous = self.rounds.pop()
            self.current = {k: previous[k] for k in _empty()}
            self.answers = [a for a in self.answers if a.get("boundary") != previous["end"]]
        elif self.current["score"]:
            self.current.update(score=self.current["score"] - 1, edited=True)
        self.prompt = None

    def _answer(self, cue, answer, **metadata):
        if cue.get("reactionFeatures"):
            metadata["reactionFeatures"] = cue["reactionFeatures"]
        if cue.get("manual"):
            metadata["manual"] = True
        self.answers.append(dict(kind=cue["kind"], ms=cue["ms"], answer=answer,
                                 features=cue["features"], round=len(self.rounds), **metadata))

    def answer(self, answer, **metadata):
        """Only explicit answers become labels. A skipped question is not a negative."""
        cue = self.prompt
        if not cue:
            return
        if answer == "skip":
            self.prompt = None
            return
        if answer == "parts":
            self.prompt = dict(cue, kind="body", parts=True)
            return
        if cue["kind"] == "upper" and answer == "hand":
            self.end("hand")
            return
        # Undo a contact and its scoring follow-up together, even across Resume.
        if not cue.get("confirmed") or not self._undo:
            self._remember()
        self._answer(cue, answer, **metadata)
        if cue["kind"] == "touch" and answer == "new" and not cue["counted"]:
            self.current.update(score=self.current["score"] + 1, edited=True)
        # A header or kick can be either a pass or a repeat. Ask for the
        # scoring consequence only if a tap hasn't already answered it.
        if (cue["kind"] in CONTACTS and answer in ("foot", "knee", "head", "body", *REACTIONS)
                and not cue["counted"] and not self._answered(cue["ms"], ("repeat", "lift"))):
            self.prompt = dict(cue, kind="touch", confirmed=True)
        else:
            self.prompt = None

    def end(self, kind):
        if self.done or self.ms < self.start or kind not in ENDINGS or kind == "finish":
            return False
        self._remember()
        cue = self.prompt
        if not cue:
            # Attach a voluntary end marker only to a nearby unambiguous cue.
            nearby = [c for c in self.prompts if c["kind"] == "reset"
                      and self.start <= c["ms"] and abs(c["ms"] - self.ms) <= 850
                      and _due(c) > self.seen]
            cue = nearby[0] if len(nearby) == 1 else None
        if cue and kind != "skip":
            self._answer(cue, kind, boundary=self.ms + 1)
        self.rounds.append(dict(self.current, start=self.start, end=self.ms + 1, ending=kind,
                                suggested=bool(self.prompt)))
        self.current = _empty()
        self.prompt = None
        return True

    def finish(self):
        if not self.last or self.done:
            return
        # A drop just before the end must not create a spurious zero round.
        if self.current["score"] and self.start < self.media.duration:
            self.rounds.append(dict(self.current, start=self.start, end=self.media.duration,
                                    suggested=False, ending="finish"))
        self.done = True
        self.prompt = None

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
        answers = []
        for a in self.answers:
            if a["round"] < len(self.rounds):
                r = self.rounds[a["round"]]
                if r["ending"] == "skip":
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
