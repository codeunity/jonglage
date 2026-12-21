"""Short, resumable ball lessons from consented laptop images."""
from collections import deque
from dataclasses import dataclass
from datetime import datetime
import math
import os
from pathlib import Path

from PySide6.QtCore import QRectF, QSize, Qt, Signal
from PySide6.QtGui import QColor, QIcon, QImage, QPainter, QPen
from PySide6.QtWidgets import QApplication, QSizePolicy, QVBoxLayout, QWidget

import annotations as labels
from guided_ui import STYLE, button, label, open_guide, row
import storage
from train import used


WIDTH, HEIGHT = 480, 270
LESSON = 3


@dataclass
class Sample:
    record: dict
    files: list

    @classmethod
    def read(cls, path, history):
        if path.resolve() != path or path.parent.parent != storage.ROOT / "bursts":
            raise ValueError("This sample is outside the laptop library.")
        meta = storage.header(path)
        if (meta["version"] != 1 or meta["consent"] is not True or meta["source"] != "laptop"
                or meta["stratum"] not in ("random", "hard")
                or (meta["width"], meta["height"]) != (WIDTH, HEIGHT)):
            raise ValueError("Choose consented laptop photos.")
        files = [f["file"] for f in meta["frames"]]
        times = [f["at"] for f in meta["frames"]]
        start, capture = meta["startAt"], meta["sessionStartAt"]
        if (len(files) != 15 or len(set(files)) != 15 or not math.isfinite(capture)
                or start != times[0] or not all(math.isfinite(t) for t in times)
                or any(not 0 < b - a <= 200 for a, b in zip(times, times[1:]))):
            raise ValueError("This group of photos is incomplete.")

        # A video and photos from the same sitting must stay together, even
        # if the video was reviewed separately or given a manual session ID.
        seals = [r for r in history if r["action"] == "seal"]
        day = datetime.fromtimestamp(start / 1000).date()
        sessions = {r["session"] for r in seals if r.get("sessionStartAt") == capture
                    or (r.get("sessionStartAt") is None and r.get("startAt")
                        and datetime.fromtimestamp(r["startAt"] / 1000).date() == day)}
        session = next(iter(sessions), f"play-{capture}")
        exposed = {r["sourceId"] for r in history if r["action"] == "reveal"}
        if len(sessions) > 1 or used(session).exists() or any(
                r["session"] == session and (r["split"] != "train" or r["sourceId"] in exposed)
                for r in seals):
            raise ValueError("These photos are reserved.")

        # Verify the original, including every local PNG, on display and save.
        source = storage.source_id(path)
        if any(Path(r["path"]) == path and r["sourceId"] != source for r in seals):
            raise ValueError("This sample has changed since review.")
        prior = labels.check_assignment(history, source, session, "train", "1", capture)
        if prior:
            record = next((r for r in reversed(prior) if r["passId"] == "1"), None)
            if not record or record["path"] != str(path) or record["startAt"] != start:
                raise ValueError("This photo already belongs to another review.")
        else:
            window = labels.window(0, round(times[-1] - start) + 1, meta["stratum"],
                                   [], [], clock="laptop-capture", reviewed=False)
            record = dict(path=str(path), sourceId=source, session=session, split="train",
                          passId="1", startAt=start, sessionStartAt=capture, windows=[window],
                          team=False, videoSha256=None, clockSha256=None, seed=0, balls=[])
        return cls(record, files)

    def verify(self):
        current = self.read(Path(self.record["path"]), labels.history())
        if (current.record["sourceId"] != self.record["sourceId"]
                or current.record.get("seal") != self.record.get("seal")
                or current.record["session"] != self.record["session"]):
            raise ValueError("This sample changed. Reopen the lesson.")

    def image(self, name):
        self.verify()
        if name not in self.files:
            raise ValueError("Choose a photo from this sample.")
        image = QImage(str(Path(self.record["path"]).parent / name))
        if (image.width(), image.height()) != (WIDTH, HEIGHT):
            raise ValueError("This photo is unreadable.")
        return image

    def answer(self, name, circle):
        self.verify()
        if name not in self.files:
            raise ValueError("Choose a photo from this sample.")
        item = dict(file=name, negative=True)
        if circle is not None:
            x, y, radius = circle
            if not (0 <= x < WIDTH and 0 <= y < HEIGHT and 1 <= radius <= HEIGHT / 2):
                raise ValueError("Click the centre and then the edge of the ball.")
            item = dict(file=name, x=x, y=y, radius=radius)
        answers = {b["file"]: b for b in self.record["balls"]}
        answers[name] = item
        self.record = labels.seal(dict(self.record, balls=list(answers.values())))


