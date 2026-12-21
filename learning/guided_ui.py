"""Mouse-first teaching. Qt draws the controls at the monitor's own scale."""
import os
from pathlib import Path

from PySide6.QtCore import Qt, QThread, QTimer, Signal
from PySide6.QtGui import QIcon, QImage, QPainter
from PySide6.QtWidgets import (QApplication, QGridLayout, QHBoxLayout, QLabel,
                               QMenu, QPushButton, QScrollArea, QSizePolicy, QSlider,
                               QSpinBox, QStackedWidget, QVBoxLayout, QWidget)


STYLE = """
QWidget { font: 15px "Segoe UI"; color: #f7f9fa; }
QWidget#window, QMenu { background: #0c1116; }
QWidget#panel { background: #151b23; border-radius: 14px; }
QLabel#title { font-size: 22px; font-weight: 700; }
QLabel#note { color: #bcc6d1; }
QLabel#score { font-size: 24px; font-weight: 700; color: #64dea7; }
QPushButton, QMenu { border: 1px solid #39424c; border-radius: 9px; }
QPushButton { background: #21262d; font-weight: 600; padding: 6px 10px; min-height: 24px; }
QPushButton:hover, QMenu::item:selected { background: #354352; }
QPushButton:checked { background: #55290a; color: #ffae67; border-color: #b55f22; }
QPushButton:disabled { color: #78838e; border-color: #27313a; background: #1c232b; }
QPushButton#primary:enabled { color: #100d0b; background: #ff760d; border: 1px solid #ff9444; }
QPushButton#primary:enabled:hover { background: #ff9646; }
QPushButton#large { font-size: 25px; padding: 14px; min-width: 32px; }
QPushButton#quiet { background: transparent; border: 0; color: #d3dae2; }
QPushButton#quiet:hover { background: #263341; color: white; }
QPushButton:pressed { background: #56351b; }
QMenu::item { padding: 9px 16px; }
QSpinBox { background: #0c1116; font-size: 28px; font-weight: 700;
           border: 1px solid #39424c; border-radius: 9px; padding: 6px; }
QSlider::groove:horizontal { height: 5px; background: #36414c; border-radius: 2px; }
QSlider::sub-page:horizontal { background: #ff760d; border-radius: 2px; }
QSlider::handle:horizontal { background: #ffffff; width: 16px; margin: -6px 0; border-radius: 8px; }
QScrollArea { border: none; background: transparent; }
QScrollBar:vertical { width: 10px; background: #151b23; }
QScrollBar::handle:vertical { min-height: 28px; background: #566473; border-radius: 5px; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
"""


def open_guide(tool):
    """Keep the dashboard connected when a check leads straight into a lesson."""
    app = QApplication.instance()
    if tool in ("guided", "coach") and os.getenv("JONGLAGE_DASHBOARD"):
        from sessions import SessionWindow
        window = SessionWindow()
    elif tool == "coach":
        from coach import Coach
        window = Coach()
    elif tool == "guided":
        import guided
        window = TeachingWindow(guided.Queue())
    elif tool == "balls":
        from ball_guide import BallGuide
        window = BallGuide()
    elif tool == "check-vision":
        from experiment_guide import CheckWindow
        window = CheckWindow("vision")
    else:
        raise ValueError("Unknown lesson")
    app.current_guide = window
    window.show()


def button(text, action, style=""):
    widget = QPushButton(text)
    widget.setObjectName(style)
    widget.setCursor(Qt.CursorShape.PointingHandCursor)
    widget.clicked.connect(lambda: action())
    return widget


def label(text="", style=""):
    widget = QLabel(text)
    widget.setObjectName(style)
    widget.setTextFormat(Qt.TextFormat.PlainText)
    widget.setWordWrap(True)
    return widget


def row(*widgets):
    line = QHBoxLayout()
    line.setSpacing(8)
    for widget in widgets:
        if widget is None:
            line.addStretch()
        else:
            line.addWidget(widget)
    return line


