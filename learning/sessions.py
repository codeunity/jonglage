"""The Teaching window. Watch freely and mark what happened on the timeline."""
from datetime import datetime
import os
from pathlib import Path
import time

from PySide6.QtCore import QEvent, QLockFile, Qt, QTimer, Signal
from PySide6.QtGui import QColor, QIcon, QImage, QKeySequence, QPainter, QShortcut
from PySide6.QtWidgets import (QAbstractSpinBox, QApplication, QComboBox, QFrame, QGridLayout, QHBoxLayout,
                               QLayout, QProgressBar, QScrollArea, QSizePolicy, QSpinBox, QStackedWidget,
                               QVBoxLayout, QWidget)

from guided_ui import STYLE, Timeline, Video, Work, button, label, row
from session_review import ENDINGS, Lesson, draft
import storage
import video_library


THEME = STYLE + """
QLabel#heading { font-size: 30px; font-weight: 700; }
QLabel#kicker { font-size: 14px; color: #ffae67; font-weight: 600; }
QLabel#success { font-size: 16px; color: #64dea7; font-weight: 600; }
QLabel#name { font-size: 17px; font-weight: 600; }
QLabel#number { font-size: 30px; font-weight: 700; }
QLabel#feedback { color: #64dea7; font-size: 14px; font-weight: 600; }
QPushButton#tab { border: none; background: transparent; padding: 5px 8px; color: #b6c1cb; }
QPushButton#tab:checked { background: #2a3440; color: white; }
QPushButton#tab:hover, QPushButton#moment:hover { background: #303b48; }
QPushButton#moment { border: none; text-align: left; padding: 6px; background: transparent; }
QPushButton#remove { border: none; color: #afbecd; background: transparent; font-size: 20px; }
QPushButton#remove:hover { color: #ffad7c; background: #3a2a27; }
QPushButton#moreActions { background: transparent; color: #d3dae2; }
QPushButton#moreActions:hover { background: #263341; color: white; }
QFrame#choice, QFrame#next { border-radius: 12px; background: #151b23; border: 1px solid #222b35; }
QFrame#next { border: 1px solid #854614; background: #201c19; }
QPushButton#primary { padding: 9px 16px; }
QPushButton#point { background: #ff780d; color: #100d0b; border: none; font-size: 24px;
                     min-height: 48px; font-weight: 700; }
QPushButton#point:hover { background: #ff9547; }
QPushButton#point:pressed { background: #e26300; }
QPushButton#point:disabled { background: #443426; color: #ae8b70; }
QPushButton#step { min-width: 22px; font-size: 18px; }
QProgressBar { background: #28323e; border: none; border-radius: 3px; max-height: 6px; }
QProgressBar::chunk { background: #ff851f; border-radius: 3px; }
QComboBox, QSpinBox { background: #10161e; color: #f7f9fa; border: 1px solid #39424c;
                        font-size: 16px; padding: 5px 8px; border-radius: 6px; }
QComboBox QAbstractItemView { background: #21262d; selection-background-color: #84401a; }
QScrollArea, QScrollArea > QWidget > QWidget { background: transparent; }
QToolTip { color: #fff; background: #151b23; border: 1px solid #39424c; }
"""


def stamp(ms):
    return f"{ms // 60000}:{ms // 1000 % 60:02}"


def when(video):
    return datetime.fromtimestamp(video.start / 1000).strftime("%a %d %b %Y   ·   %H:%M")


def single(text="", style=""):
    widget = label(text, style)
    widget.setWordWrap(False)
    return widget


def card(primary=False):
    widget = QFrame()
    widget.setObjectName("next" if primary else "choice")
    widget.setMinimumHeight(78)
    line = QHBoxLayout(widget)
    line.setContentsMargins(18, 12, 16, 12)
    line.setSpacing(18)
    return widget, line


def scroll_box(layout):
    scroll = QScrollArea()
    scroll.setWidgetResizable(True)
    scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
    content = QWidget()
    column = QVBoxLayout(content)
    column.setContentsMargins(0, 0, 12, 0)
    column.setSpacing(8)
    column.setSizeConstraint(QLayout.SizeConstraint.SetMinimumSize)
    column.setAlignment(Qt.AlignmentFlag.AlignTop)
    scroll.setWidget(content)
    column.scroll = scroll
    layout.addWidget(scroll, 1)
    return column


def clear(column):
    while column.count():
        widget = column.takeAt(0).widget()
        widget.hide()
        widget.deleteLater()
    column.scroll.verticalScrollBar().setValue(0)


