"""A single next action for video practice, local scoring and referee selection."""
from datetime import datetime
import os
from pathlib import Path
import re

from PySide6.QtGui import QIcon
from PySide6.QtWidgets import QApplication, QMenu, QVBoxLayout, QWidget

import guided
from guided_ui import STYLE, TeachingWindow, Work, button, label, row
import storage


def library():
    """List saved names cheaply. Verify each model when the user opens it."""
    import train
    roots = []
    for path in train.vault().glob("*/receipt.json"):
        try:
            if not re.fullmatch("[a-f0-9]{64}", path.parent.name):
                continue
            data = train.read(path)
            if data["id"] == path.parent.name:
                roots.append((path.stat().st_mtime, path.parent, data))
        except (OSError, KeyError, TypeError, ValueError):
            continue
    selection = storage.ROOT / "selection.json"
    try:
        selected = train.read(selection) if selection.exists() else {}
        if not isinstance(selected, dict):
            selected = {}
    except (OSError, ValueError):
        selected = {}
    return sorted(roots, reverse=True), selected, selection.exists()


def inspect(path=None, *, resume=True):
    """Resume pending comparisons without fitting, testing or changing a selection."""
    entries, selected, has_selection = library()
    if resume and not path:
        root = next((r for _, r, _ in entries if selected.get("id") == r.name), None)
        if root:
            return entries, selected, has_selection, root
        if entries and entries[0][2].get("promising") and "final" not in entries[0][2]:
            return entries, selected, has_selection, entries[0][1]
    last = entries[0][2] if entries else {}
    previous = last.get("trainSources") if last.get("promising") is False else None
    return entries, selected, has_selection, guided.Queue(path, coach=True, prior_sources=previous)


def model_info(root):
    import train
    data = train.receipt(root)
    _, selected, _ = library()
    current = None
    if selected.get("id") == root.name and train.digest(root / "receipt.json") == selected.get("receipt"):
        current = selected.get("mode")
    name = data["name"]
    after = data.get("final", {}).get("model", data["validation"][name])
    before = data.get("final", {}).get("rules", data["rules"])
    result = (f"Missed points   {before.get('misses', 0)} → {after.get('misses', 0)}"
              f"      Extra points   {before.get('extras', 0)} → {after.get('extras', 0)}")
    if data["eligible"]:
        state = "active" if current == "active" else "approved"
    elif "final" in data or not data["promising"]:
        state = "keep"
    else:
        import annotations
        tests = {r["session"] for r in annotations.history() if r["action"] == "seal"
                 and r["seal"] in data["tests"] and r["split"] == "test"}
        if len(tests) < 2 or any(train.used(s).exists() and train.read(train.used(s))["model"] != root.name
                                 for s in tests):
            state = "practice"
        else:
            state = "shadow" if current == "shadow" else "candidate"
    return state, result


def files():
    return [*storage.RECORDINGS.glob("*.tracking.jsonl"), *storage.RECORDINGS.glob("*.zip")]


def compare(root):
    """Only called after the user explicitly agrees to spend the final sessions."""
    import train
    import manage
    selected = library()[1]
    train.final_test(root, files())
    if (selected.get("mode") == "shadow" and selected.get("id") == root.name
            and selected == library()[1]):
        manage.select(root, "shadow")  # Keep the new receipt in sync with the existing choice.
    return model_info(root)


def shadow_progress(root):
    import train
    train.receipt(root)
    try:
        return train.verify_shadow(root, files())["comparisons"]
    except ValueError as exc:
        missing = re.fullmatch(r"Need 100 eligible four-camera shadow comparisons, found (\d+)", str(exc))
        if missing:
            return int(missing[1])
        raise


def train_local():
    import train
    return train.fit()


def select(root, mode):
    import manage
    manage.select(root, mode)