class Video(QWidget):
    """Keep the original pixels across resizes. Scale exactly once during paint."""
    clicked = Signal()

    def __init__(self):
        super().__init__()
        self.image = QImage()
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)

    def show_frame(self, bgr):
        h, w = bgr.shape[:2]
        self.image = QImage(bgr.data, w, h, bgr.strides[0], QImage.Format.Format_BGR888).copy()
        self.update()

    def image_rect(self):
        target = self.image.rect()
        target.setSize(target.size().scaled(self.size(), Qt.AspectRatioMode.KeepAspectRatio))
        target.moveCenter(self.rect().center())
        return target

    def paintEvent(self, event):
        with QPainter(self) as painter:
            painter.fillRect(self.rect(), Qt.GlobalColor.black)
            painter.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
            painter.drawImage(self.image_rect(), self.image)

    def mousePressEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            self.clicked.emit()


class Timeline(QSlider):
    """Click anywhere or drag to a frame, without stepping by pages."""
    def mousePressEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            self.setSliderDown(True)
            self.mouseMoveEvent(event)

    def mouseMoveEvent(self, event):
        if self.isSliderDown():
            self.setValue(round(self.maximum() * (event.position().x() - 8) / max(1, self.width() - 16)))

    def mouseReleaseEvent(self, event):
        self.setSliderDown(False)


class Work(QThread):
    """Opening a long recording can involve decompression and a full video probe."""
    def __init__(self, function):
        super().__init__()
        self.function = function
        self.error = None

    def run(self):
        try:
            self.result = self.function()
        except Exception as exc:
            self.error = str(exc) or "The video could not be read."


def seconds(ms):
    return f"{ms // 60000}:{ms // 1000 % 60:02}.{ms // 100 % 10}"