def library():
    history = labels.history()
    samples = {}
    for path in (storage.ROOT / "bursts").glob("*/burst.json"):
        try:
            sample = Sample.read(path, history)
            samples.setdefault(sample.record["sourceId"], sample)
        except (AttributeError, ValueError, KeyError, TypeError, OSError, OverflowError):
            continue
    return sorted(samples.values(), key=lambda s: s.record["startAt"], reverse=True)


def _partition(samples):
    # Exploratory vision only. Keep the latest labelled sitting separate,
    # without changing its saved assignment or touching any scoring holdout.
    records = [s.record for s in samples if s.record["balls"]]
    if len({r["session"] for r in records}) < 2:
        return records
    latest = records[0]["session"]
    return [dict(r, split="validation") if r["session"] == latest else r for r in records]


def comparison_reviews():
    return _partition(library())


def status():
    samples = library()
    records = _partition(samples)
    train = [r for r in records if r["split"] == "train"]
    all_balls = [b for r in records for b in r["balls"]]
    train_balls = [b for r in train for b in r["balls"]]
    negative = sum(b.get("negative") is True for b in all_balls)
    train_negative = sum(b.get("negative") is True for b in train_balls)
    sessions = len({r["session"] for r in records})
    training = len({r["session"] for r in train})
    return dict(available=sum(len(s.files) for s in samples) - len(all_balls),
                marked=len(all_balls), positives=len(all_balls) - negative, negatives=negative,
                sessions=sessions, trainSessions=training, validationSessions=sessions - training,
                trainPositives=len(train_balls) - train_negative, trainNegatives=train_negative)


class Photo(QWidget):
    """Keep the geometry in detector pixels, regardless of window scaling."""
    picked = Signal(object)
    centre_set = Signal(bool)

    def __init__(self):
        super().__init__()
        self.image = QImage()
        self.centre = self.edge = None
        self.dragging = False
        self.setMouseTracking(True)
        self.setCursor(Qt.CursorShape.CrossCursor)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)

    def clear(self):
        self.centre = self.edge = None
        self.dragging = False
        self.centre_set.emit(False)
        self.update()

    def target(self):
        factor = min(self.width() / WIDTH, self.height() / HEIGHT)
        rect = QRectF(0, 0, WIDTH * factor, HEIGHT * factor)
        rect.moveCenter(QRectF(self.rect()).center())
        return rect, factor

    def paintEvent(self, event):
        with QPainter(self) as painter:
            rect, factor = self.target()
            painter.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
            painter.drawImage(rect, self.image)
            if self.centre is not None:
                painter.setRenderHint(QPainter.RenderHint.Antialiasing)
                centre = self.centre * factor + rect.topLeft()
                radius = min(HEIGHT / 2, math.dist(self.centre.toTuple(), self.edge.toTuple()))
                for ink, width in (("#101418", 4), ("#ffae67", 2)):
                    painter.setPen(QPen(QColor(ink), width))
                    painter.drawEllipse(centre, 2, 2)
                    painter.drawEllipse(centre, radius * factor, radius * factor)

    def position(self, event):
        rect, factor = self.target()
        return (event.position() - rect.topLeft()) / factor

    def mousePressEvent(self, event):
        point = self.position(event)
        if event.button() != Qt.MouseButton.LeftButton:
            return
        if self.centre is not None:
            self.pick(point)
        elif 0 <= point.x() < WIDTH and 0 <= point.y() < HEIGHT:
            self.centre = self.edge = point
            self.dragging = True
            self.centre_set.emit(True)
            self.update()

    def mouseMoveEvent(self, event):
        if self.centre is not None:
            self.edge = self.position(event)
            self.update()

    def mouseReleaseEvent(self, event):
        if self.dragging and event.button() == Qt.MouseButton.LeftButton:
            self.dragging = False
            if (self.position(event) - self.centre).manhattanLength() > 2:
                self.pick(self.position(event))

    def pick(self, point):
        radius = math.dist(self.centre.toTuple(), point.toTuple())
        if 1 <= radius <= HEIGHT / 2:
            self.picked.emit((self.centre.x(), self.centre.y(), radius))


