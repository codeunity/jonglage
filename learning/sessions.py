"""The Teaching window. Pick a video, count along once, then learn locally."""
from datetime import datetime
import os
from pathlib import Path
import time

from PySide6.QtCore import QLockFile, Qt, QTimer, Signal
from PySide6.QtGui import QIcon, QImage
from PySide6.QtWidgets import (QAbstractSpinBox, QApplication, QComboBox, QFrame, QHBoxLayout, QLayout,
                               QProgressBar, QScrollArea, QSizePolicy, QSpinBox, QStackedWidget,
                               QVBoxLayout, QWidget)

from guided_ui import STYLE, Video, Work, button, label, row
from session_review import ENDINGS, Lesson, draft
import storage
import video_library


THEME = STYLE + """
QLabel#heading { font-size: 30px; font-weight: 700; }
QLabel#kicker { font-size: 14px; color: #ffae67; font-weight: 600; }
QLabel#success { font-size: 16px; color: #64dea7; font-weight: 600; }
QLabel#name { font-size: 17px; font-weight: 600; }
QLabel#number { font-size: 48px; font-weight: 700; }
QWidget#panel[question="true"] { background: #211e1a; border: 1px solid #995325; }
QLabel#task { font-size: 22px; font-weight: 700; }
QFrame#choice, QFrame#next { border-radius: 12px; background: #151b23; border: 1px solid #222b35; }
QFrame#next { border: 1px solid #854614; background: #201c19; }
QPushButton#primary, QPushButton#end { padding: 9px 16px; }
QPushButton#point { background: #ff780d; color: #100d0b; border: none; font-size: 24px;
                     min-height: 60px; font-weight: 700; }
QPushButton#point:hover { background: #ff9547; }
QPushButton#point:pressed { background: #e26300; }
QPushButton#point:disabled { background: #443426; color: #ae8b70; }
QPushButton#still { font-size: 17px; min-height: 58px; background: #302922; border: 1px solid #995325; }
QPushButton#still:hover { background: #443426; }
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


QUESTIONS = {
    "touch": ("Was that a point?", "The lift is free. The first kick after it counts.",
              [("First kick or pass  +1", "new"), ("Same player again", "repeat"),
               ("Opening lift", "lift"), ("No touch", "none"), ("Face or groin hit…", "parts")]),
    "upper": ("What did it hit?", "Look at the high point of the ball’s path.",
              [("Ceiling", "ceiling"), ("Hand or catch", "hand"), ("Header", "head"),
               ("Face hit", "face"), ("Nothing", "none")]),
    "body": ("What hit the ball?", "Choose the part of the player that touched it.",
             [("Foot", "foot"), ("Knee or thigh", "knee"), ("Header", "head"),
              ("Face, groin or other…", "parts"), ("No player touched it", "none")]),
    "face": ("Where did it hit?", "Was it a hit in the face or a header?",
             [("Face hit", "face"), ("Header", "head"), ("Other body contact", "body"),
              ("No player touched it", "none")]),
    "groin": ("Where did it hit?", "Check whether the ball hit the groin, leg or foot.",
              [("Groin hit", "groin"), ("Knee or thigh", "knee"), ("Foot", "foot"),
               ("Other body contact", "body"), ("No player touched it", "none")]),
    "ball": ("Where’s the ball?", "Click the centre of the ball in any clear camera view.",
             [("Ball isn’t visible", "hidden")]),
}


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
            self.intro.setText("Count as you watch. The video will pause when it needs your help.")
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
        layout.addLayout(row(self.title, None, self.later_button))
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
        self.progress = QProgressBar()
        self.progress.setTextVisible(False)
        watch.addWidget(self.progress)
        self.play = button("Pause", self.toggle)
        self.play.setMinimumWidth(112)
        self.speed = button("½ speed", self.change_speed)
        self.speed.setCheckable(True)
        self.hit = button("Face or groin hit", self.mark_hit, "quiet")
        self.clock = single("", "note")
        watch.addLayout(row(self.play, self.speed, self.hit, None, self.clock))
        self.side = side = QWidget()
        side.setObjectName("panel")
        side.setFixedWidth(316)
        # Replacing a question must not resize the window as the new controls
        # are shown and the previous ones are retired.
        side.setSizePolicy(QSizePolicy.Policy.Fixed, QSizePolicy.Policy.Ignored)
        side.setMinimumHeight(500)
        body.addWidget(side)
        rail = QVBoxLayout(side)
        rail.setSizeConstraint(QLayout.SizeConstraint.SetNoConstraint)
        rail.setContentsMargins(17, 18, 17, 16)
        rail.setSpacing(10)
        self.round = single("", "kicker")
        self.task = single("", "task")
        self.tip = label("", "note")
        self.tip.setMinimumHeight(44)
        rail.addWidget(self.round)
        rail.addWidget(self.task)
        rail.addWidget(self.tip)
        rail.addStretch()
        self.count = single("0", "number")
        self.count.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.minus = button("−", lambda: self.correct(-1))
        self.plus = button("+", lambda: self.correct(1))
        rail.addLayout(row(self.minus, self.count, self.plus))
        self.add = button("+1 point", self.point, "point")
        rail.addWidget(self.add)
        self.resume = button("Still playing", lambda: self.answer("still"), "still")
        self.resume.hide()
        rail.addWidget(self.resume)
        self.ends = single("When the round ends", "note")
        rail.addWidget(self.ends)
        self.drop = button("Ball dropped", lambda: self.end("floor"), "end")
        self.hand = button("Hand touch", lambda: self.end("hand"), "end")
        for control in (self.drop, self.hand):
            rail.addWidget(control)
        self.undo = button("Undo", self.undo_last, "quiet")
        self.other = button("Other reset", lambda: self.end("other"), "quiet")
        self.skip = button("Skip round", lambda: self.end("skip"), "quiet")
        under = row(self.undo, None, self.other, self.skip)
        under.setSpacing(0)
        rail.addLayout(under)
        self.feedback = label("", "success")
        self.feedback.setMinimumHeight(23)
        rail.addWidget(self.feedback)
        self.options = []
        for i in range(5):
            choice = button("", lambda n=i: self.answer(self.options[n].value), "end")
            choice.hide()
            self.options.append(choice)
            rail.addWidget(choice)
        self.unsure = button("Can’t tell", lambda: self.answer("skip"), "quiet")
        self.unsure.hide()
        rail.addWidget(self.unsure)
        rail.addStretch()

    def ready(self, lesson):
        self.lesson = lesson
        if self.closing:
            return
        if lesson.done:
            self.review_rounds()
            return
        self.pages.setCurrentWidget(self.player)
        self.title.setText(when(lesson.video))
        self.progress.setRange(0, lesson.media.duration)
        self.speed.setChecked(lesson.video.timed)
        if not self.display():
            return
        if not lesson.prompt:
            self.playing = True
            self.schedule(1000)
        self.update_cue()

    def display(self):
        lesson = self.lesson
        try:
            self.picture = lesson.frame()
            self.video.show_frame(self.picture)
        except Exception:
            self.pause()
            self.error("Playback stopped. Your saved rounds are safe.", self.later)
            return False
        self.progress.setValue(lesson.ms)
        self.clock.setText(f"{stamp(lesson.display_ms)} / {stamp(lesson.media.duration)}")
        return True

    def change_speed(self):
        if self.playing:
            self.schedule(0)

    def schedule(self, delay):
        self.deadline = time.monotonic() + delay / 1000
        self.timer.start(delay)

    def advance(self):
        lesson = self.lesson
        if not self.playing or not lesson:
            return
        if lesson.last:
            self.pause()
            lesson.finish()
            self.checkpoint()
            self.review_rounds()
            return
        before = lesson.ms
        lesson.advance()
        if not self.display():
            return
        if before < lesson.start <= lesson.ms:
            self.update_cue()
        if lesson.prompt:
            self.pause()
            self.checkpoint()
            self.update_cue()
            return
        if lesson.checkpoint_due and not self.checkpoint():
            return
        delta = (lesson.ms - before) * (2 if self.speed.isChecked() else 1)
        if lesson.last:
            delta = max(delta, 900)
        now = time.monotonic()
        self.deadline = max(self.deadline + delta / 1000, now - .1)
        self.timer.start(max(1, round(1000 * (self.deadline - now))))

    def pause(self):
        self.playing = False
        self.timer.stop()

    def toggle(self):
        if self.lesson.prompt:
            return
        if self.playing:
            self.pause()
            self.checkpoint()
            self.update_cue()
        else:
            self.continue_round()

    def continue_round(self):
        self.playing = True
        self.update_cue()
        self.schedule(80)

    def update_cue(self):
        lesson = self.lesson
        prompt = bool(lesson.prompt)
        kind = lesson.prompt["kind"] if prompt else None
        asking = kind in QUESTIONS
        self.video.locating = kind == "ball"
        self.video.setCursor(Qt.CursorShape.CrossCursor if kind == "ball" else
                             Qt.CursorShape.ArrowCursor if prompt else Qt.CursorShape.PointingHandCursor)
        self.speed.setVisible(not prompt)
        self.hit.setVisible(not prompt)
        self.hit.setEnabled(lesson.start <= lesson.ms)
        for widget in (self.count, self.drop, self.hand, self.ends, self.undo, self.feedback):
            widget.setVisible(not asking)
        for option in self.options:
            option.hide()
        self.unsure.setVisible(asking)
        self.unsure.setText("Cancel" if asking and lesson.prompt.get("manual")
                            and not lesson.prompt.get("confirmed") else "Can’t tell")
        moment = f"   ·   Paused at {stamp(lesson.display_ms)}" if prompt else ""
        self.round.setText(f"Round {len(lesson.rounds) + 1}{moment}")
        self.count.setText(str(lesson.current["score"]))
        if self.side.property("question") != prompt:
            self.side.setProperty("question", prompt)
            self.side.style().unpolish(self.side)
            self.side.style().polish(self.side)
            self.side.update()
        self.play.setText("Pause" if self.playing else "Continue")
        self.play.setVisible(not prompt)
        self.add.setVisible(not prompt)
        self.add.setEnabled(lesson.start <= lesson.ms)
        self.minus.setEnabled(lesson.current["score"] > 0)
        self.plus.setEnabled(lesson.start <= lesson.ms)
        self.drop.setEnabled(lesson.start <= lesson.ms)
        self.hand.setEnabled(lesson.start <= lesson.ms)
        self.resume.setVisible(kind == "reset")
        self.minus.setVisible(not self.playing and not asking)
        self.plus.setVisible(not self.playing and not asking)
        self.ends.setText("How did it end?" if prompt else "When the round ends")
        self.undo.setEnabled(lesson.can_undo)
        self.skip.setVisible(not self.playing and not asking)
        self.skip.setEnabled(lesson.start <= lesson.ms)
        self.other.setVisible(not self.playing and not asking)
        self.other.setEnabled(lesson.start <= lesson.ms)
        if asking:
            title, tip, options = QUESTIONS[kind]
            if lesson.prompt.get("confirmed"):
                tip = "A new pass counts. A repeat or the opening lift scores zero."
                options = [("New point  +1", "new"), *options[1:3]]
            elif lesson.prompt.get("parts"):
                title, tip = "Where did it hit?", "Choose what you saw. This won’t end the round."
                options = [("Face hit", "face"), ("Groin hit", "groin")]
                if not lesson.prompt.get("manual"):
                    options.append(("Other body contact", "body"))
            if kind in ("body", "face", "groin") and lesson.prompt["counted"]:
                tip = "You’ve counted it already. Which part made contact?"
                options = [(name, value) for name, value in options if value != "none"]
            self.task.setText(title)
            self.tip.setText(tip)
            for widget, (name, value) in zip(self.options, options):
                widget.setText(name)
                widget.value = value
                widget.show()
        elif prompt:
            self.task.setText("Did the round end?")
            self.tip.setText("Check the count, then choose what happened.")
        elif self.playing:
            self.task.setText("Count the points")
            self.tip.setText("Tap +1 for each point. Skip the lift and repeat kicks.")
        else:
            self.task.setText("Paused")
            self.tip.setText("Adjust the count or mark how the round ended.")
        if lesson.rounds:
            r = lesson.rounds[-1]
            score = "skipped" if r["ending"] == "skip" else plural(r["score"], "point")
            self.feedback.setText(f"Round {len(lesson.rounds)} saved  ·  {score}")
        else:
            self.feedback.setText("")

    def checkpoint(self):
        try:
            self.lesson.checkpoint()
            return True
        except OSError:
            self.pause()
            self.update_cue()
            self.feedback.setText("Couldn’t save. Check the free space on this laptop.")
            return False

    def point(self):
        self.lesson.point()
        self.update_cue()

    def mark_hit(self):
        self.lesson.mark_hit()
        if self.lesson.prompt:
            self.pause()
            self.checkpoint()
            self.update_cue()
        else:
            self.feedback.setText("Hit already marked.")

    def locate(self, x, y):
        import ball_cues
        self.answer("visible", x=x, y=y, sample=ball_cues.sample(self.picture, x, y))

    def answer(self, value, **details):
        self.lesson.answer(value, **details)
        if self.checkpoint():
            if self.lesson.prompt:
                self.update_cue()
            else:
                self.continue_round()
                if value in ("face", "groin"):
                    self.feedback.setText(f"{value.capitalize()} hit marked")

    def correct(self, delta):
        self.lesson.correct(max(0, self.lesson.current["score"] + delta))
        self.update_cue()

    def undo_last(self):
        self.lesson.undo()
        if self.checkpoint():
            self.update_cue()

    def end(self, kind):
        if self.lesson.end(kind) and self.checkpoint():
            self.continue_round()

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
        answers = [r for r in self.lesson.rounds if r["ending"] != "skip"]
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