class Coach(QWidget):
    def __init__(self, path=None):
        super().__init__()
        self.work = self.review = self.queue = self.root = None
        self.entries = []
        self.has_selection = self.closing = False
        self.setObjectName("window")
        self.setWindowTitle("Jonglage   /   Improve scoring")
        self.setWindowIcon(QIcon(str(Path(__file__).parent.parent / "public" / "ball.svg")))
        self.setStyleSheet(STYLE)
        self.resize(624, 392)
        main = QVBoxLayout(self)
        main.setContentsMargins(22, 18, 22, 20)
        main.setSpacing(14)
        self.menu = button("Saved referees", self.choose, "quiet")
        main.addLayout(row(label("Improve scoring", "title"), None, self.menu))
        card = QWidget()
        card.setObjectName("panel")
        content = QVBoxLayout(card)
        content.setContentsMargins(24, 19, 24, 19)
        content.setSpacing(12)
        self.caption = label("", "note")
        self.question = label("", "title")
        self.hint = label("")
        content.addWidget(self.caption)
        content.addWidget(self.question)
        content.addWidget(self.hint)
        content.addStretch()
        self.primary = button("", lambda: self.action(), "primary")
        self.secondary = button("", lambda: self.alternative(), "quiet")
        content.addLayout(row(self.primary, self.secondary, None))
        main.addWidget(card, 1)
        self.close_button = button("Done", self.close)
        main.addLayout(row(label("Your examples stay on this laptop.", "note"), None, self.close_button))
        self.load(path)

    def show_step(self, title, hint="", primary=None, secondary=None, caption=""):
        self.caption.setText(caption)
        self.caption.setVisible(bool(caption))
        self.question.setText(title)
        self.hint.setText(hint)
        self.hint.setVisible(bool(hint))
        self.menu.setVisible(bool(self.entries or self.has_selection) and not self.work)
        for widget, choice, name in ((self.primary, primary, "action"),
                                     (self.secondary, secondary, "alternative")):
            widget.setVisible(bool(choice))
            if choice:
                widget.setText(choice[0])
                setattr(self, name, choice[1])

    def background(self, title, function, done):
        if self.work:
            return
        self.work = Work(function)
        self.completed = done
        self.show_step(title)
        self.work.finished.connect(self.finish_work)
        self.work.start()

    def finish_work(self):
        work, self.work = self.work, None
        if self.closing:
            self.close()
        elif work.error:
            self.problem(work.error)
        else:
            self.completed(work.result)

    def problem(self, error):
        hint = "Keep playing with the current referee. You can try another clip later."
        if "missing" in error.lower() or "changed" in error.lower():
            hint = "A saved file is missing or changed. Restore it or start with another recording."
        elif "live" in error or "replay" in error:
            hint = "This game could not be reproduced reliably. Try a fresh round without manual corrections."
        elif "comparison" in error or "class" in error or "example" in error:
            hint = "Try another clip with both passes and repeat kicks."
        elif "budget" in error:
            hint = "The new referee takes too long on this laptop. Keep the standard rules."
        self.show_step("We couldn’t complete that check", hint, ("Check again", self.practice))

    def load(self, path=None, *, resume=True, saved=""):
        if self.queue:
            self.queue.close()
        self.queue = None
        def ready(result):
            self.entries, self.selected, self.has_selection, item = result
            if isinstance(item, Path):
                self.show_model(item)
                return
            self.queue = item
            info = item.plan.summary(bool(item.choices()))
            if path and info["available"]:
                self.watch()
                return
            stage = info["stage"]
            caption = saved or "Next step"
            if stage == "ready":
                self.show_step("Ready to compare scoring methods", "Train locally on your examples. Your live score stays unchanged.",
                               ("Compare methods", self.fit), caption=caption)
            elif info["available"]:
                self.show_step(info["title"], info["detail"], ("Watch clip", self.watch), caption=caption)
            elif stage == "wait":
                self.show_step(info["title"], info["detail"], caption=saved or "Your answers are saved")
            else:
                setup = bool(os.environ.get("JONGLAGE_DASHBOARD"))
                tip = item.notice or info["detail"]
                if stage in ("validation", "test"):
                    tip = "Use a separate play session. Restart Jonglage between sessions, then record two short rounds in one clip."
                elif not path and stage == "practice" and not item.plan.passed:
                    tip = "Play for 20 seconds. Jonglage will stop the recording and open your clip."
                if not setup:
                    tip += " Use Record a round under More ways to teach."
                self.show_step(info["title"], tip, ("Set up recording", lambda: QApplication.exit(23)) if setup else None,
                               caption=caption)
        self.background("Checking your examples…", lambda: inspect(path, resume=resume), ready)

    def practice(self):
        self.load(resume=False)

    def watch(self):
        self.review = TeachingWindow(self.queue)
        self.review.finished.connect(self.return_from_review)
        self.review.show()
        self.hide()

    def return_from_review(self, outcome):
        self.show()
        self.review.deleteLater()
        self.review = None
        self.load(resume=False, saved=outcome)

    def fit(self):
        self.background("Comparing scoring methods…", train_local, self.show_model)

    def choose(self):
        menu = QMenu(self)
        menu.addAction("Continue teaching", self.practice)
        if self.has_selection:
            menu.addAction("Restore standard rules", self.restore)
        if self.entries:
            menu.addSeparator()
        for stamp, root, data in self.entries:
            when = datetime.fromtimestamp(stamp).strftime("%d %b %Y, %H:%M")
            status = "Approved" if data.get("eligible") else "Comparison"
            item = menu.addAction(f"{when}    {status}    {data.get('name', '')}")
            item.triggered.connect(lambda checked=False, r=root: self.show_model(r))
        menu.exec(self.menu.mapToGlobal(self.menu.rect().bottomLeft()))
        menu.deleteLater()

    def show_model(self, root):
        self.root = root
        self.entries, self.selected, self.has_selection = library()
        self.background("Checking saved evidence…", lambda: model_info(root), self.result)

    def result(self, result):
        state, summary = result
        if state == "approved":
            self.show_step("The new referee passed", "Use it for Team play after you restart Jonglage?",
                           ("Use for Team play", lambda: self.change("active")), ("Keep current", self.close), summary)
        elif state == "active":
            self.show_step("Personal referee selected", "Changes take effect when Jonglage restarts.",
                           ("Restore standard rules", self.restore), caption=summary)
        elif state == "shadow":
            self.show_step("Compare while you play", "After restarting, play with four cameras and tracking on. The usual rules still score.",
                           ("Check progress", self.check), ("Stop comparing", self.restore), summary)
        elif state == "candidate":
            self.show_step("This referee is worth trying", "Compare in the background after a restart. Standard rules will keep score.",
                           ("Compare while playing", lambda: self.change("shadow")), caption=summary)
        elif state == "practice":
            self.show_step("Keep this for practice", "The final check needs fresh games set aside before training.",
                           ("Continue teaching", self.practice), caption=summary)
        else:
            self.show_step("Keep the current referee", "The comparison didn’t show a reliable improvement.",
                           ("Continue teaching", self.practice), caption=summary)

    def check(self):
        root = self.root
        def checked(count):
            if count < 100:
                self.show_step(f"{count} of 100 passes checked", "Play more Team rounds with four cameras and tracking on. Only finished recordings count.",
                               ("Check again", self.check), ("Stop comparing", self.restore))
            else:
                self.show_step("Ready for the final check", "This uses your reserved games once. You can decide whether to switch referees afterward.",
                               ("Run final check", self.evaluate), ("Later", self.close))
        self.background("Checking completed games…", lambda: shadow_progress(root), checked)

    def evaluate(self):
        root = self.root
        self.background("Testing on the reserved games…", lambda: compare(root), self.result)

    def change(self, mode):
        root = self.root
        def changed(_):
            self.has_selection = mode != "rules"
            if mode == "shadow":
                self.result(("shadow", "Saved for the next launch"))
            else:
                self.show_step("Standard rules selected" if mode == "rules" else "Personal referee selected",
                               "Restart Jonglage to apply this change.")
        self.background("Saving your choice…", lambda: select(root, mode), changed)

    def restore(self):
        self.show_step("Restore standard rules?", "This takes effect when you restart. Your examples stay here.",
                       ("Restore rules", lambda: self.change("rules")), ("Cancel", self.load))

    def closeEvent(self, event):
        if self.work:
            self.closing = True
            self.show_step("Finishing the current check…")
            event.ignore()
            return
        if self.queue:
            self.queue.close()
        event.accept()


def run(path=None):
    app = QApplication.instance() or QApplication([])
    window = Coach(path)
    window.show()
    return app.exec()
