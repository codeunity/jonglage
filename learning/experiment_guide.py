"""Mouse-only checks. Nothing here writes labels, changes settings or promotes a model."""
from dataclasses import dataclass
from datetime import datetime
import os
from pathlib import Path
import shutil
from zipfile import BadZipFile

from PySide6.QtCore import QLockFile, Qt
from PySide6.QtGui import QIcon
from PySide6.QtWidgets import (QApplication, QMenu, QProgressBar, QScrollArea,
                               QVBoxLayout, QWidget)

import annotations
from guided_ui import STYLE, Work, button, label, open_guide, row
import storage


@dataclass(frozen=True)
class Result:
    title: str
    note: str
    details: str = ""
    next_tool: str = ""


CHECKS = {
    "vision": ("Finding the ball", "Compare ways of finding the ball in the photos you marked.",
               "Check photos"),
    "replay": ("Gaps in replay", "How well can Jonglage fill gaps in the ball’s path?",
               "Check replays"),
    "totals": ("Score totals", "Compare your video counts with the referee’s totals.", "Check totals"),
    "contacts": ("Players and fouls", "Check how well Jonglage distinguishes players, kicks, hands and the floor.",
                 "Check contacts"),
    "proposals": ("Missed touches", "See if the referee noticed the touches you marked.", "Check touches"),
    "timing": ("Camera timing", "Look for late or repeated frames in a practice clip. Audio stays off.",
               "Check timing"),
    "parity": ("Replay accuracy", "See if the referee makes the same decisions when a game is played back.",
               "Compare decisions"),
    "demo": ("Learning together", "Try learning across two imaginary devices using made-up numbers.",
             "Try the demo"),
}
FOLLOWUP = {"balls": "Mark a photo", "guided": "Review a clip", "coach": "Improve scoring",
            "photos": "Set up photos"}


def _session(record):
    # Browser tracking clocks are relative to the browser's own startup.
    stamp = record.get("recordedAt", record["startAt"])
    return record.get("sessionStartAt"), datetime.fromtimestamp(stamp / 1000).date()


def _related(a, b):
    # Older captures have no app start stamp. Keep that whole day together.
    return a[0] == b[0] if None not in (a[0], b[0]) else a[1] == b[1]


def _practice():
    """Keep sealed scoring validation and test material out of these checks."""
    from train import used
    history = annotations.history()
    revealed = {r["sourceId"] for r in history if r["action"] == "reveal"}
    records = [r for r in history if r["action"] == "seal"]
    blocked = {r["session"] for r in records if r["split"] != "train"
               or r["sourceId"] in revealed or used(r["session"]).exists()}
    reserved = [_session(r) for r in records if r["session"] in blocked]
    latest = {}
    for r in records:
        if (r["session"] in blocked or Path(r["path"]).name == "burst.json"
                or any(_related(_session(r), key) for key in reserved)
                or r["passId"] not in ("1", "guided")):
            continue
        latest[r["sourceId"], r["passId"]] = r
    return list(latest.values()), records, blocked


def _split(records):
    """Use a separate practice session as a temporary check, never a saved assignment."""
    if len({r["session"] for r in records}) < 2:
        return []
    latest = max(records, key=lambda r: r["startAt"])["session"]
    check_keys = {_session(r) for r in records if r["session"] == latest}
    split = [dict(r, split="validation" if r["session"] == latest else "train")
             for r in records if r["session"] == latest or not any(
                 _related(_session(r), k) for k in check_keys)]
    return split if any(r["split"] == "train" for r in split) else []