class TeachingWindow(QWidget):
    finished = Signal(str)

    def __init__(self, queue):
        super().__init__()
        self.queue = queue
        self.i = 0
        self.index = 0
        self.clip = self.work = None
        self.outcome = ""
        self.reserved = False
        self.timer = QTimer(self)
        self.timer.setSingleShot(True)
        self.timer.timeout.connect(self.advance)
        self.setObjectName("window")
        self.setWindowTitle("Jonglage   /   Teach from video")
        self.setWindowIcon(QIcon(str(Path(__file__).parent.parent / "public" / "ball.svg")))
        self.setStyleSheet(STYLE)
        # Fit a native-size frame on larger screens, allowing for the controls.
        scale = self.screen().devicePixelRatio()
        self.resize(max(1240, round(1280 / scale) + 394), max(710, round(720 / scale) + 178))
        self.resize(self.size().boundedTo(self.screen().availableSize() * .94))
        main = QVBoxLayout(self)
        main.setContentsMargins(18, 12, 18, 18)
        main.setSpacing(14)
        self.change = button("Change video", self.choose)
        self.skip = button("Skip", self.skip_video, "quiet")
        self.title = label("Teach from video", "title")
        main.addLayout(row(self.title, None, self.change, self.skip))
        self.pages = QStackedWidget()
        main.addWidget(self.pages, 1)

        message = QWidget()
        info = QVBoxLayout(message)
        info.setAlignment(Qt.AlignmentFlag.AlignCenter)
        info.setSpacing(18)
        self.heading = label("", "title")
        self.detail = label("", "note")
        for item in (self.heading, self.detail):
            item.setMaximumWidth(540)
            item.setAlignment(Qt.AlignmentFlag.AlignCenter)
            info.addWidget(item)
        self.more = button("Another clip", lambda: self.open_video(0))
        self.confirm = button("Yes, separate session", self.begin, "primary")
        self.record = button("Set up a recording", lambda: QApplication.exit(23), "primary")
        self.done = button("Done", self.close, "primary")
        info.addLayout(row(None, self.more, self.confirm, self.record, self.done, None))
        self.pages.addWidget(message)

        self.pages.addWidget(self.review_page())
        if self.queue.notice:
            self.message("Choose another video" if self.queue.choices() else "No clips to review",
                         self.queue.notice)
        else:
            self.open_video(0)

    def review_page(self):
        review = QWidget()
        body = QHBoxLayout(review)
        body.setContentsMargins(0, 0, 0, 0)
        body.setSpacing(16)
        player = QVBoxLayout()
        self.video = Video()
        self.video.clicked.connect(self.toggle)
        player.addWidget(self.video, 1)
        self.seek = Timeline(Qt.Orientation.Horizontal)
        self.seek.setCursor(Qt.CursorShape.PointingHandCursor)
        self.seek.setMinimumHeight(26)
        self.seek.sliderPressed.connect(self.pause)
        self.seek.valueChanged.connect(self.jump)
        self.timestamp = label("", "note")
        self.timestamp.setWordWrap(False)
        player.addLayout(row(self.seek, self.timestamp))
        self.play = button("Play", self.toggle, "primary")
        self.play.setMinimumWidth(84)
        self.previous = button("‹ Frame", lambda: self.jump(self.i - 1))
        self.next = button("Frame ›", lambda: self.jump(self.i + 1))
        self.slow = button("½ speed", lambda: None)
        self.slow.setCheckable(True)
        player.addLayout(row(self.play, self.previous, self.next, None, self.slow))
        body.addLayout(player, 1)
        body.addWidget(self.side_panel())
        return review

    def side_panel(self):
        rail = QScrollArea()
        rail.setWidgetResizable(True)
        rail.setFixedWidth(342)
        panel = QWidget()
        panel.setObjectName("panel")
        rail.setWidget(panel)
        box = QVBoxLayout(panel)
        box.setContentsMargins(18, 18, 18, 18)
        box.setSpacing(10)
        self.question = label("", "title")
        self.guide = label("", "note")
        box.addWidget(self.question)
        box.addWidget(self.guide)

        self.touches = QWidget()
        marks = QVBoxLayout(self.touches)
        marks.setContentsMargins(0, 0, 0, 0)
        marks.setSpacing(8)
        self.players = QGridLayout()
        for column in range(3):
            self.players.setColumnStretch(column, 1)
        self.add = button("+ Player", self.add_player)
        marks.addLayout(self.players)
        marks.addLayout(row(*[button(text, lambda k=kind: self.mark(k)) for text, kind in
                              (("Lift", "lift"), ("Hand", "hand"), ("Floor", "floor"))]))
        self.score = label("", "score")
        self.undo = button("Undo", self.undo_mark)
        marks.addLayout(row(self.score, None, self.undo))
        self.last = label("", "note")
        marks.addWidget(self.last)
        box.addWidget(self.touches)
        self.counter = QWidget()
        count = QHBoxLayout(self.counter)
        count.setContentsMargins(0, 10, 0, 10)
        self.total = QSpinBox()
        self.total.setRange(0, 100000)
        self.total.setButtonSymbols(QSpinBox.ButtonSymbols.NoButtons)
        self.total.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.total.setMinimumHeight(50)
        self.total.valueChanged.connect(self.update_save)
        self.minus = button("−", self.total.stepDown, "large")
        self.plus = button("+", self.total.stepUp, "large")
        count.addWidget(self.minus)
        count.addWidget(self.total, 1)
        count.addWidget(self.plus)
        box.addWidget(self.counter)
        box.addStretch()
        self.prompt = label("", "note")
        self.save = button("Save", self.save_clip, "primary")
        self.switch = button("", self.switch_mode, "quiet")
        box.addWidget(self.prompt)
        box.addWidget(self.save)
        box.addWidget(self.switch)
        return rail

    def message(self, heading, detail="", more=False):
        self.pages.setCurrentIndex(0)
        self.heading.setText(heading)
        self.detail.setText(detail)
        self.detail.setVisible(bool(detail))
        self.more.setVisible(more)
        self.confirm.hide()
        self.record.setVisible(not self.work and not self.queue.choices() and not self.queue.count
                               and bool(os.getenv("JONGLAGE_DASHBOARD")))
        self.done.setVisible(self.work is None)
        self.change.setVisible(self.work is None and bool(self.queue.choices()) and not more)
        self.skip.hide()

    def background(self, text, function, callback):
        self.pause()
        self.work = Work(function)
        self.completed = callback
        self.message(text)
        self.work.finished.connect(self.finish_work)
        self.work.start()

    def finish_work(self):
        work, self.work = self.work, None
        if work is None:
            return  # The window closed while this signal was queued.
        if work.error:
            if self.clip is None:
                self.message("Couldn’t open this clip", "Choose another video or record a fresh Team round.")
            elif "timing" in work.error:
                self.message("The camera timing was unclear", "Nothing was reserved. Try another clip.")
            elif "changed" in work.error or "reserved" in work.error:
                self.message("This clip changed", "Reopen the guide to pick a different clip.")
            else:
                self.message("Couldn’t save this clip", "Check the free space on this laptop and try again.")
            return
        self.completed(work.result)

    def choose(self):
        self.pause()
        menu = QMenu(self)
        for i, choice in enumerate(self.queue.choices()):
            action = menu.addAction(choice.replace("&", "&&"))
            action.setEnabled(self.pages.currentIndex() == 0 or i != self.index)
            action.triggered.connect(lambda checked=False, n=i: self.open_video(n))
        menu.exec(self.change.mapToGlobal(self.change.rect().bottomLeft()))
        menu.deleteLater()

    def skip_video(self):
        if len(self.queue.choices()) <= 1:
            self.close()
            return
        self.queue.skip(self.index)
        self.open_video(0)

    def open_video(self, index):
        self.index = index
        self.clip = None
        if not self.queue.choices():
            self.message("No clips to review", "Record a Team game with Video only, then come back here.")
            return
        self.background("Opening your clip…", lambda: self.queue.open(index), self.ready)

    def ready(self, clip):
        self.clip = clip
        self.reserved = clip.purpose in ("validation", "test")
        if self.reserved:
            purpose = "the final check" if clip.purpose == "test" else "a comparison"
            self.message("Was this a separate play session?",
                         f"{clip.recorded}. Only use this clip if it was a different game session from your other reviews. "
                         f"It will be set aside for {purpose}.")
            self.confirm.show()
            self.done.hide()
            self.change.setVisible(len(self.queue.choices()) > 1)
            self.skip.show()
            return
        self.begin()

    def begin(self):
        clip = self.clip
        self.title.setText("Watch again" if clip.repeat else "Teach from video")
        self.pages.setCurrentIndex(1)
        self.change.setVisible(len(self.queue.choices()) > 1)
        self.skip.setVisible(self.queue.coach or len(self.queue.choices()) > 1)
        self.slow.setChecked(clip.timed)
        self.reached_end = False
        self.i = 0
        self.total.setValue(0)
        self.seek.blockSignals(True)
        self.seek.setMaximum(len(clip.times) - 1)
        self.seek.blockSignals(False)
        self.seek.setToolTip(self.queue.choices()[self.index])
        self.add.setVisible(True)
        self.players.removeWidget(self.add)
        while self.players.count():
            self.players.takeAt(0).widget().deleteLater()
        for _ in range(2):
            self.add_player()
        self.show_mode(clip.timed)
        self.jump(0)

    def add_player(self):
        self.players.removeWidget(self.add)
        i = self.players.count()
        item = button(f"Player {i + 1}", lambda: self.mark("legal", i + 1))
        self.players.addWidget(item, i // 3, i % 3)
        self.add.setVisible(i < 8)
        if i < 8:
            self.players.addWidget(self.add, (i + 1) // 3, (i + 1) % 3)

    def switch_mode(self):
        self.pause()
        if self.timed:
            self.total.setValue(self.clip.score)
        self.show_mode(not self.timed)

    def show_mode(self, timed):
        self.timed = timed
        self.previous.setVisible(timed)
        self.next.setVisible(timed)
        self.touches.setVisible(timed)
        self.counter.setVisible(not timed)
        self.switch.setVisible(self.clip.timed and not self.reserved)
        self.switch.setText("Enter just the score" if timed else "Back to touches")
        if timed:
            self.question.setText("Who kicked the ball?")
            self.guide.setText("Click a player at each kick. Repeat kicks count automatically as zero.")
            self.refresh_marks()
        else:
            self.question.setText("How many points?")
            self.guide.setText("Click + for each point as you watch, or type the score. Skip the lift and repeat kicks.")
        self.update_save()

    def update_save(self):
        self.save.setEnabled(self.reached_end)
        prompt = "Play the clip to begin." if self.i == 0 and not self.timer.isActive() else "Watch to the end to save."
        action = "Save touches" if self.timed else "Save score"
        if self.reached_end:
            if self.timed:
                prompt = "All touches clear in the laptop view?" if self.clip.events else (
                    "No touches and a clear laptop view?")
                action = "Yes, save touches" if self.clip.events else "Yes, save zero touches"
                if self.reserved:
                    prompt += " This answer is final."
            else:
                prompt = ""
                action = f"Save {self.total.value()} point" + ("" if self.total.value() == 1 else "s")
        self.prompt.setVisible(bool(prompt))
        self.prompt.setText(prompt)
        self.save.setText(action)

    def pause(self):
        self.timer.stop()
        self.play.setText("Play")

    def toggle(self):
        if self.timer.isActive():
            self.pause()
        elif self.i == len(self.clip.times) - 1:
            self.show_frame(0, True)
        else:
            self.schedule_frame()

    def jump(self, index):
        self.show_frame(index, False)

    def advance(self):
        self.show_frame(self.i + 1, True)

    def show_frame(self, index, play):
        self.pause()
        times = self.clip.times
        self.i = max(0, min(index, len(times) - 1))
        try:
            self.video.show_frame(self.clip.frame(self.i))
        except Exception as exc:
            self.message("Couldn’t read this frame", str(exc))
            return
        self.seek.blockSignals(True)
        self.seek.setValue(self.i)
        self.seek.blockSignals(False)
        self.timestamp.setText(f"{seconds(times[self.i])} / {seconds(times[-1])}")
        self.previous.setEnabled(self.i > 0)
        self.next.setEnabled(self.i < len(times) - 1)
        if self.i == len(times) - 1:
            self.reached_end = True
            self.update_save()
            self.play.setText("Replay")
        elif play:
            self.schedule_frame()

    def schedule_frame(self):
        self.play.setText("Pause")
        delay = self.clip.times[self.i + 1] - self.clip.times[self.i]
        self.timer.start(max(1, round(delay * (2 if self.slow.isChecked() else 1))))
        if not self.reached_end:
            self.prompt.setText("Watch to the end to save.")

    def mark(self, kind, player=None):
        self.clip.mark(self.i, kind, player)
        self.refresh_marks()

    def undo_mark(self):
        self.clip.undo()
        self.refresh_marks()

    def refresh_marks(self):
        score = self.clip.score
        self.score.setText(f"{score} point" + ("" if score == 1 else "s"))
        events = self.clip.events
        self.undo.setEnabled(bool(events))
        if events:
            event = next((e for e in events if e["ms"] == self.clip.times[self.i]), events[-1])
            descriptions = {"lift": "Lift", "floor": "Floor", "hand": "Hand",
                            "legal": f"Player {event['player']} · +1",
                            "repeat": f"Player {event['player']} · repeat"}
            self.last.setText(f"{seconds(event['ms'])}   {descriptions[event['kind']]}")
        else:
            self.last.setText("Use Lift for the opening move.")
        self.update_save()

    def save_clip(self):
        total = None if self.timed else self.total.value()
        self.background("Saving on this laptop…", lambda: self.clip.save(total=total), self.saved)

    def saved(self, detail):
        self.clip = None
        if self.queue.coach:
            self.outcome = detail
            self.close()
            return
        self.message("All done", detail, bool(self.queue.choices()))

    def closeEvent(self, event):
        self.pause()
        if self.work:
            self.work.wait()
            self.work = None
        self.queue.close()
        self.finished.emit(self.outcome)
        event.accept()


def run(queue):
    app = QApplication.instance() or QApplication([])
    window = TeachingWindow(queue)
    window.show()
    return app.exec()