def learn(lesson):
    windows = lesson.seal()
    result = dict(count=len(windows), comparison=lesson.comparison(windows))
    if not windows and not lesson.answers:
        return dict(result, status="Skipped this recording. No examples were added.")
    try:
        import session_fit
        outcome = session_fit.update()
        if outcome.get("comparison"):
            result["comparison"] = outcome["comparison"]
        return dict(result, status=outcome["status"], details=outcome.get("details", ""))
    except Exception:
        # Never repeat a human review when a later training step failed.
        return dict(result, status="Your answers are safe. Learning will retry after your next review.")


class LessonVideo(Video):
    selected = Signal(int, int)
    locating = False

    def mousePressEvent(self, event):
        if not self.locating:
            super().mousePressEvent(event)
            return
        p = event.position().toPoint()
        rect = self.image_rect()
        if event.button() == Qt.MouseButton.LeftButton and rect.contains(p):
            x = (p.x() - rect.x()) * self.image.width() // rect.width()
            y = (p.y() - rect.y()) * self.image.height() // rect.height()
            if y >= 64:
                self.selected.emit(x, y)


ACTIONS = {
    "point": "+1 point", "repeat": "Repeat", "lift": "Opening lift",
    "floor": "Ball dropped", "hand": "Hand touch", "other": "Other reset", "skip": "Skip round",
    "foot": "Foot", "knee": "Knee or thigh", "head": "Header", "body": "Other body part",
    "face": "Face hit", "groin": "Groin hit", "ceiling": "Ceiling hit", "none": "No touch",
    "still": "Still playing", "visible": "Locate ball", "hidden": "Ball hidden",
}

SUGGESTIONS = {
    "touch": "Possible touch", "reset": "Possible round end", "body": "Check the contact",
    "upper": "High ball", "face": "Face or header?", "groin": "Groin or leg?", "ball": "Locate the ball",
}


class ReviewTimeline(Timeline):
    """Keep the original slider hit area. Dots are navigation hints only."""
    suggestions = marks = ()

    def paintEvent(self, event):
        super().paintEvent(event)
        if not self.maximum():
            return
        painter = QPainter(self)
        for moments, color in ((self.suggestions, "#ffae67"), (self.marks, "#64dea7")):
            for ms in moments:
                x = 8 + round((self.width() - 16) * ms / self.maximum())
                painter.fillRect(x - 1, 1, 3, 5, QColor(color))
        painter.end()