def _logs(known, blocked, limit):
    """Pick recent completed native play sessions. Only the tracking stream is read."""
    from train import used
    sessions = set()
    reserved = {Path(r["path"]).resolve() for r in known if r["session"] in blocked}
    old = {Path(r["path"]).resolve(): r["sourceId"] for r in known}
    paths = [*storage.RECORDINGS.glob("*.tracking.jsonl"), *storage.RECORDINGS.glob("*.zip")]
    sources = []
    for path in paths:
        try:
            if path.resolve().parent != storage.RECORDINGS.resolve() or path.resolve() in reserved:
                continue
            meta = storage.header(path)
            if meta.get("source") != "Jonglage desktop" and "tickVersion" not in meta:
                continue
            stamp = _session(dict(startAt=meta["at"], sessionStartAt=meta.get("sessionStartAt")))
            related = {r["session"] for r in known if _related(stamp, _session(r))}
            if len(related) > 1 or related & blocked:
                continue
            fallback = f"play-{stamp[0]}" if stamp[0] is not None else f"day-{stamp[1]:%Y%m%d}"
            session = next(iter(related), fallback)
            if not used(session).exists():
                sources.append((meta["at"], path, stamp, session))
        except (OSError, ValueError, KeyError, TypeError, BadZipFile, OverflowError):
            continue
    result = []
    for at, path, stamp, session in sorted(sources, reverse=True):
        if session in sessions or any(_related(stamp, _session(r)) for r in result):
            continue
        try:
            identity = storage.source_id(path)
            if identity != old.get(path.resolve(), identity) or any(
                    r["sourceId"] == identity and r["session"] != session for r in known):
                continue
            # A running capture may be missing its stop row. Don't silently
            # choose a startup test without any real ball sightings either.
            count, last = 0, None
            for entry in storage.rows(path):
                last = entry.get("type")
                if last == "ball" and (entry.get("value") or {}).get("confidence", 0) >= .60:
                    count += 1
            if last != "stop" or count < 20:
                continue
        except (ValueError, KeyError, OSError, TypeError, BadZipFile):
            continue
        sessions.add(session)
        result.append(dict(session=session, sourceId=identity, path=str(path), startAt=at,
                           sessionStartAt=stamp[0], split="train"))
        if len(result) == limit:
            break
    return result


def _replay(training, known, blocked):
    import replay
    reviewed = [r for r in training if r["passId"] == "1" and not r.get("legacy")
                and Path(r["path"]).is_file()]
    split = _split(reviewed) or _split(_logs(known, blocked, 2))
    if not split:
        return Result("Play on two occasions",
                      "Keep auto-save tracking on in Replay. Reopen Jonglage next time you play.")
    report = replay.experiment(split)
    lines = []
    for key, name in (("linear", "Straight line"), ("physics", "Gravity"), ("temporalMLP", "Neural network")):
        scores = report["validation"].get(key, {}).get("all", {})
        if scores.get("coverage") and scores.get("withinRadiusOfAll") is not None:
            lines.append(f"{name}   {scores['withinRadiusOfAll']:.1%}")
    if not lines:
        return Result("The ball was hard to follow",
                      "Try a longer round with the whole flight visible to the cameras.")
    details = "Estimates within one ball radius, including gaps with no estimate.\n\n" + "\n".join(lines)
    if len(lines) == 2:
        details += "\n\nA longer practice round would also let the neural network take part."
    preferred = report["validation"].get("temporalMLP", {}).get("all", {})
    summary = ("These were hidden sightings. The ball’s actual path in a real gap is unknown."
               if not preferred.get("coverage") else
               f"The network came within one ball radius for {preferred['withinRadiusOfAll']:.0%} of hidden sightings.")
    gaps = report["validationGaps"]
    return Result(f"{gaps:,} artificial {'gap' if gaps == 1 else 'gaps'} checked", summary, details)