class BallGuide(QWidget):
    def __init__(self):
        super().__init__()
        self.setObjectName("window")
        self.setWindowTitle("Jonglage   /   Find the ball")
        self.setWindowIcon(QIcon(str(Path(__file__).parent.parent / "public" / "ball.svg")))
        self.setStyleSheet(STYLE)
        self.resize(QSize(1000, 695).boundedTo(self.screen().availableSize() * .94))
        self.samples = library()
        # Start with one photo per moment instead of 15 similar neighbours.
        self.queue = deque((s, s.files[i]) for i in [7, 0, 14, 3, 10, 5, 12, 1, 8, 2, 9, 4, 11, 6, 13]
                           for s in self.samples
                           if not any(b["file"] == s.files[i] for b in s.record["balls"]))
        self.last = None
        self.saved = 0
        main = QVBoxLayout(self)
        main.setContentsMargins(20, 16, 20, 18)
        main.setSpacing(12)
        main.addStretch(0)
        self.title = label("", "title")
        self.note = label("", "note")
        self.done = button("Done", self.close, "primary")
        main.addLayout(row(self.title, None, self.done))
        main.addWidget(self.note)
        self.photo = Photo()
        self.photo.centre_set.connect(self.instruction)
        self.photo.picked.connect(self.answer)
        main.addWidget(self.photo, 1)
        self.progress = label("", "note")
        self.progress.setWordWrap(False)
        self.edit = button("Edit last", lambda: self.show_photo(True))
        self.reset = button("Start over", self.photo.clear)
        self.skip = button("Skip", self.skip_photo, "quiet")
        self.empty = button("No ball", lambda: self.answer(None))
        self.more = button("Three more", self.more_photos)
        self.compare = button("Compare results", self.compare_results)
        self.collect = button("Set up photos", lambda: QApplication.exit(24))
        main.addLayout(row(self.progress, None, self.edit, self.reset, self.skip,
                           self.empty, self.more, self.compare, self.collect))
        main.addStretch(0)
        self.more_photos()

    def more_photos(self):
        self.left = LESSON
        self.show_photo()

    def show_photo(self, editing=False):
        self.editing = editing
        self.progress.setText(f"{self.saved} saved" if self.saved else "Saves automatically")
        self.photo.clear()
        current = self.last if editing else (self.queue[0] if self.left and self.queue else None)
        for spacer in (0, self.layout().count() - 1):
            self.layout().setStretch(spacer, int(not current))
        self.progress.setVisible(bool(current) or self.saved > 0)
        self.photo.setVisible(bool(current))
        self.edit.setVisible(bool(self.last) and not editing)
        self.more.setVisible(not current and bool(self.queue))
        self.collect.setVisible(not current and not self.queue and bool(os.getenv("JONGLAGE_DASHBOARD")))
        self.compare.setVisible(not current and len({s.record["session"] for s in self.samples
                                                     if s.record["balls"]}) >= 2)
        self.skip.setVisible(bool(current))
        self.empty.setVisible(bool(current))
        self.skip.setText("Cancel edit" if editing else "Skip")
        if not current:
            self.title.setText("All done" if self.samples else "No practice photos yet")
            self.note.setText("Your answers stay on this laptop. Stop here or try more photos."
                              if self.queue else
                              "You can save more photos next time you play. Ask everyone first.")
            return
        try:
            self.photo.image = current[0].image(current[1])
        except (AttributeError, KeyError, OSError, OverflowError, TypeError, ValueError):
            self.photo.image = QImage()
            self.photo.hide()
            self.empty.hide()
            self.title.setText("Photo unavailable")
            self.note.setText("Skip this photo or reopen the lesson.")
        self.photo.update()

    def instruction(self, edge):
        self.reset.setVisible(edge)
        self.title.setText("Click the edge of the ball" if edge else "Where is the ball?")
        self.note.setText("Move the ring to fit the ball. Click to save." if edge else
                          "Click the centre to replace your last answer." if self.editing else
                          "Click the centre of the ball. If you’re unsure, skip this photo.")

    def answer(self, circle):
        sample, name = self.last if self.editing else self.queue[0]
        try:
            sample.answer(name, circle)
        except (AttributeError, KeyError, OSError, OverflowError, TypeError, ValueError):
            self.note.setText("Couldn’t save. Try again or reopen the lesson.")
            return
        if not self.editing:
            self.last = self.queue.popleft()
            self.saved += 1
            self.left -= 1
        self.show_photo()

    def skip_photo(self):
        if not self.editing:
            self.queue.popleft()
            self.left -= 1
        self.show_photo()

    def compare_results(self):
        try:
            open_guide("check-vision")
        except (OSError, ValueError, ImportError):
            self.note.setText("Couldn’t start the comparison. Reopen Laptop photos in Cameras.")
            return
        self.close()


def run():
    app = QApplication.instance() or QApplication([])
    window = BallGuide()
    window.show()
    return app.exec()