class SessionWindow(QWidget):
    def __init__(self, preferred=None):
        super().__init__()
        self.setObjectName("window")
        self.setWindowTitle("Jonglage   /   Teaching")
        self.setWindowIcon(QIcon(str(Path(__file__).parent.parent / "public" / "ball.svg")))
        self.setStyleSheet(THEME)
        self.resize(1240, 760)
        self.resize(self.size().boundedTo(self.screen().availableSize() * .94))
        self.pages = QStackedWidget()
        self.work = self.lesson = self.lock = None
        self.pending_seek = None
        self.closing = False
        self.timer = QTimer(self)
        self.timer.setTimerType(Qt.TimerType.PreciseTimer)
        self.timer.setSingleShot(True)
        self.timer.timeout.connect(self.advance)
        self.playing = False
        self.deadline = 0.
        main = QVBoxLayout(self)
        main.setContentsMargins(22, 16, 22, 16)
        main.addWidget(self.pages, 1)
        self.home = self.centered()
        self.home.addWidget(single("Teaching", "heading"))
        self.intro = label("", "note")
        self.home.addWidget(self.intro)
        self.message = label("", "success")
        self.home.addWidget(self.message)
        self.details = label("", "note")
        self.details.hide()
        self.more = button("What did it learn?", self.toggle_details, "quiet")
        self.more.hide()
        self.home.addLayout(row(self.more, None))
        self.home.addWidget(self.details)
        self.choices = scroll_box(self.home)
        self.record = button("Set up recording", lambda: QApplication.exit(23), "primary")
        self.home.addLayout(row(single("Only on this laptop", "note"), None, self.record,
                                button("Done", self.close)))
        self.build_player()
        self.summary = self.centered()
        self.summary.addWidget(single("End of recording", "kicker"))
        self.result = label("", "heading")
        self.summary.addWidget(self.result)
        self.explain = label("", "note")
        self.summary.addWidget(self.explain)
        self.rows = scroll_box(self.summary)
        self.submit = button("Save rounds", self.save, "primary")
        self.summary.addLayout(row(button("Save for later", self.later, "quiet"), None, self.submit))
        self.waiting = self.centered()
        self.waiting.addStretch()
        self.wait_title = label("", "title")
        self.waiting.addWidget(self.wait_title)
        self.loading = QProgressBar()
        self.loading.setRange(0, 0)
        self.waiting.addWidget(self.loading)
        self.retry = button("Try again", lambda: self.recover(), "primary")
        self.waiting.addLayout(row(self.retry, None))
        self.waiting.addStretch()
        self.scan(preferred)

    def centered(self):
        outer = QWidget()
        line = QHBoxLayout(outer)
        line.setContentsMargins(0, 4, 0, 4)
        middle = QWidget()
        middle.setMaximumWidth(900)
        line.addWidget(middle)
        layout = QVBoxLayout(middle)
        layout.setContentsMargins(0, 6, 0, 6)
        layout.setSpacing(15)
        self.pages.addWidget(outer)
        return layout

    def show_page(self, box):
        self.pages.setCurrentWidget(box.parentWidget().parentWidget())

    def busy(self, title, function, success, failure):
        if self.work:
            return
        self.show_page(self.waiting)
        self.wait_title.setText(title)
        self.retry.hide()
        self.loading.show()
        self.run_work(function, success, failure)

    def run_work(self, function, success, failure):
        self.success, self.failure = success, failure
        self.work = Work(function)
        self.work.finished.connect(self.finished)
        self.work.start()

    def finished(self):
        work, self.work = self.work, None
        if work.error:
            self.failure()
        else:
            self.success(work.result)
        if self.closing and not self.work:
            self.close()

    def error(self, text, retry):
        self.show_page(self.waiting)
        self.wait_title.setText(text)
        self.loading.hide()
        self.recover = retry
        self.retry.show()

    def scan(self, preferred=None):
        self.busy("Finding videos worth reviewing…", lambda: video_library.discover(preferred),
                  self.show_videos, lambda: self.error("Couldn’t read the local recordings.", self.scan))

    def toggle_details(self):
        opening = not self.details.isVisible()
        self.details.setVisible(opening)
        self.more.setText("Hide details" if opening else "What did it learn?")

    def show_videos(self, videos, notice="", details=""):
        self.videos = sorted(videos, key=lambda v: not draft(v).exists())
        self.show_page(self.home)
        self.message.setText(notice)
        self.message.setVisible(bool(notice))
        self.details.setText(details)
        self.details.hide()
        self.more.setText("What did it learn?")
        self.more.setVisible(bool(details))
        self.record.setVisible(not videos and bool(os.getenv("JONGLAGE_DASHBOARD")))
        if videos:
            self.intro.setText("Mark what you see as the video plays. You can go back and change anything.")
        elif notice:
            self.intro.setText("You’re all caught up. New videos will appear here after you record them.")
        else:
            self.intro.setText("No videos waiting. With everyone’s permission, record a Team game using Video only.")
        clear(self.choices)
        for i, video in enumerate(self.videos):
            entry, line = card(i == 0)
            details = QVBoxLayout()
            details.setSpacing(4)
            details.addWidget(single(when(video), "name"))
            resume = draft(video).exists()
            tag = "Continue where you stopped" if resume else video.reason
            if not resume and i == 0:
                tag = "Suggested first   ·   " + tag
            details.addWidget(single(tag, "kicker" if i == 0 else "note"))
            line.addLayout(details, 1)
            line.addWidget(single(stamp(video.duration + 500), "note"))
            launch = button("Resume" if resume else "Review", lambda v=video: self.start(v),
                            "primary" if i == 0 else "")
            launch.setMinimumWidth(118)
            line.addWidget(launch)
            self.choices.addWidget(entry)

    def start(self, video):
        if self.work:
            return
        try:
            storage.ROOT.mkdir(parents=True, exist_ok=True)
        except OSError:
            self.error("Couldn’t open the local teaching folder.", self.scan)
            return
        self.lock = QLockFile(str(storage.ROOT / "session-review.lock"))
        self.lock.setStaleLockTime(0)
        if not self.lock.tryLock(0):
            self.lock = None
            self.message.setText("Finish the review in the other window first.")
            self.message.show()
            return
        def failed():
            self.release()
            self.show_videos(self.videos, "Couldn’t open that recording. Check the original file or try another video.")
        self.busy("Preparing your video…", lambda: Lesson.open(video), self.ready, failed)

    def build_player(self):
        page = QWidget()
        self.player = page
        self.pages.addWidget(page)
        layout = QVBoxLayout(page)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(12)
        self.title = single("", "name")
        self.later_button = button("Save for later", self.later, "quiet")
        self.finish_button = button("Finish review", self.finish_review, "primary")
        layout.addLayout(row(self.title, None, self.later_button, self.finish_button))
        body = QHBoxLayout()
        body.setSpacing(18)
        layout.addLayout(body, 1)
        watch = QVBoxLayout()
        watch.setSpacing(12)
        body.addLayout(watch, 1)
        self.video = LessonVideo()
        self.video.clicked.connect(self.toggle)
        self.video.selected.connect(self.locate)
        watch.addWidget(self.video, 1)
        self.progress = ReviewTimeline(Qt.Orientation.Horizontal)
        self.progress.setFixedHeight(30)
        self.progress.setToolTip("Click or drag to seek. Orange marks are suggestions. Green marks are yours.")
        self.progress.setAccessibleName("Replay position")
        self.progress.setCursor(Qt.CursorShape.PointingHandCursor)
        self.progress.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.progress.sliderPressed.connect(self.timer.stop)
        self.progress.sliderReleased.connect(self.scrub)
        self.progress.valueChanged.connect(self.scrub)
        watch.addWidget(self.progress)
        self.play = button("Pause", self.toggle)
        self.play.setMinimumWidth(112)
        self.play.setToolTip("Play or pause (Space)")
        self.back = button("← 5 s", lambda: self.jump(-5000))
        self.forward = button("5 s →", lambda: self.jump(5000))
        self.back.setToolTip("Back 5 seconds (Left arrow)")
        self.forward.setToolTip("Forward 5 seconds (Right arrow)")
        self.speed = button("½ speed", self.change_speed)
        self.speed.setCheckable(True)
        self.clock = single("", "note")
        watch.addLayout(row(self.back, self.play, self.forward, self.speed, None, self.clock))
        # A focused action button must never consume Space. Shortcuts
        # belong to this page only, leaving summary edits and the library alone.
        for key, action in ((Qt.Key.Key_Space, self.toggle),
                            (Qt.Key.Key_Escape, self.cancel_action),
                            (Qt.Key.Key_Left, lambda: self.jump(-5000)),
                            (Qt.Key.Key_Right, lambda: self.jump(5000))):
            shortcut = QShortcut(QKeySequence(key), page)
            shortcut.setAutoRepeat(key != Qt.Key.Key_Space)
            shortcut.activated.connect(action)
        self.build_actions(body)

    def build_actions(self, body):
        self.rails = QWidget()
        self.rails.setObjectName("panel")
        self.rails.setFixedWidth(338)
        self.rails.setMinimumHeight(500)
        body.addWidget(self.rails)
        rail = QVBoxLayout(self.rails)
        rail.setSizeConstraint(QLayout.SizeConstraint.SetNoConstraint)
        rail.setContentsMargins(16, 14, 16, 14)
        rail.setSpacing(10)
        self.round = single("", "name")
        self.count = single("0", "number")
        self.undo = button("Undo", self.undo_last, "quiet")
        self.units = single("pts", "note")
        rail.addLayout(row(self.round, None, self.count, self.units, None, self.undo))
        self.feedback = single("", "feedback")
        self.feedback.setMinimumHeight(22)
        rail.addWidget(self.feedback)
        self.actions = {key: button(title, lambda k=key: self.mark(k), "point" if key == "point" else "")
                        for key, title in ACTIONS.items()}
        self.add = self.actions["point"]
        self.drop = self.actions["floor"]
        self.hand = self.actions["hand"]
        self.add.setToolTip("Count the first kick after the lift and each pass to another player.")
        self.actions["repeat"].setToolTip("Same player again. The score stays the same.")
        self.actions["lift"].setToolTip("The starting lift is free.")
        self.common = QWidget()
        common = QVBoxLayout(self.common)
        common.setContentsMargins(0, 0, 0, 0)
        common.setSpacing(8)
        common.addWidget(self.add)
        common.addLayout(row(self.actions["repeat"], self.actions["lift"]))
        common.addSpacing(2)
        common.addWidget(single("End round and reset to zero", "note"))
        common.addLayout(row(self.drop, self.hand))
        rail.addWidget(self.common)
        self.more_actions = button("More actions", self.toggle_actions, "moreActions")
        self.more_actions.setCheckable(True)
        rail.addWidget(self.more_actions)
        self.extras = QWidget()
        self.palette = QGridLayout(self.extras)
        self.palette.setContentsMargins(0, 0, 0, 0)
        self.palette.setSpacing(6)
        self.groups = [
            (single("Body part · mark the point separately", "note"), ("foot", "knee", "head", "face", "groin", "body")),
            (single("Other calls", "note"), ("ceiling", "none", "still")),
            (single("Ball tracking · optional", "note"), ("visible", "hidden")),
            (single("Round options", "note"), ("other", "skip")),
        ]
        self.actions["visible"].setToolTip("Click the centre of the ball. Three consistent samples across videos can teach its colour.")
        self.expanded = 0
        self.arrange_extras(2)
        self.extras.hide()
        rail.addWidget(self.extras)
        self.activity = QWidget()
        self.activity.setSizePolicy(QSizePolicy.Policy.Preferred, QSizePolicy.Policy.Ignored)
        log = QVBoxLayout(self.activity)
        log.setContentsMargins(0, 0, 0, 0)
        log.setSpacing(6)
        self.suggestions = button("Suggestions", lambda: self.show_marks(False), "tab")
        self.history = button("My marks", lambda: self.show_marks(True), "tab")
        for tab in (self.suggestions, self.history):
            tab.setCheckable(True)
        log.addLayout(row(self.suggestions, self.history))
        self.empty = label("", "note")
        self.empty.setAlignment(Qt.AlignmentFlag.AlignTop | Qt.AlignmentFlag.AlignLeft)
        log.addWidget(self.empty)
        self.moments = scroll_box(log)
        self.entries = {}
        self.moments.setSpacing(3)
        self.moments.setContentsMargins(0, 0, 5, 0)
        rail.addWidget(self.activity, 1)
        self.rails.installEventFilter(self)

    def arrange_extras(self, columns):
        palette = self.palette
        while palette.count():
            palette.takeAt(0)
        palette.setVerticalSpacing(6 if self.expanded else 2)
        line = 0
        for title, keys in self.groups:
            palette.addWidget(title, line, 0, 1, 6)
            line += 1
            width = 6 // min(columns, len(keys))
            for i, key in enumerate(keys):
                palette.addWidget(self.actions[key], line + i // columns, i % columns * width, 1, width)
            line += (len(keys) + columns - 1) // columns

    def eventFilter(self, obj, event):
        if obj is self.rails and event.type() == QEvent.Type.Resize:
            self.fit_actions()
        return super().eventFilter(obj, event)

    def resizeEvent(self, event):
        super().resizeEvent(event)
        if hasattr(self, "expanded"):
            self.fit_actions()

    def fit_actions(self):
        height = self.rails.height()
        expanded = 3 if height >= 730 and self.width() >= 1130 else 2 if height >= 830 else 0
        if self.expanded != expanded:
            self.expanded = expanded
            self.rails.setFixedWidth(446 if expanded == 3 else 338)
            self.arrange_extras(expanded or 2)
            self.more_actions.setChecked(False)
            self.more_actions.setVisible(not expanded)
            self.show_actions()

    def toggle_actions(self):
        self.set_locating(False)
        self.show_actions()

    def cancel_action(self):
        self.more_actions.setChecked(False)
        self.toggle_actions()

    def show_actions(self):
        expanded = self.more_actions.isChecked()
        self.common.setVisible(not expanded)
        self.more_actions.setText("Close extra actions" if expanded else "More actions")
        self.activity.setVisible(not expanded)
        self.extras.setVisible(expanded or bool(self.expanded))
        self.feedback.setVisible(not expanded)

    def set_locating(self, locating):
        self.video.locating = locating
        self.video.setCursor(Qt.CursorShape.CrossCursor if locating else Qt.CursorShape.PointingHandCursor)
        self.actions["visible"].setText("Cancel" if locating else ACTIONS["visible"])
        if locating:
            self.feedback.setText("Click the ball in any view. Esc cancels.")
        else:
            self.feedback.clear()

    def ready(self, lesson):
        self.lesson = lesson
        if self.closing:
            return
        if lesson.done:
            self.review_rounds()
            return
        self.pages.setCurrentWidget(self.player)
        self.title.setText(when(lesson.video))
        self.progress.blockSignals(True)
        self.progress.setRange(0, lesson.media.times[-1])
        self.progress.blockSignals(False)
        self.speed.setChecked(False)
        self.selected_cue = None
        self.through = lesson.media.times[lesson.watched[-1][1] - 1] if lesson.watched else lesson.ms
        self.more_actions.setChecked(False)
        self.toggle_actions()
        self.history.setChecked(False)
        self.refresh_moments()
        if not self.display():
            return
        if not lesson.last:
            self.playing = True
            self.schedule(1000)
        self.update_controls()

    def display(self):
        lesson = self.lesson
        try:
            self.picture = lesson.frame()
            self.video.show_frame(self.picture)
        except Exception:
            self.playback_error()
            return False
        self.show_position(lesson.index)
        self.through = max(self.through, lesson.ms)
        if self.through >= self.next_hint:
            self.refresh_moments()
        return True

    def playback_error(self):
        self.pause()
        self.error("Playback stopped. Your saved rounds are safe.", self.later)

    def show_position(self, index):
        lesson = self.lesson
        position = stamp(lesson.media.times[index])
        self.clock.setText(f"Seeking…  {position}" if self.pending_seek is not None
                           else f"{position} / {stamp(lesson.media.duration)}")
        self.progress.blockSignals(True)
        self.progress.setValue(lesson.media.times[index])
        self.progress.blockSignals(False)
        self.back.setEnabled(index > 0)
        self.forward.setEnabled(index < len(lesson.media.times) - 1)

    def scrub(self):
        target = self.progress.value()
        if self.progress.isSliderDown():
            self.clock.setText(f"{stamp(target)} / {stamp(self.lesson.media.duration)}")
            return
        self.selected_cue = None
        self.seek(self.lesson.index_at(target))

    def jump(self, delta):
        lesson = self.lesson
        self.selected_cue = None
        ms = lesson.ms if self.pending_seek is None else lesson.media.times[self.pending_seek]
        self.seek(lesson.index_at(ms + delta))

    def seek(self, index):
        self.timer.stop()
        lesson = self.lesson
        # A browser recording without a seek index can require a full decode.
        # One worker owns the capture. Further jumps replace its destination.
        if self.pending_seek is not None:
            self.pending_seek = index
            self.show_position(index)
            return
        if lesson.media.legacy and not lesson.cached(index):
            self.pending_seek = index
            self.show_position(index)
            for widget in (self.rails, self.video, self.later_button, self.finish_button):
                widget.setEnabled(False)
            self.run_work(lambda: lesson.read_frame(index), self.seek_ready,
                          lambda: self.seek_ready(None))
            return
        lesson.seek(index)
        if not self.display():
            return
        if self.playing:
            self.schedule(80)
        self.update_controls()

    def seek_ready(self, image):
        target, self.pending_seek = self.pending_seek, None
        for widget in (self.rails, self.video, self.later_button, self.finish_button):
            widget.setEnabled(True)
        if self.closing:
            return
        if image is None:
            self.playback_error()
        elif not self.progress.isSliderDown():
            self.seek(target)

    def change_speed(self):
        if self.playing and self.pending_seek is None:
            self.schedule(0)

    def schedule(self, delay):
        self.deadline = time.monotonic() + delay / 1000
        self.timer.start(delay)

    def advance(self):
        lesson = self.lesson
        if not self.playing or not lesson or self.pending_seek is not None:
            return
        if lesson.last:
            # Leave the timeline editable, including the final frame.
            self.pause()
            self.checkpoint()
            self.update_controls()
            return
        before, previous_round = lesson.ms, lesson.round_index
        lesson.advance()
        if self.selected_cue and lesson.index > lesson.index_at(self.selected_cue["ms"]):
            self.selected_cue = None
        if not self.display():
            return
        if lesson.round_index != previous_round or lesson.last:
            self.update_controls()
        if lesson.checkpoint_due and not self.checkpoint():
            return
        delta = (lesson.ms - before) * (2 if self.speed.isChecked() else 1)
        now = time.monotonic()
        self.deadline = max(self.deadline + delta / 1000, now - .1)
        self.timer.start(max(1, round(1000 * (self.deadline - now))))

    def pause(self):
        self.playing = False
        self.timer.stop()

    def toggle(self):
        if self.pending_seek is not None:
            self.playing = not self.playing
        elif self.playing:
            self.pause()
            self.checkpoint()
        else:
            self.playing = True
            if self.lesson.last:
                self.selected_cue = None
                self.seek(0)
            else:
                self.schedule(80)
        self.update_controls()

    def update_controls(self):
        lesson = self.lesson
        self.play.setText("Pause" if self.playing else "Replay" if lesson.last else "Continue")
        self.finish_button.setVisible(lesson.reached_end)
        self.round.setText(f"Round {lesson.round_index + 1}")
        score = lesson.current["score"]
        self.count.setText(str(score))
        self.units.setText("pt" if score == 1 else "pts")
        self.undo.setEnabled(lesson.can_undo)

    def refresh_moments(self):
        lesson = self.lesson
        # Give the viewer time to mark the action first. The list is passive,
        # even if a suggestion arrives while seeking or using another control.
        self.offered = []
        last = lesson.media.times[-1]
        self.next_hint = last + 1
        for cue in lesson.prompts:
            due = min(last, cue["ms"] + 900)
            if due > self.through:
                self.next_hint = min(self.next_hint, due)
            elif lesson.suggested(cue):
                self.offered.append(cue)
        self.progress.marks = [item["ms"] for item in lesson.marks]
        self.progress.suggestions = [cue["ms"] for cue in self.offered]
        self.progress.update()
        self.suggestions.setText(f"Suggestions  {len(self.offered)}")
        self.history.setText(f"My marks  {len(lesson.marks)}")
        self.show_marks(self.history.isChecked())

    def show_marks(self, history):
        self.suggestions.setChecked(not history)
        self.history.setChecked(history)
        entries = self.lesson.marks if history else self.offered
        self.empty.setText("Your actions will appear here." if history else
                           "Optional replay suggestions appear here as you watch.")
        self.empty.setVisible(not entries)
        self.moments.scroll.setVisible(bool(entries))
        # Reuse the rows for unchanged marks. Rebuilding hundreds of buttons
        # each time a point is entered would interrupt playback.
        keep = {id(item) for item in entries}
        for key in self.entries.keys() - keep:
            row_widget = self.entries.pop(key)
            self.moments.removeWidget(row_widget)
            row_widget.hide()
            row_widget.deleteLater()
        for position, item in enumerate(reversed(entries)):
            if id(item) in self.entries:
                continue
            if history:
                name = ACTIONS.get(item["action"], "Score correction")
                if item["action"] == "visible":
                    name = "Ball located"
                if item["action"] == "adjust":
                    name += f"  {item['delta']:+}"
            else:
                name = SUGGESTIONS[item["kind"]]
            entry = QWidget()
            line = QHBoxLayout(entry)
            line.setSpacing(2)
            line.setContentsMargins(0, 0, 0, 0)
            title = f"{stamp(item['ms'])}    {name}"
            jump = button(title, lambda m=item: self.visit(m), "moment")
            jump.setToolTip("Jump to this moment")
            line.addWidget(jump, 1)
            if history:
                remove = button("×", lambda key=item["id"]: self.remove_mark(key), "remove")
                remove.setAccessibleName(f"Remove {title}")
                remove.setToolTip(f"Remove {name}")
                line.addWidget(remove)
            self.entries[id(item)] = entry
            self.moments.insertWidget(position, entry)

    def visit(self, item):
        self.selected_cue = item if "kind" in item else None
        lead = 1500 if self.playing else 0
        self.seek(self.lesson.index_at(item["ms"] - lead))

    def checkpoint(self):
        try:
            self.lesson.checkpoint()
            return True
        except OSError:
            self.pause()
            self.update_controls()
            self.feedback.setText("Couldn’t save. Check the free space on this laptop.")
            return False

    def mark(self, action):
        self.more_actions.setChecked(False)
        self.show_actions()
        if action == "visible":
            self.set_locating(not self.video.locating)
            return
        self.record_mark(action)

    def locate(self, x, y):
        import ball_cues
        self.record_mark("visible", x=x, y=y, sample=ball_cues.sample(self.picture, x, y))

    def record_mark(self, action, **details):
        lesson = self.lesson
        cue = self.selected_cue
        if cue and lesson.index_at(cue["ms"]) != lesson.index:
            cue = None
        self.set_locating(False)
        if lesson.mark(action, cue=cue, **details):
            name = "Ball located" if action == "visible" else ACTIONS[action]
            self.edited(f"{stamp(lesson.ms)}   ·   {name}")
        else:
            self.feedback.setText("Already marked at this moment.")

    def remove_mark(self, mark_id):
        if self.lesson.remove(mark_id):
            self.edited("Mark removed")

    def undo_last(self):
        if self.lesson.undo():
            self.edited("Last change undone")

    def edited(self, message):
        self.update_controls()
        self.refresh_moments()
        self.feedback.setText(message)
        self.checkpoint()

    def finish_review(self):
        self.pause()
        self.lesson.finish()
        if self.lesson.done and self.checkpoint():
            self.review_rounds()

    def later(self):
        self.pause()
        if self.checkpoint():
            self.release()
            self.show_videos(self.videos, "Progress saved. Resume whenever you like.")

    def review_rounds(self):
        self.show_page(self.summary)
        clear(self.rows)
        for i, answer in enumerate(self.lesson.rounds):
            entry, line = card()
            line.addWidget(single(f"Round {i + 1}", "name"))
            line.addWidget(single(stamp(answer["end"] - 1), "note"))
            if not self.lesson.covered(answer["start"], answer["end"]):
                line.addWidget(single("Partial", "kicker"))
            line.addStretch()
            score = QSpinBox()
            score.setRange(0, 100000)
            score.setButtonSymbols(QAbstractSpinBox.ButtonSymbols.NoButtons)
            score.setAlignment(Qt.AlignmentFlag.AlignCenter)
            score.setFixedWidth(84)
            score.setValue(answer["score"])
            score.setEnabled(answer["ending"] != "skip")
            score.setAccessibleName(f"Round {i + 1} points")
            score.setSuffix(" pt")
            score.valueChanged.connect(lambda value, item=answer: self.edit(item, value))
            remove = button("−", score.stepDown, "step")
            add = button("+", score.stepUp, "step")
            remove.setEnabled(score.isEnabled())
            add.setEnabled(score.isEnabled())
            line.addLayout(row(remove, score, add))
            why = QComboBox()
            why.setMinimumWidth(146)
            why.setAccessibleName(f"Round {i + 1} ending")
            for key, text in ENDINGS.items():
                if key != "finish" or answer["ending"] == "finish":
                    why.addItem(text, key)
            why.setCurrentIndex(why.findData(answer["ending"]))
            why.currentIndexChanged.connect(lambda _, box=why, item=answer, controls=(remove, score, add):
                                            self.reclassify(item, box.currentData(), controls))
            line.addWidget(why)
            self.rows.addWidget(entry)
        self.refresh_summary()

    def edit(self, item, value):
        item.update(score=value, edited=True)
        self.refresh_summary()

    def reclassify(self, item, kind, controls):
        item.update(ending=kind, edited=True)
        for control in controls:
            control.setEnabled(kind != "skip")
        self.refresh_summary()

    def refresh_summary(self):
        rounds = [r for r in self.lesson.rounds if r["ending"] != "skip"]
        answers = [r for r in rounds if self.lesson.covered(r["start"], r["end"])]
        if answers:
            self.result.setText(plural(len(answers), "round") + " counted")
            self.explain.setText("Change anything you missed, or save now. You won’t have to watch again.")
            self.submit.setText("Save " + plural(len(answers), "round"))
        elif self.lesson.answers and any(
                a["round"] >= len(self.lesson.rounds) or self.lesson.rounds[a["round"]]["ending"] != "skip"
                for a in self.lesson.answers):
            self.result.setText("Your answers are ready")
            self.submit.setText("Save answers")
            self.explain.setText("No round totals this time. The moments you identified can still help.")
        else:
            self.result.setText("No clear rounds")
            self.submit.setText("Finish without examples")
            self.explain.setText("This recording will leave your list without teaching the referee.")
        if len(answers) < len(rounds):
            self.explain.setText("You skipped some footage. Totals marked Partial stay out of training.")

    def save(self):
        if not self.checkpoint():
            return
        self.busy("Saving and learning on this laptop…", lambda: learn(self.lesson), self.saved,
                  lambda: self.error("Couldn’t save. Your progress is on this laptop.", self.save))

    def saved(self, result):
        video = self.lesson.video
        self.release()
        notice = " ".join(filter(None, (result["status"], result["comparison"])))
        self.show_videos([v for v in self.videos if v != video], notice, result.get("details", ""))

    def release(self):
        self.pause()
        if self.lesson:
            self.lesson.close()
            self.lesson = None
            self.video.image = QImage()
            self.picture = None
            clear(self.moments)
            self.entries.clear()
            self.offered = []
            self.selected_cue = None
        if self.lock:
            self.lock.unlock()
            self.lock = None

    def closeEvent(self, event):
        if self.work:
            self.closing = True
            self.hide()
            event.ignore()
            return
        if self.lesson:
            self.checkpoint()
        self.release()
        event.accept()


def plural(count, word):
    return f"{count} {word}" + ("" if count == 1 else "s")


def run(preferred=None):
    app = QApplication.instance() or QApplication([])
    window = SessionWindow(preferred)
    window.showMaximized()
    return app.exec()
