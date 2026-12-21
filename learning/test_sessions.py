"""Continuous replay and action editing tests. All movies and training data are temporary."""
import json
from itertools import combinations
import os
from pathlib import Path
import tempfile
from threading import Event
import time
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import cv2 as cv
import numpy as np
from PySide6.QtCore import QPoint, QRect, Qt
from PySide6.QtGui import QFontDatabase
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QPushButton, QSpinBox

import annotations
import lesson_prompts
from session_review import Lesson, draft
import sessions
import storage
import video_library


class Sessions(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with patch.dict(os.environ, QT_QPA_PLATFORM="offscreen"):
            cls.app = QApplication.instance() or QApplication([])
        if os.name == "nt":
            for face in ("segoeui", "segoeuib"):
                QFontDatabase.addApplicationFont(str(Path(os.environ["SystemRoot"]) / "Fonts" / (face + ".ttf")))
        directory = Path(cls.enterClassContext(tempfile.TemporaryDirectory()))
        movie = directory / "session.mp4"
        writer = cv.VideoWriter(str(movie), cv.VideoWriter_fourcc(*"mp4v"), 20, (1280, 720))
        if not writer.isOpened():
            raise RuntimeError("Could not write synthetic test video")
        try:
            for i in range(160):
                frame = np.full((720, 1280, 3), (35, 29, 22), np.uint8)
                cv.circle(frame, (120 + (i * 11) % 950, 330 + int(150 * np.cos(i / 10))), 21,
                          (245, 180, 59), -1)
                frame[:64] = 255
                writer.write(frame)
        finally:
            writer.release()
        cls.movie = movie.read_bytes()

    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.enterContext(patch.object(storage, "ROOT", self.home / "training"))
        self.enterContext(patch.object(storage, "RECORDINGS", self.home))
        self.enterContext(patch.dict(os.environ, JONGLAGE_FOOTAGE="", JONGLAGE_DASHBOARD="sessions"))

    def fixture(self, clock=False, decisions=(), observations=()):
        start = 1_600_000_000_000
        path = self.home / "game.zip"
        rows = [dict(type="start", at=start, sessionStartAt=start, version=1, score=0, team=True,
                     source="Jonglage desktop"), dict(type="camera", sourceOrder=0, camera=0),
                dict(type="ball", time=start + 200)]
        for ms, y in observations:
            rows.append(dict(type="ball", time=start + ms, camera=0,
                             value=dict(x=.45, y=y, r=.022, confidence=.9)))
        for t, kind, *effect in decisions:
            row = dict(type="decision", time=start + t, at=start + t + 300, kind=kind)
            if effect:
                row["effect"], = effect
            rows.append(row)
        rows.append(dict(type="stop", at=start + 8000))
        with ZipFile(path, "w") as archive:
            archive.writestr("game.mp4", self.movie)
            archive.writestr("game.tracking.jsonl", "\n".join(map(json.dumps, rows)))
            if clock:
                archive.writestr("laptop-frames.json", json.dumps([start + i * 50 - 20 for i in range(160)]))
        return video_library.discover()[0]

    def open(self, video):
        lesson = Lesson.open(video)
        self.addCleanup(lesson.close)
        return lesson

    def wait(self):
        deadline = time.monotonic() + 40
        while self.w.work:
            self.app.processEvents()
            time.sleep(.005)
            self.assertLess(time.monotonic(), deadline)
        self.app.processEvents()
        if self.w.pages.currentWidget() == self.w.waiting.parentWidget().parentWidget():
            self.fail(self.w.wait_title.text())

    def window(self):
        self.w = w = sessions.SessionWindow()
        self.addCleanup(w.close)
        w.resize(980, 620)
        w.show()
        self.wait()
        return w

    def click(self, widget):
        self.assertTrue(widget.isEnabled() and widget.isVisible(), widget.text())
        QTest.mouseClick(widget, Qt.MouseButton.LeftButton)
        self.wait()

    def select(self, text="Review"):
        self.click(next(b for b in self.w.findChildren(QPushButton) if b.text() == text and b.isVisible()))
        self.assertIsNotNone(self.w.lesson)

    def advance(self, ms):
        while self.w.lesson.ms < ms:
            self.assertTrue(self.w.playing)
            self.w.timer.stop()
            before = self.w.lesson.index
            self.w.advance()
            self.assertGreater(self.w.lesson.index, before)
        self.w.timer.stop()

    def finish(self):
        w = self.w
        self.advance(7950)
        w.advance()
        self.app.processEvents()
        self.assertFalse(w.playing)
        self.assertTrue(w.add.isVisible())
        self.click(w.finish_button)
        self.assertTrue(w.submit.isVisible())

    def cues(self, *prompts):
        events = [dict(kind=kind, ms=ms, reason="test", features=[1.] * len(lesson_prompts.FEATURES))
                  for ms, kind in prompts]
        self.enterContext(patch.object(lesson_prompts, "select", return_value=([], [], events)))
        return events

    def action(self, name):
        if not self.w.actions[name].isVisible():
            self.click(self.w.more_actions)
        self.click(self.w.actions[name])

    def key(self, key):
        QTest.keyClick(self.app.focusWidget() or self.w, key)
        self.app.processEvents()
        self.w.timer.stop()

    def test_suggestions_do_not_stop_playback_or_supply_answers(self):
        self.fixture()
        self.cues((500, "touch"), (1500, "upper"), (2200, "ball"), (3000, "body"),
                  (4000, "groin"), (5000, "face"), (5900, "reset"), (7950, "face"))
        w = self.window()
        self.select()
        self.click(w.speed)
        self.assertTrue(w.speed.isChecked())
        self.advance(7950)
        self.assertTrue(w.playing)
        self.assertFalse(w.video.locating)
        self.assertFalse(w.lesson.marks or w.lesson.rounds or w.lesson.answers)
        w.advance()
        self.app.processEvents()
        self.assertFalse(w.playing)
        self.assertTrue(w.finish_button.isVisible())
        self.assertFalse(w.submit.isVisible())
        self.click(w.back)
        self.assertEqual(w.lesson.ms, 2950)
        self.assertFalse(w.playing)
        self.click(w.add)
        self.assertFalse(w.playing)
        self.assertEqual(w.lesson.current["score"], 1)
        self.assertEqual(len(w.lesson.marks), 1)
        self.assertFalse(annotations.history())
        self.click(w.finish_button)
        self.click(w.submit)
        self.assertEqual(annotations.history()[0]["windows"][0]["pointTapsMs"], [2950])

    def test_jump_to_optional_suggestion_mark_remove_and_undo(self):
        self.fixture()
        cue, = self.cues((2000, "touch"))
        w = self.window()
        self.select()
        self.advance(2000)
        self.assertFalse(w.progress.suggestions)
        self.advance(3800)
        self.assertTrue(w.lesson.suggested(cue))
        self.assertEqual(w.progress.suggestions, [2000])
        self.click(w.suggestions)
        jump = w.moments.itemAt(0).widget().findChildren(QPushButton)[0]
        self.click(jump)
        self.assertLess(w.lesson.ms, 2000)
        self.assertTrue(w.playing)
        self.click(w.play)
        self.click(jump)
        self.assertEqual(w.lesson.ms, 2000)
        self.assertFalse(w.playing)
        self.assertFalse(w.lesson.marks or w.lesson.answers)
        self.action("repeat")
        self.assertFalse(w.playing)
        self.assertFalse(w.lesson.suggested(cue))
        self.assertFalse(w.progress.suggestions)
        self.assertEqual(w.progress.marks, [2000])
        self.assertEqual(w.count.text(), "0")
        self.click(w.history)
        jump, remove = w.moments.itemAt(0).widget().findChildren(QPushButton)
        self.click(remove)
        self.assertTrue(w.lesson.suggested(cue))
        self.assertFalse(w.lesson.marks or w.lesson.answers)
        self.click(w.undo)
        self.assertEqual([a["answer"] for a in w.lesson.answers], ["repeat"])
        self.assertFalse(w.playing)

    def test_replay_keys_and_marking_a_missed_point_in_an_earlier_round(self):
        self.fixture()
        w = self.window()
        self.select()
        self.advance(500)
        self.click(w.add)
        self.advance(1200)
        self.click(w.drop)
        self.advance(2700)
        self.click(w.add)
        self.advance(6000)
        w.add.setFocus()
        self.key(Qt.Key.Key_Space)
        self.assertFalse(w.playing)
        self.assertEqual(w.count.text(), "1")
        self.key(Qt.Key.Key_Left)
        self.assertEqual(w.lesson.ms, 1000)
        self.assertEqual(w.lesson.round_index, 0)
        self.click(w.add)
        self.assertEqual(w.count.text(), "2")
        self.assertEqual(w.lesson.rounds[0]["taps"], [500, 1000])
        self.key(Qt.Key.Key_Right)
        self.assertEqual(w.lesson.ms, 6000)
        self.assertEqual(w.lesson.round_index, 1)
        self.assertEqual(w.count.text(), "1")
        self.assertFalse(w.playing)
        self.key(Qt.Key.Key_Space)
        self.assertTrue(w.playing)
        self.key(Qt.Key.Key_Left)
        self.assertTrue(w.playing)
        self.advance(6000)
        self.assertEqual([r["score"] for r in w.lesson.rounds], [2])
        self.assertEqual(w.lesson.current["taps"], [2700])
        self.finish()
        spin = w.rows.itemAt(0).widget().findChild(QSpinBox)
        spin.setFocus()
        self.key(Qt.Key.Key_Left)
        self.assertTrue(w.submit.isVisible())
        self.assertEqual(w.lesson.ms, 7950)
        self.click(w.submit)
        self.assertEqual([r["score"] for r in annotations.history()[0]["windows"]], [2, 1])

    def test_forward_jump_does_not_train_on_an_unwatched_gap(self):
        v = self.fixture(clock=True)
        self.cues((5000, "touch"))
        w = self.window()
        self.select()
        self.advance(300)
        self.click(w.play)
        self.click(w.forward)
        self.assertFalse(w.playing)
        self.assertEqual(w.lesson.ms, 5300)
        self.click(w.later_button)
        self.select("Resume")
        self.advance(6200)
        self.click(w.drop)
        self.advance(6700)
        self.click(w.add)
        self.advance(7750)
        self.click(w.hand)
        self.finish()
        self.click(w.submit)
        a, b = annotations.history()[0]["windows"]
        self.assertFalse(a["scored"] or a["timed"] or a["complete"])
        self.assertTrue(b["scored"] and b["timed"] and b["complete"])
        self.assertFalse(draft(v).exists())

    def test_slow_webm_seek_uses_latest_arrow_and_space_while_decoding(self):
        self.fixture()
        w = self.window()
        self.select()
        self.advance(500)
        media = w.lesson.media
        read = media.frame
        allow = Event()
        requested = []

        def delayed(i):
            requested.append(i)
            if not allow.wait(5):
                raise TimeoutError()
            return read(i)

        with patch.object(media, "legacy", True), patch.object(media, "frame", side_effect=delayed):
            try:
                self.key(Qt.Key.Key_Right)
                self.assertIsNotNone(w.work)
                self.assertFalse(w.add.isEnabled())
                self.key(Qt.Key.Key_Right)
                self.key(Qt.Key.Key_Left)
                self.key(Qt.Key.Key_Space)
                self.assertFalse(w.playing)
                self.assertEqual(w.lesson.ms, 500)
            finally:
                allow.set()
                self.wait()
        self.assertEqual(requested, [110, 59])
        self.assertEqual(w.lesson.ms, 2950)
        self.assertIsNone(w.pending_seek)
        self.assertTrue(w.add.isEnabled())
        self.assertFalse(w.playing)

    def test_click_timeline_rewatch_fills_gap_and_preserves_play_state(self):
        self.fixture()
        w = self.window()
        self.select()
        self.advance(350)
        slider = w.progress
        QTest.mouseClick(slider, Qt.MouseButton.LeftButton, pos=slider.rect().center())
        self.assertTrue(w.playing)
        self.assertAlmostEqual(w.lesson.ms, 4000, delta=70)
        self.assertFalse(w.lesson.covered(0, 4000))
        self.key(Qt.Key.Key_Left)
        self.assertEqual(w.lesson.ms, 0)
        self.advance(4500)
        self.assertTrue(w.lesson.covered(0, 4500))
        self.assertTrue(all(b[0] > a[0] for a, b in zip(w.lesson.motion, w.lesson.motion[1:])))
        self.assertLessEqual(len(w.lesson._recent), 24)

    def test_action_buttons_stay_available_during_playback(self):
        self.fixture(decisions=[(1000, "repeat", "groin"), (1300, "floor")])
        w = self.window()
        self.select()
        for name in ("point", "repeat", "lift", "floor", "hand"):
            self.assertTrue(w.actions[name].isVisible())
        self.advance(1000)
        self.action("groin")
        self.action("repeat")
        self.assertTrue(w.playing)
        self.assertFalse(w.lesson.rounds)
        self.assertEqual(w.count.text(), "0")
        self.advance(1300)
        self.click(w.drop)
        self.assertTrue(w.playing)
        self.advance(2400)
        self.action("face")
        self.assertEqual(w.count.text(), "0")
        self.click(w.add)
        self.assertEqual(w.count.text(), "1")
        self.advance(3200)
        self.click(w.hand)
        self.assertEqual(w.count.text(), "0")
        self.finish()
        self.click(w.submit)
        record, = annotations.history()
        answers = [a["answer"] for a in record["answers"]]
        self.assertCountEqual(answers, ["groin", "repeat", "floor", "face", "hand"])
        self.assertEqual([r["score"] for r in record["windows"]], [0, 1])
        self.assertEqual(record["reactionFeatures"], list(lesson_prompts.REACTION_FEATURES))
        self.assertFalse(next(a for a in record["answers"] if a["answer"] == "face")["features"])
        self.assertIn("Saved without tracking", w.details.text())

    def test_tall_window_exposes_all_actions_and_compact_window_keeps_them_reachable(self):
        self.fixture()
        self.cues((1000, "ball"), (2000, "touch"), (3200, "reset"))
        w = self.window()
        self.select()
        self.click(w.play)

        def resize(width, height):
            w.resize(width, height)
            # Qt posts another layout pass after the panel changes columns.
            self.app.processEvents()
            self.app.processEvents()

        def check_buttons():
            visible = {}
            for name, button in w.actions.items():
                if button.isVisible():
                    self.assertTrue(button.isEnabled(), name)
                    self.assertTrue(button.parentWidget().rect().contains(button.geometry()), name)
                    rect = QRect(button.mapTo(w.rails, QPoint()), button.size())
                    self.assertTrue(w.rails.rect().contains(rect), name)
                    visible[name] = rect
            for a, b in combinations(visible, 2):
                self.assertFalse(visible[a].intersects(visible[b]), (a, b))
            return set(visible)

        # A horizontal resize alone should not lose actions as columns change.
        for width, height in ((1600, 1150), (980, 1150), (1600, 1150), (1130, 810), (980, 910)):
            resize(width, height)
            self.assertFalse(w.more_actions.isVisible())
            self.assertEqual(check_buttons(), set(sessions.ACTIONS))
        self.click(w.actions["head"])
        self.assertFalse(w.playing)
        self.assertEqual(w.count.text(), "0")
        w.seek(w.lesson.index_at(5200))
        for width, height in ((1130, 810), (980, 910)):
            resize(width, height)
            self.assertTrue(w.moments.scroll.isVisible())
            self.assertEqual(check_buttons(), set(sessions.ACTIONS))
        for width, height in ((980, 620), (880, 580)):
            resize(width, height)
            common = check_buttons()
            self.assertEqual(common, {"point", "lift", "repeat", "floor", "hand"})
            self.click(w.more_actions)
            self.assertEqual(common | check_buttons(), set(sessions.ACTIONS))
            self.click(w.more_actions)

    def test_manual_choices_are_available_without_a_recommendation(self):
        self.fixture()
        w = self.window()
        self.select()
        choices = ["lift", "foot", "repeat", "knee", "head", "body", "face", "groin",
                   "ceiling", "none", "still", "hidden"]
        for i, choice in enumerate(choices, 1):
            self.advance(i * 600)
            self.action(choice)
            self.assertTrue(w.playing)
            self.assertEqual(w.lesson.ms, i * 600)
            self.assertEqual(w.count.text(), "0")
            self.assertFalse(w.lesson.rounds)
        self.assertEqual([a["answer"] for a in w.lesson.answers], choices)
        self.finish()
        self.click(w.submit)
        record, = annotations.history()
        self.assertEqual([a["answer"] for a in record["answers"]], choices)
        self.assertFalse(record["windows"])

    def test_ball_click_in_scaled_video_uses_displayed_frame(self):
        video = self.fixture()
        self.cues((500, "ball"), (2300, "touch"), (4300, "touch"))
        w = self.window()
        self.select()
        self.advance(500)
        self.assertFalse(w.video.locating)
        self.action("visible")
        self.assertTrue(w.video.locating)
        self.key(Qt.Key.Key_Escape)
        self.assertFalse(w.video.locating)
        self.assertFalse(w.lesson.marks)
        self.action("visible")
        self.assertTrue(w.playing)
        self.advance(1000)
        rect = w.video.image_rect()
        for offset in (QPoint(2, 1), QPoint(rect.x() + 1, rect.y() + 3)):
            QTest.mouseClick(w.video, Qt.MouseButton.LeftButton, pos=offset)
            self.assertFalse(w.lesson.answers)
        x, y = 340, 330 + int(150 * np.cos(2))
        target = rect.topLeft() + QPoint(round(x * rect.width() / 1280), round(y * rect.height() / 720))
        QTest.mouseClick(w.video, Qt.MouseButton.LeftButton, pos=target)
        a, = w.lesson.answers
        self.assertAlmostEqual(a["x"], x, delta=3)
        self.assertAlmostEqual(a["y"], y, delta=3)
        self.assertEqual(a["ms"], 1000)
        self.assertEqual(a["answer"], "visible")
        self.assertFalse(w.video.locating)
        self.assertTrue(w.playing)
        self.click(w.later_button)
        self.select("Resume")
        self.assertFalse(w.video.locating)
        self.assertEqual(w.lesson.answers, [a])
        for frame in (41, 84):
            self.advance(frame * 50)
            self.action("visible")
            rect = w.video.image_rect()
            x, y = 120 + frame * 11 % 950, 330 + int(150 * np.cos(frame / 10))
            target = rect.topLeft() + QPoint(round(x * rect.width() / 1280), round(y * rect.height() / 720))
            QTest.mouseClick(w.video, Qt.MouseButton.LeftButton, pos=target)
        self.finish()
        self.click(w.submit)
        record, = annotations.history()
        self.assertEqual([a["ms"] for a in record["answers"]], [1000, 2050, 4200])
        self.assertFalse(record["windows"])
        data = json.loads((storage.ROOT / "practice" / "automatic.json").read_bytes())
        self.assertEqual(data["ballCalibration"]["support"], 3)
        self.assertEqual(data["answerModels"], {})
        self.assertFalse(draft(video).exists())
        self.assertFalse(video_library.discover())

    def test_late_reset_splits_and_removing_it_rejoins_only_that_round(self):
        video = self.fixture()
        s = self.open(video)
        for t, action in ((400, "point"), (1800, "point"), (2000, "head"), (3000, "hand"),
                          (4000, "face"), (4000, "point"), (5300, "floor"), (6300, "point")):
            self.assertTrue(s.mark(action, ms=t))
        s.seek(s.index_at(1250))
        self.assertTrue(s.end("floor"))
        self.assertEqual([r["score"] for r in s.rounds], [1, 1, 1])
        self.assertEqual([r["taps"] for r in s.rounds], [[400], [1800], [4000]])
        self.assertEqual(s.round_index, 1)
        self.assertEqual(s.current["score"], 1)
        mark, = [m for m in s.marks if m["ms"] == 1250]
        self.assertTrue(s.remove(mark["id"]))
        self.assertEqual([r["score"] for r in s.rounds], [2, 1])
        self.assertEqual(s.round_index, 0)
        self.assertEqual(s.current["taps"], [400, 1800])
        s.undo()
        self.assertEqual([r["score"] for r in s.rounds], [1, 1, 1])
        s.checkpoint()
        restored = self.open(video)
        self.assertEqual(restored.ms, 1250)
        self.assertEqual(restored.marks, s.marks)
        self.assertEqual(restored.rounds, s.rounds)
        restored.seek(restored.index_at(6300))
        self.assertEqual(restored.current["score"], 1)
        self.assertEqual({a["answer"]: a["round"] for a in restored.answers if a["answer"] in ("head", "face")},
                         {"head": 1, "face": 2})

    def test_replace_conflicts_undo_and_remove_only_the_requested_event(self):
        s = self.open(self.fixture())
        s.index = 20
        self.assertTrue(s.mark("point"))
        self.assertFalse(s.mark("point"))
        self.assertTrue(s.mark("face"))
        self.assertFalse(s.mark("face"))
        self.assertTrue(s.mark("head"))
        self.assertEqual(s.current["score"], 1)
        self.assertCountEqual([m["action"] for m in s.marks], ["point", "head"])
        s.undo()
        self.assertCountEqual([m["action"] for m in s.marks], ["point", "face"])
        self.assertTrue(s.mark("repeat"))
        self.assertEqual(s.current["score"], 0)
        self.assertCountEqual([m["action"] for m in s.marks], ["repeat", "face"])
        s.undo()
        contact = next(m for m in s.marks if m["action"] == "face")
        self.assertTrue(s.remove(contact["id"]))
        self.assertFalse(s.remove(contact["id"]))
        self.assertEqual(s.current["taps"], [1000])
        self.assertTrue(s.mark("floor", ms=2000))
        self.assertTrue(s.mark("hand", ms=2000))
        self.assertEqual([r["ending"] for r in s.rounds], ["hand"])
        s.undo()
        self.assertEqual([r["ending"] for r in s.rounds], ["floor"])

    def test_explicit_marks_retain_evidence_without_duplicate_point(self):
        video = self.fixture()
        face, groin = self.cues((800, "face"), (2200, "groin"))
        geometry = [1.] * len(lesson_prompts.REACTION_FEATURES)
        face["reactionFeatures"] = geometry
        groin["reactionFeatures"] = geometry
        s = self.open(video)
        s.index = 16
        self.assertTrue(s.mark("point", cue=face))
        self.assertFalse(s.mark("point", cue=face))
        # A point tells us how to score a touch but leaves the body part open.
        self.assertTrue(s.suggested(face))
        self.assertFalse(s.suggested(dict(face, kind="touch")))
        self.assertTrue(s.mark("face", cue=face))
        self.assertFalse(s.suggested(face))
        self.assertTrue(s.mark("knee", ms=2200, cue=groin))
        self.assertFalse(s.suggested(groin))
        self.assertEqual(s.current["score"], 1)
        s.index = 60
        s.end("floor")
        s.index = len(s.media.times) - 1
        s.finish()
        s.seal()
        record, = annotations.history()
        answers = {a["answer"]: a for a in record["answers"]}
        self.assertEqual(answers["face"]["reactionFeatures"], geometry)
        self.assertEqual(answers["knee"]["reactionFeatures"], geometry)
        self.assertEqual(answers["new"]["features"], face["features"])
        self.assertEqual(record["windows"][0]["score"], 1)

    def test_voluntary_touch_marks_train_without_any_proposed_moments(self):
        samples = [(500, .22), (1500, .61), (2500, .25), (3500, .65)]
        s = self.open(self.fixture(observations=samples))
        self.assertFalse(s.prompts)
        for (ms, _), action in zip(samples, ("point", "repeat", "point", "repeat")):
            s.index = s.index_at(ms)
            self.assertTrue(s.mark(action))
        self.assertEqual(s.current["score"], 2)
        s.index = len(s.media.times) - 1
        s.finish()
        sessions.learn(s)
        record, = annotations.history()
        self.assertEqual([a["answer"] for a in record["answers"]], ["new", "repeat"] * 2)
        for answer, (ms, _) in zip(record["answers"], samples):
            self.assertEqual(answer["ms"], ms)
            self.assertEqual(len(answer["features"]), len(lesson_prompts.FEATURES))
        data = json.loads((storage.ROOT / "practice" / "automatic.json").read_bytes())
        self.assertIn("Point scored", data["answerModels"])
        self.assertTrue(data["practiceOnly"])

    def test_v1_draft_keeps_taps_totals_and_answers_without_reopening_prompt(self):
        video = self.fixture()
        media = self.open(video).media
        old_answers = [dict(kind="touch", ms=800, answer="new", features=[], round=0),
                       dict(kind="reset", ms=1600, answer="floor", features=[], round=0, boundary=2001)]
        storage.save(draft(video), dict(
            version=1, source=media.source, clock=media.clock_hash, duration=media.duration, index=72,
            seen=3600, prompt=dict(kind="touch", ms=3240, counted=False, features=[]),
            current=dict(score=1, taps=[3000], edited=False),
            rounds=[dict(start=0, end=2001, score=2, taps=[300], edited=True,
                         suggested=True, ending="floor")], motion=[], answers=old_answers, done=False))
        w = self.window()
        self.select("Resume")
        self.assertTrue(w.playing)
        self.assertTrue(w.add.isVisible())
        self.assertEqual(w.lesson.ms, 3600)
        self.assertEqual(w.lesson.current["taps"], [3000])
        self.assertEqual([a["answer"] for a in w.lesson.answers], ["new", "floor"])
        self.assertEqual(w.lesson.rounds[0]["score"], 2)
        # A legacy answer may describe an earlier frame than the one the
        # viewer saw when pressing the end button. Keep it in its own round.
        w.lesson.mark("hand", ms=1800)
        self.assertEqual([a["answer"] for a in w.lesson.answers], ["new", "hand"])
        w.lesson.undo()
        self.click(w.later_button)
        self.select("Resume")
        self.finish()
        self.click(w.submit)
        record, = annotations.history()
        self.assertEqual([r["score"] for r in record["windows"]], [2, 1])
        self.assertEqual([a["answer"] for a in record["answers"]], ["new", "floor"])

    def test_summary_corrections_update_ending_and_exclude_skipped_answers(self):
        video = self.fixture(observations=[(500, .52)])
        s = self.open(video)
        s.mark("point", ms=500)
        self.assertEqual(s.answers[0]["answer"], "new")
        s.index = 20
        s.end("floor")
        s.index = 44
        s.mark("groin")
        s.index = 60
        s.end("hand")
        s.index = len(s.media.times) - 1
        s.finish()
        s.rounds[0].update(ending="hand", edited=True, score=0)
        s.rounds[1].update(ending="skip", edited=True)
        s.seal()
        self.assertEqual([a["answer"] for a in annotations.history()[0]["answers"]], ["hand"])

    def test_multiple_resets_resume_and_submit_once_with_legacy_clock(self):
        video = self.fixture(decisions=[(1000, "floor"), (3300, "lost")])
        w = self.window()
        self.select()
        self.assertEqual(w.title.text(), sessions.when(video))
        self.assertTrue(w.playing)
        self.advance(300)
        self.click(w.add)
        self.advance(650)
        self.click(w.add)
        self.advance(1100)
        self.click(w.drop)
        self.assertEqual(w.count.text(), "0")
        self.advance(1500)
        self.click(w.add)
        self.click(w.later_button)
        self.assertTrue(draft(video).is_file())
        self.assertFalse(annotations.history())
        self.select("Resume")
        self.assertEqual(w.count.text(), "1")
        self.assertGreaterEqual(w.lesson.ms, 1500)
        self.advance(4150)
        self.assertTrue(w.playing)
        self.click(w.hand)
        self.advance(4600)
        self.click(w.add)
        self.advance(5000)
        self.click(w.add)
        self.finish()
        self.assertEqual(w.rows.count(), 3)
        w.rows.itemAt(2).widget().findChild(QSpinBox).setValue(4)
        self.click(w.submit)
        self.assertFalse(w.videos)
        self.assertFalse(video_library.discover())
        self.assertFalse(draft(video).exists())
        r, = annotations.history()
        self.assertEqual([x["score"] for x in r["windows"]], [2, 1, 4])
        self.assertEqual([x["ending"] for x in r["windows"]], ["floor", "hand", "finish"])
        self.assertFalse(any(x["timed"] for x in r["windows"]))
        self.assertFalse(r["windows"][1]["prompted"])
        self.assertFalse(r["windows"][2]["complete"])
        self.assertTrue(r["motion"])
        self.assertTrue((storage.ROOT / "practice" / "automatic.json").exists())
        self.assertFalse((storage.ROOT / "selection.json").exists())

    def test_false_reset_keeps_score_and_undo_restores_the_round(self):
        self.fixture(decisions=[(800, "floor")])
        w = self.window()
        self.select()
        self.advance(450)
        self.click(w.add)
        self.advance(1650)
        self.assertTrue(w.playing)
        self.action("still")
        self.assertEqual(w.count.text(), "1")
        self.advance(2300)
        self.click(w.drop)
        self.click(w.undo)
        self.assertEqual(w.count.text(), "1")
        self.assertFalse(w.lesson.rounds)
        self.click(w.play)
        self.click(w.add)
        self.click(w.hand)
        self.assertEqual(w.lesson.rounds[0]["score"], 2)
        self.click(w.play)
        self.advance(7950)
        self.click(w.drop)
        self.finish()
        self.assertEqual(w.rows.count(), 2)  # No phantom third round.
        self.click(w.submit)
        windows = annotations.history()[0]["windows"]
        self.assertEqual([w["score"] for w in windows], [2, 0])

    def test_capture_time_is_checked_and_corrected_totals_have_no_event_times(self):
        video = self.fixture(clock=True)
        s = self.open(video)
        s.index = 8
        s.point()
        s.index = 24
        s.end("floor")
        s.index = 45
        s.correct(4)
        s.end("hand")
        s.index = 70
        s.end("skip")
        s.index = len(s.media.times) - 1
        s.finish()
        a, b = s.seal()
        self.assertEqual(a["touchesMs"], [380])
        self.assertEqual(a["endsMs"], [1180])
        self.assertEqual(a["events"], [dict(kind="floor", ms=1180, player="")])
        self.assertFalse(b["timed"])
        self.assertEqual(b["score"], 4)
        self.assertFalse(annotations.history()[0]["windows"][-1]["scored"])
        with self.assertRaises(ValueError):
            s.seal()

    def test_skipped_video_leaves_list_without_labels(self):
        s = self.open(self.fixture())
        s.index = len(s.media.times) - 1
        s.end("skip")
        s.finish()
        self.assertFalse(s.seal())
        self.assertFalse(annotations.history())
        self.assertFalse(video_library.discover())

    def test_four_rounds_automatically_fit_real_model_and_remove_review(self):
        s = self.open(self.fixture())
        for i in range(len(s.media.times)):
            s.index = i
            image = s.frame()
            self.assertFalse(image[:64].any())
            if i % 40 == 5 or i % 80 == 22:
                s.point()
            if i % 40 == 39:
                s.end("floor")
        s.finish()
        result = sessions.learn(s)
        self.assertEqual(result["count"], 4)
        data = json.loads((storage.ROOT / "practice" / "automatic.json").read_bytes())
        self.assertEqual(data["countExamples"], 4)
        self.assertTrue(data["countModel"])
        self.assertTrue(data["practiceOnly"])
        self.assertFalse(video_library.discover())

    def test_changed_video_rejected_even_with_draft(self):
        video = self.fixture()
        s = self.open(video)
        s.index = len(s.media.times) - 1
        s.end("floor")
        s.finish()
        s.checkpoint()
        with video.path.open("ab") as f:
            f.write(b"changed")
        with self.assertRaises(ValueError):
            s.seal()
        self.assertFalse(annotations.history())