def _vision():
    import ball_guide
    import vision
    reviews = list(ball_guide.comparison_reviews())
    if {r["split"] for r in reviews} != {"train", "validation"}:
        state = ball_guide.status()
        sessions = {s.record["session"] for s in ball_guide.library()}
        if state["available"] and (not state["marked"] or len(sessions) > 1):
            return Result("Show Jonglage the ball", "Mark its position in one saved photo to get started.",
                          next_tool="balls")
        if state["marked"]:
            return Result("Try photos from a second game",
                          "Next time you play, reopen Jonglage and save more laptop photos in Cameras.")
        return Result("Save a few photos first",
                      "In Cameras, open Laptop photos and choose Save photos if everyone agrees.",
                      next_tool="photos" if os.environ.get("JONGLAGE_DASHBOARD") else "")
    if not shutil.which("rustc"):
        return Result("The detector needs Rust", "You can keep marking photos on this laptop.",
                      next_tool="balls")
    full = Path(os.environ.get("LOCALAPPDATA", "")) / "Jonglage/learning-assets/pose_landmarker_full.task"
    data = vision.experiment(reviews, pose_full=full if full.is_file() else None)
    lines = []
    for group, results in data["validation"].items():
        lines.append("Random photos" if group == "random" else "Difficult photos")
        methods = (("native191", "Standard"), ("nativePersonalHue", "Room colour"),
                   ("hueAndPatch", "Colour and shape"), ("threeFrameMLP", "Three-frame network"))
        for key, name in methods:
            if key in results:
                result = results[key]
                lines.append(f"{name}   {result['matches']} of {result['positives']} balls found"
                             f"   ·   {result['detections'] - result['matches']} false detections")
        if group in data.get("efficientDet", {}):
            result = data["efficientDet"][group]
            lines.append(f"EfficientDet   {result['matches']} of {result['positives']} balls found")
        lines.append("")
    for key, result in data.get("poseDiagnostics", {}).items():
        lines.append(f"Pose {key}   {result['p95CpuMs']:.1f} ms per image at the 95th percentile")
    compared = [results["nativePersonalHue"] for results in data["validation"].values()
                if "nativePersonalHue" in results]
    positives = sum(r["positives"] for r in compared)
    matches = sum(r["matches"] for r in compared)
    note = (f"With locally adjusted colour, Jonglage found {matches} of {positives} marked balls."
            if positives else "The comparison photos had no marked ball. Only false detections can be checked.")
    if data.get("status"):
        note = "Mark photos both with and without a ball to include the neural network."
    return Result("Photo check complete", note, "\n".join(lines).strip(), "balls" if data.get("status") else "")


def _touches(kind, training):
    split = _split([r for r in training if r["passId"] == "1" and Path(r["path"]).is_file()
                    and any(w["timed"] and w["stratum"] == "random" for w in r["windows"])])
    if not split:
        return Result("Mark touches on two occasions",
                      "The scoring guide will look for a short practice clip.", next_tool="coach")
    if kind == "contacts":
        import contacts
        report = contacts.experiment(split)
        methods = (("distanceRule", "Contact rules"), ("distanceLogistic", "Learned contact check"),
                   ("position", "Player position"), ("positionAndShirt", "Position and shirt colour"))
        details = [f"{name}   {report[key]['meanSessionAccuracy']:.0%}"
                   for key, name in methods if key in report]
        if details:
            count = report["validationEvents"]
            return Result(f"{count} {'event' if count == 1 else 'events'} checked",
                          "This compares the way the game recognises marked events.",
                          "Average accuracy by practice session\n\n" + "\n".join(details))
    else:
        import proposals
        report = proposals.experiment(reviews=split)
        rules = report["validation"]["rules"]
        if rules["expected"]:
            lines = []
            for key, name in (("rules", "Standard"), ("reversal", "Changes of direction"),
                              ("temporalMLP", "Neural network")):
                if key in report["validation"]:
                    row_data = report["validation"][key]
                    lines.append(f"{name}   {row_data['matched']} noticed   ·   {row_data['falseProposals']} extra")
            count = rules["expected"]
            return Result(f"{rules['matched']} of {count} {'touch' if count == 1 else 'touches'} noticed",
                          "These are possible touches. A separate decision determines whether they score.",
                          "\n".join(lines))
    return Result("Try a clip with more touches", "Choose a round with a few clear passes.", next_tool="guided")


