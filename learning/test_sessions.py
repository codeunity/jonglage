"""Single-pass review tests. All movies and training data are temporary."""
import json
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
from PySide6.QtCore import QPoint, Qt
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
                cv.circle(frame, (120 + (i * 11) % 950, 330 + int(150 * np.cos(i / 10))), 50,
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

    def fixture(self, clock=False, decisions=()):
        start = 1_600_000_000_000
        path = self.home / "game.zip"
        rows = [dict(type="start", at=start, sessionStartAt=start, version=1, score=0, team=True,
                     source="Jonglage desktop"), dict(type="camera", sourceOrder=0),
                dict(type="ball", time=start + 200)]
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
            self.w.advance()
        self.w.timer.stop()

    def cues(self, *prompts):
        events = [dict(kind=kind, ms=ms, reason="test", features=[0.] * len(lesson_prompts.FEATURES))
                  for ms, kind in prompts]
        self.enterContext(patch.object(lesson_prompts, "select", return_value=([], [], events)))

    def answer(self, value):
        choice = next(b for b in self.w.options if b.isVisible() and b.value == value)
        self.click(choice)

    def options(self):
        return [b.value for b in self.w.options if b.isVisible()]

    def key(self, key):
        QTest.keyClick(self.app.focusWidget() or self.w, key)
        self.app.processEvents()
        self.w.timer.stop()

    def test_replay_keys_with_focus_on_point_button_and_across_rounds(self):
        self.fixture()
        w = self.window()
        self.select()
        self.advance(500)
        self.click(w.add)
        self.advance(1050)
        self.click(w.drop)
        self.advance(2700)
        self.click(w.add)
        self.advance(6000)
        self.assertTrue(w.side.isAncestorOf(w.hit))
        w.add.setFocus()
        self.key(Qt.Key.Key_Space)
        self.assertFalse(w.playing)
        self.assertEqual(w.count.text(), "1")
        self.key(Qt.Key.Key_Left)
        self.assertEqual(w.lesson.display_ms, 1000)
        self.assertTrue(w.look.isVisible())
        self.assertFalse(w.add.isVisible())
        self.key(Qt.Key.Key_Right)
        self.assertEqual(w.lesson.display_ms, 6000)
        self.assertFalse(w.playing)
        self.assertTrue(w.add.isVisible())
        self.key(Qt.Key.Key_Space)
        self.assertTrue(w.playing)
        self.key(Qt.Key.Key_Left)
        self.assertTrue(w.playing)
        for _ in range(160):
            if w.lesson.preview is None:
                break
            w.advance()
            w.timer.stop()
        self.assertIsNone(w.lesson.preview)
        self.assertTrue(w.playing)
        self.assertTrue(w.add.isVisible())
        self.assertEqual([r["score"] for r in w.lesson.rounds], [1])
        self.assertEqual(w.lesson.current["taps"], [2700])
        self.advance(7950)
        w.advance()
        self.app.processEvents()
        self.assertTrue(w.submit.isVisible())
        spin = w.rows.itemAt(0).widget().findChild(QSpinBox)
        spin.setFocus()
        self.key(Qt.Key.Key_Left)
        self.assertTrue(w.submit.isVisible())
        self.assertEqual(w.lesson.ms, 7950)

    def test_seek_during_question_preserves_exact_frame_and_ball_coordinates(self):
        self.fixture()
        self.cues((3000, "ball"), (5500, "reset"))
        w = self.window()
        self.select()
        self.advance(3000)
        image = w.picture.copy()
        self.key(Qt.Key.Key_Right)
        self.assertEqual(w.lesson.display_ms, 7950)
        self.assertFalse(w.video.locating)
        self.assertTrue(w.return_button.isVisible())
        self.click(w.return_button)
        self.assertTrue(np.array_equal(w.picture, image))
        self.key(Qt.Key.Key_Space)
        self.assertTrue(w.playing)
        self.assertLess(w.lesson.display_ms, 3000)
        for _ in range(160):
            if not w.playing:
                break
            w.advance()
            w.timer.stop()
        self.assertFalse(w.playing)
        self.assertTrue(w.video.locating)
        self.assertTrue(np.array_equal(w.picture, image))
        self.click(w.unsure)
        self.advance(6350)
        self.assertEqual(w.lesson.display_ms, 5500)
        self.click(w.back)
        self.assertEqual(w.lesson.display_ms, 500)
        self.click(w.later_button)
        self.select("Resume")
        self.assertTrue(w.resume.isVisible())
        self.assertEqual(w.lesson.display_ms, 5500)
        self.assertEqual(w.lesson.ms, 6350)
        self.assertFalse(w.lesson.answers)
        self.click(w.drop)
        self.assertEqual(w.lesson.rounds[0]["end"], 6351)

    def test_forward_jump_does_not_train_on_an_unwatched_gap(self):
        v = self.fixture(clock=True)
        self.cues((5000, "touch"))
        w = self.window()
        self.select()
        self.advance(300)
        self.click(w.play)
        self.click(w.forward)
        self.assertFalse(w.playing)
        self.assertEqual(w.lesson.display_ms, 5300)
        self.click(w.later_button)
        self.select("Resume")
        self.advance(6200)
        self.click(w.drop)
        self.advance(6700)
        self.click(w.add)
        self.advance(7750)
        self.click(w.hand)
        self.advance(7950)
        w.advance()
        self.app.processEvents()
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
        self.assertAlmostEqual(w.lesson.display_ms, 4000, delta=70)
        self.assertFalse(w.lesson.covered(0, 4000))
        self.key(Qt.Key.Key_Left)
        self.assertEqual(w.lesson.display_ms, 0)
        self.advance(4500)
        self.assertTrue(w.lesson.covered(0, 4500))
        self.assertTrue(all(b[0] > a[0] for a, b in zip(w.lesson.motion, w.lesson.motion[1:])))
        self.assertLessEqual(len(w.lesson._recent), 24)

    def test_flagged_repeat_is_a_question_and_drop_is_still_separate(self):
        self.fixture(decisions=[(1000, "repeat", "groin"), (1300, "floor")])
        w = self.window()
        self.select()
        self.advance(1150)
        self.assertEqual(self.options(), ["groin", "knee", "foot", "body", "none"])
        self.assertFalse(w.hit.isVisible())
        self.answer("groin")
        self.assertEqual(self.options(), ["new", "repeat", "lift"])
        self.answer("repeat")
        self.assertTrue(w.playing)
        self.assertFalse(w.lesson.rounds)
        self.assertEqual(w.count.text(), "0")
        self.advance(2150)
        self.click(w.drop)
        self.advance(7950)
        w.advance()
        self.app.processEvents()
        self.click(w.submit)
        record, = annotations.history()
        self.assertEqual([a["answer"] for a in record["answers"]], ["groin", "repeat", "floor"])
        self.assertEqual(record["windows"][0]["score"], 0)
        self.assertEqual(record["reactionFeatures"], list(lesson_prompts.REACTION_FEATURES))
        self.assertFalse(record["answers"][0]["features"])

    def test_face_header_and_leg_choices_never_award_bonus_points(self):
        self.fixture()
        self.cues((1000, "face"), (2500, "face"), (4000, "groin"), (5800, "groin"))
        w = self.window()
        self.select()
        self.advance(1150)
        self.assertEqual(self.options(), ["face", "head", "body", "none"])
        self.answer("face")
        self.assertEqual(w.lesson.current["score"], 0)
        self.answer("new")
        self.assertEqual(w.count.text(), "1")
        self.advance(2500)
        self.click(w.add)
        self.advance(2650)
        self.assertNotIn("none", self.options())
        self.answer("head")
        self.assertTrue(w.playing)
        self.advance(4150)
        self.answer("knee")
        self.answer("repeat")
        self.advance(5950)
        self.answer("none")
        self.assertTrue(w.playing)
        self.assertEqual(w.count.text(), "2")
        self.assertFalse(w.lesson.rounds)
        self.assertEqual([a["answer"] for a in w.lesson.answers],
                         ["face", "new", "head", "knee", "repeat", "none"])

    def test_mark_missed_hit_from_playback_resume_and_avoid_duplicate_question(self):
        self.fixture()
        self.cues((1000, "face"), (1500, "reset"))
        w = self.window()
        self.select()
        geometry = [1.] * len(lesson_prompts.REACTION_FEATURES)
        w.lesson.contexts[1000] = dict(ms=1000, features=[1.] * len(lesson_prompts.FEATURES),
                                       reactionFeatures=geometry)
        self.advance(1050)
        self.click(w.add)
        before = w.picture.copy()
        self.click(w.hit)
        self.assertEqual(self.options(), ["face", "groin"])
        self.click(w.later_button)
        self.select("Resume")
        self.assertTrue(np.array_equal(before, w.picture))
        self.answer("face")
        self.assertTrue(w.playing)
        self.assertEqual(w.count.text(), "1")
        self.advance(2350)
        self.click(w.drop)
        self.advance(4000)
        self.click(w.hit)
        self.answer("groin")
        self.click(w.later_button)
        self.select("Resume")
        self.answer("new")
        self.assertEqual(w.count.text(), "1")
        self.click(w.undo)
        self.assertEqual(w.count.text(), "0")
        self.click(w.hit)
        self.answer("groin")
        self.answer("repeat")
        self.advance(7950)
        w.advance()
        self.app.processEvents()
        self.click(w.submit)
        record, = annotations.history()
        self.assertEqual([a["answer"] for a in record["answers"]], ["face", "floor", "groin", "repeat"])
        self.assertTrue(record["answers"][0]["manual"])
        self.assertEqual(record["answers"][0]["ms"], 1000)
        self.assertEqual(record["answers"][0]["reactionFeatures"], geometry)
        self.assertFalse(record["answers"][2]["features"])
        self.assertIn("Saved without tracking", w.details.text())

    def test_manual_hit_respects_the_point_decision_already_given(self):
        self.fixture()
        self.cues((500, "touch"), (2300, "touch"))
        w = self.window()
        self.select()
        for ms, outcome in ((900, "new"), (2700, "repeat")):
            self.advance(ms)
            self.answer(outcome)
            self.click(w.hit)
            self.answer("face")
            self.assertTrue(w.playing)
            self.assertEqual(w.count.text(), "1")
            self.click(w.hit)
            self.assertTrue(w.playing)
        self.assertEqual([a["answer"] for a in w.lesson.answers], ["new", "face", "repeat", "face"])

    def test_report_special_hit_from_general_questions_and_skip_ambiguity(self):
        self.fixture()
        self.cues((500, "touch"), (1900, "body"), (3500, "upper"), (5000, "face"), (7950, "groin"))
        w = self.window()
        self.select()
        self.advance(900)
        self.answer("parts")
        self.answer("groin")
        self.answer("repeat")
        self.advance(2300)
        self.answer("parts")
        self.answer("face")
        self.answer("new")
        self.advance(3900)
        self.answer("face")
        self.answer("repeat")
        self.advance(5150)
        self.click(w.unsure)
        self.advance(7950)
        self.answer("foot")
        self.answer("repeat")
        self.assertEqual(w.count.text(), "1")
        self.assertEqual([a["answer"] for a in w.lesson.answers],
                         ["groin", "repeat", "face", "new", "face", "repeat", "foot", "repeat"])

    def test_contextual_questions_and_no_double_count(self):
        self.fixture()
        self.cues((500, "touch"), (1800, "body"), (3000, "upper"), (4300, "touch"), (6000, "upper"))
        w = self.window()
        self.select()
        self.advance(900)
        self.assertEqual(w.task.text(), "Was that a point?")
        self.assertFalse(w.drop.isVisible())
        self.answer("lift")
        self.assertEqual(w.count.text(), "0")
        self.advance(2200)
        self.answer("knee")
        self.assertFalse(w.playing)
        self.answer("new")
        self.assertEqual(w.count.text(), "1")
        self.advance(3400)
        self.answer("ceiling")
        self.assertFalse(w.lesson.rounds)
        self.advance(4450)
        self.click(w.add)
        self.advance(4700)
        self.assertEqual(w.task.text(), "What hit the ball?")
        self.answer("foot")
        self.assertTrue(w.playing)
        self.assertEqual(w.count.text(), "2")
        self.advance(6400)
        self.answer("hand")
        self.assertEqual(w.count.text(), "0")
        self.advance(7950)
        w.advance()
        self.app.processEvents()
        self.click(w.submit)
        record, = annotations.history()
        self.assertEqual([a["answer"] for a in record["answers"]],
                         ["lift", "knee", "new", "ceiling", "foot", "hand"])
        self.assertEqual(record["windows"][0]["score"], 2)

    def test_header_is_a_separate_question_from_whether_it_scores(self):
        video = self.fixture()
        self.cues((1000, "upper"), (3000, "upper"), (4900, "reset"))
        s = self.open(video)
        for ms, outcome in ((1000, "new"), (3000, "repeat")):
            while not s.prompt:
                self.assertFalse(s.last)
                s.advance()
                frame = s.frame()
            self.assertEqual(s.prompt["kind"], "upper")
            self.assertTrue(np.array_equal(frame, s._recent[ms // 50]))
            s.answer("head")
            self.assertEqual(s.prompt["kind"], "touch")
            s.answer(outcome)
            self.assertEqual(s.current["score"], 1)
            self.assertFalse(s.rounds)
        while s.ms < 5000:
            s.advance()
        s.end("floor")
        for _ in range(25):
            s.advance()
        self.assertFalse(s.prompt)
        self.assertEqual(s.answers[-1]["answer"], "floor")

    def test_ball_click_in_scaled_video_and_unsure_are_not_round_totals(self):
        video = self.fixture()
        self.cues((500, "ball"), (2300, "touch"), (4300, "touch"))
        w = self.window()
        self.select()
        self.advance(500)
        self.assertTrue(w.video.locating)
        self.click(w.later_button)
        self.select("Resume")
        self.assertFalse(w.playing)
        rect = w.video.image_rect()
        for offset in (QPoint(2, 1), QPoint(rect.x() + 1, rect.y() + 3)):
            QTest.mouseClick(w.video, Qt.MouseButton.LeftButton, pos=offset)
            self.assertFalse(w.playing)
        x, y = 230, 330 + int(150 * np.cos(1))
        target = rect.topLeft() + QPoint(round(x * rect.width() / 1280), round(y * rect.height() / 720))
        QTest.mouseClick(w.video, Qt.MouseButton.LeftButton, pos=target)
        a, = w.lesson.answers
        self.assertAlmostEqual(a["x"], x, delta=3)
        self.assertAlmostEqual(a["y"], y, delta=3)
        self.assertEqual(a["answer"], "visible")
        self.advance(2700)
        self.answer("repeat")
        self.advance(4700)
        self.click(w.unsure)
        self.assertEqual(len(w.lesson.answers), 2)
        self.advance(7950)
        w.advance()
        self.app.processEvents()
        self.assertEqual(w.submit.text(), "Save answers")
        self.click(w.submit)
        record, = annotations.history()
        self.assertEqual([a["answer"] for a in record["answers"]], ["visible", "repeat"])
        self.assertFalse(record["windows"])
        self.assertFalse(draft(video).exists())
        self.assertFalse(video_library.discover())

    def test_edited_ending_updates_prompt_answer_and_skip_excludes_labels(self):
        video = self.fixture()
        self.cues((500, "reset"), (3000, "upper"))
        s = self.open(video)
        s.index = 26
        s.advance()
        s.end("floor")
        s.index = 67
        s.advance()
        s.answer("hand")
        s.rounds[0].update(ending="hand", edited=True)
        s.rounds[1].update(ending="skip", edited=True)
        s.index = len(s.media.times) - 1
        s.finish()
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
        self.assertTrue(w.lesson.prompt)
        self.assertTrue(w.resume.isVisible())
        self.click(w.hand)
        self.advance(4600)
        self.click(w.add)
        self.advance(5000)
        self.click(w.add)
        self.advance(7950)
        w.advance()
        self.app.processEvents()
        self.assertTrue(w.submit.isVisible())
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
        self.assertTrue(r["windows"][1]["prompted"])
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
        self.assertTrue(w.lesson.prompt)
        self.click(w.resume)
        self.assertEqual(w.count.text(), "1")
        self.advance(2300)
        self.click(w.drop)
        self.click(w.undo)
        self.assertEqual(w.count.text(), "1")
        self.assertFalse(w.lesson.rounds)
        self.click(w.play)
        self.click(w.plus)
        self.click(w.hand)
        self.assertEqual(w.lesson.rounds[0]["score"], 2)
        self.advance(7950)
        self.click(w.drop)
        w.advance()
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