def _totals(training):
    import totals
    untimed = [r for r in training if Path(r["path"]).is_file()
               and any(w["scored"] and not w["timed"] for w in r["windows"])]
    if untimed:
        report = totals.compare(untimed)
        reviewed = report["reviewedWindows"].get("train", 0)
        paired = report["legacy"].get("paired", 0)
        if reviewed + paired:
            errors = report["trainingAbsoluteError"].get("rules", 0) + report["legacy"].get("browserAbsoluteError", 0)
            n = reviewed + paired
            return Result("Score totals checked",
                          f"The difference adds up to {errors} {'point' if errors == 1 else 'points'}"
                          f" across {n} {'clip' if n == 1 else 'clips'}.",
                          "A missed point and an extra point can cancel out. This compares totals only.")
    return Result("Count a short clip first", "Save just the score in a video with tracking.", next_tool="guided")


def _timing(training):
    import timing
    clips = [r for r in training if r["passId"] == "1" and Path(r["path"]).suffix.lower() == ".zip"
             and Path(r["path"]).is_file() and any(w["stratum"] == "random" for w in r["windows"])]
    if clips:
        result = timing.report(Path(max(clips, key=lambda r: r["startAt"])["path"]), audio=False)
        clock = result["laptopClock"]
        if clock and clock["rejectionRate"] is not None:
            return Result(f"{1 - clock['rejectionRate']:.0%} of frames on time",
                          "This checks the laptop view in your latest reviewed practice clip.",
                          f"{clock['frames']} frames   ·   {clock['stale']} late   ·   {clock['missing']} missing")
        return Result("This video has no laptop clock",
                      "Record a new Team round with the laptop camera to check its timing.")
    return Result("Review a Team video first", "One short clip is enough to check the timing.", next_tool="guided")


def check(kind):
    if kind == "vision":
        return _vision()
    if kind == "demo":
        import demo
        return Result("Simulation complete", f"The two imaginary devices got {demo.simulate():.0%} right.",
                      "This simulation uses generated numbers. It sends nothing to another device.")
    training, known, blocked = _practice()
    if kind == "replay":
        return _replay(training, known, blocked)
    if kind == "timing":
        return _timing(training)
    if kind == "totals":
        return _totals(training)
    if kind == "parity":
        from classifiers import export
        logs = _logs(known, blocked, 1)
        if not logs:
            return Result("Finish a game first", "Leave auto-save tracking on in Replay while you play.")
        data = export(Path(logs[0]["path"]))
        return Result("Decisions match" if data["parity"] else "Some decisions differ",
                      "This checks whether the latest tracking log can reproduce the live calls.")
    return _touches(kind, training)


class CheckWindow(QWidget):
    def __init__(self, section):
        super().__init__()
        self.work = self.lock = None
        self.closing = False
        self.setObjectName("window")
        self.setWindowTitle("Jonglage   /   Local checks")
        self.setWindowIcon(QIcon(str(Path(__file__).parent.parent / "public" / "ball.svg")))
        self.setStyleSheet(STYLE + """
            QProgressBar { background: #39424c; border-radius: 3px; border: 0; max-height: 5px; }
            QProgressBar::chunk { background: #ff760d; }
            QLabel#question { font-size: 24px; font-weight: 700; }
            QLabel#small { font-size: 14px; color: #abb9c5; }
            QLabel#results { background: #151b23; color: #d3dae2; }
        """)
        self.resize(614, 420)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(22, 18, 22, 20)
        layout.setSpacing(16)
        self.category = label("", "title")
        self.category.setWordWrap(False)
        self.choose = button("Other checks", self.show_menu, "quiet")
        self.choose.setVisible(not bool(os.getenv("JONGLAGE_DASHBOARD")))
        layout.addLayout(row(self.category, None, self.choose))

        panel = QWidget()
        panel.setObjectName("panel")
        card = QVBoxLayout(panel)
        card.setContentsMargins(22, 16, 22, 16)
        card.setSpacing(12)
        self.title = label("", "question")
        self.note = label("", "note")
        self.progress = QProgressBar()
        self.progress.setTextVisible(False)
        self.progress.setRange(0, 0)
        self.details = label("", "results")
        self.details.setAlignment(Qt.AlignmentFlag.AlignTop | Qt.AlignmentFlag.AlignLeft)
        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setWidget(self.details)
        self.scroll.setMinimumHeight(85)
        card.addStretch()
        for item in (self.title, self.note, self.progress, self.scroll):
            card.addWidget(item)
        card.addStretch()
        layout.addWidget(panel, 1)

        self.toggle = button("Show details", self.expand, "quiet")
        self.done = button("Done", self.close)
        self.start = button("", self.activate, "primary")
        layout.addLayout(row(self.toggle, None, self.done, self.start))
        layout.addWidget(label("Local only   ·   Your live game stays the same.", "small"))
        self.select("contacts" if section == "studies" else section)

    def select(self, kind):
        self.kind = kind
        self.result = None
        name, prompt, action = CHECKS[kind]
        self.category.setText(name)
        self.title.setText(prompt)
        self.note.hide()
        self.progress.hide()
        self.start.setText(action)
        self.start.show()
        self.toggle.hide()
        self.scroll.hide()
        self.done.setText("Close")

    def show_menu(self):
        menu = QMenu(self)
        for key, (title, _, _) in CHECKS.items():
            action = menu.addAction(title)
            action.setEnabled(key != self.kind)
            action.triggered.connect(lambda checked=False, k=key: self.select(k))
        menu.exec(self.choose.mapToGlobal(self.choose.rect().bottomLeft()))
        menu.deleteLater()

    def activate(self):
        if self.work:
            return
        if self.result and self.result.next_tool:
            if self.result.next_tool == "photos":
                QApplication.exit(24)
                return
            try:
                open_guide(self.result.next_tool)
            except (OSError, ValueError, ImportError):
                self.note.setText("Jonglage couldn’t open the guide. Try again from Teaching.")
            else:
                self.close()
            return
        try:
            storage.ROOT.mkdir(parents=True, exist_ok=True)
            self.lock = QLockFile(str(storage.ROOT / "experiment.lock"))
            self.lock.setStaleLockTime(0)
            if not self.lock.tryLock(0):
                self.note.setText("Another check is running. Please let it finish first.")
                self.note.show()
                return
        except OSError:
            self.note.setText("Jonglage couldn’t open its local teaching folder.")
            self.note.show()
            return
        self.title.setText("Checking on your laptop…")
        self.note.setText("You can keep playing while this runs.")
        self.note.show()
        self.scroll.hide()
        self.toggle.hide()
        self.progress.show()
        self.choose.setEnabled(False)
        self.start.hide()
        self.done.setText("Close")
        kind = self.kind
        self.work = Work(lambda: check(kind))
        self.work.finished.connect(self.finished)
        self.work.start()

    def finished(self):
        work, self.work = self.work, None
        self.lock.unlock()
        self.lock = None
        if self.closing:
            self.close()
            return
        self.progress.hide()
        self.choose.setEnabled(True)
        self.done.setText("Done")
        if work.error is not None:
            # Raw exceptions may contain absolute paths or recorded metadata.
            self.title.setText("Couldn’t finish this check")
            if "exact live replay" in work.error:
                self.note.setText("Record a new Team round without changing the score by hand.")
            elif "mediapipe" in work.error.lower():
                self.note.setText("The optional pose tools need an update before comparing photos.")
            else:
                self.note.setText("Check that the original practice files are still on this laptop.")
            self.start.setText("Try again")
            self.start.show()
            return
        self.result = result = work.result
        self.title.setText(result.title)
        self.note.setText(result.note)
        self.details.setText(result.details)
        self.toggle.setText("Show details")
        self.toggle.setVisible(bool(result.details))
        if result.next_tool:
            self.start.setText(FOLLOWUP[result.next_tool])
            self.start.show()

    def expand(self):
        opened = self.scroll.isVisible()
        self.scroll.setVisible(not opened)
        self.toggle.setText("Show details" if opened else "Hide details")

    def closeEvent(self, event):
        if self.work:
            # Finish cleanup in the worker without blocking the desktop or
            # destroying a running QThread. The last signal closes the app.
            self.closing = True
            event.ignore()
            self.hide()
        else:
            event.accept()


def run(section="replay"):
    app = QApplication.instance() or QApplication([])
    window = CheckWindow(section)
    window.show()
    return app.exec()
