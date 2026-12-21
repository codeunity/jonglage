"""Sparse, question-only cues from synthetic recordings and trajectory rows."""
import math
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import cv2 as cv
import numpy as np

import lesson_prompts as prompts
import storage


START = 1234567


def camera(n=0):
    return dict(type="camera", camera=n, width=480, height=270)


def ball(t, y, *, x=.45, camera=0):
    return dict(type="ball", time=START + t, camera=camera,
                value=dict(x=x, y=y, r=.022, confidence=.9))


def reversal(t, upper=False):
    y = [.40, .25, .10, .25, .40] if upper else [.5, .65, .78, .65, .5]
    return [ball(t + j * 100, v) for j, v in enumerate(y, -2)]


def decision(t, kind):
    return dict(type="decision", time=START + t, at=START + t + 300, kind=kind)


def player(t=10000, *, raised=False):
    joints = [dict(x=.45, y=.49, visibility=0.) for _ in range(33)]
    for i, x, y in ((0, .45, .14), (11, .38, .24), (12, .52, .24),
                    (23, .41, .49), (24, .49, .49), (25, .40, .67), (26, .50, .67),
                    (27, .45 if raised else .39, .52 if raised else .83), (28, .51, .83)):
        joints[i] = dict(x=x, y=y, visibility=1.)
    return dict(type="pose", time=START + t, camera=0, value=[dict(landmarks=joints)])


class Cues(unittest.TestCase):
    def select(self, rows, duration=24000, contexts=None, times=None):
        media = SimpleNamespace(legacy=False, start=START, duration=duration, path="synthetic.zip")
        media.times = range(0, duration, 50) if times is None else times
        with patch.object(storage, "rows", return_value=rows):
            points, stops, cues = prompts.select(media, contexts=contexts)
        self.assertEqual(cues, sorted(cues, key=lambda x: x["ms"]))
        for cue in cues:
            self.assertTrue(cue["reason"])
            if not cue["features"]:
                self.assertIn(cue["kind"], ("face", "groin"))
                self.assertFalse(cue.get("reactionFeatures"))
            else:
                self.assertEqual(len(prompts.FEATURES), len(cue["features"]))
            self.assertTrue(all(type(f) is float and math.isfinite(f) for f in cue["features"]))
            if "reactionFeatures" in cue:
                self.assertEqual(len(prompts.REACTION_FEATURES), len(cue["reactionFeatures"]))
                self.assertTrue(all(type(f) is float and math.isfinite(f) for f in cue["reactionFeatures"]))
        return points, stops, cues

    def test_points_and_reset_cues_keep_original_times_and_no_model_answers(self):
        rows = [camera(), *reversal(10000), decision(10000, "floor"), decision(10000, "lost"),
                decision(5600, "count"), decision(1500, "count"), decision(-1, "count"),
                dict(type="decision", kind="retrieved", at=START + 16000),
                decision(24000, "hand")]
        points, stops, cues = self.select(rows)
        self.assertEqual(points, [1500, 5600])
        self.assertEqual(stops, [10000, 16000])
        self.assertEqual([(c["ms"], c["kind"]) for c in cues], [(10000, "reset"), (16000, "reset")])
        for row in rows:
            if row["type"] == "decision":
                row.update(score=80, scores=dict(hand=10.), views=99, evidence="private", kind="hand")
        changed = next(c for c in self.select(rows)[2] if c["ms"] == 10000)
        self.assertEqual(changed, cues[0])

    def test_missed_touches_upper_balls_and_opening_lifts(self):
        for upper in (True, False):
            _, _, (cue,) = self.select([camera(), *reversal(10000, upper)])
            self.assertEqual(cue["kind"], "upper" if upper else "touch")
            self.assertEqual(cue["ms"], 10000)
        _, _, (cue,) = self.select([camera(), ball(7000, .8), ball(7100, .65), decision(7000, "toss")])
        self.assertEqual((cue["kind"], cue["ms"]), ("touch", 7000))
        # A camera restart must not join two unrelated arcs.
        rows = reversal(10000)
        self.assertEqual(self.select([camera(), *rows[:3], camera(), *rows[3:]])[2], [])

    def test_pose_near_plausible_contact_and_gap_reacquisition(self):
        joints = [dict(x=.1, y=.1, visibility=.1)] * 33
        joints[27] = dict(x=.45, y=.79, visibility=.8)
        pose = dict(type="pose", time=START + 9950, camera=0, value=[dict(landmarks=joints)])
        _, _, (cue,) = self.select([camera(), pose, *reversal(10000), decision(10000, "count")])
        self.assertEqual(cue["kind"], "body")
        self.assertLess(cue["features"][prompts.FEATURES.index("foot")], 1)
        _, _, (cue,) = self.select([camera(), ball(8600, .5), ball(9000, .75), ball(9100, .8)])
        self.assertEqual((cue["kind"], cue["ms"]), ("ball", 9000))

    def test_flagged_impacts_take_priority_before_a_drop_even_without_telemetry(self):
        for effect in ("face", "groin"):
            rows = [camera(), *reversal(5000), decision(5000, "unknown"),
                    dict(decision(10000, "repeat"), effect=effect), decision(10350, "floor")]
            points, stops, cues = self.select(rows)
            self.assertEqual(points, [])
            self.assertEqual(stops, [10350])
            self.assertEqual([c["kind"] for c in cues], [effect, "reset"])
            self.assertEqual(cues[0]["features"], [])
            self.assertNotIn("answer", cues[0])
        _, _, (last,) = self.select([dict(decision(7950, "count"), effect="groin")], duration=8000)
        self.assertEqual((last["ms"], last["kind"]), (7950, "groin"))

    def test_face_vs_header_and_groin_vs_leg_do_not_require_a_logged_effect(self):
        face = [camera(), *reversal(10000, upper=True), player(10030)]
        _, _, (cue,) = self.select(face)
        self.assertEqual(cue["kind"], "face")
        f = dict(zip(prompts.REACTION_FEATURES, cue["reactionFeatures"]))
        self.assertAlmostEqual(f["faceHeight"], -.16)
        self.assertEqual((f["faceViews"], f["poseAgeMs"]), (1, 30))
        # A saved effect can nominate a question, never change the pose vector.
        _, _, (flagged,) = self.select([*face, dict(decision(10000, "count"), effect="groin")])
        self.assertEqual(flagged["kind"], "groin")
        self.assertEqual(cue["reactionFeatures"], flagged["reactionFeatures"])
        hit = [camera(), ball(9900, .36), ball(10000, .52), ball(10100, .39), decision(10000, "count")]
        _, _, (groin,) = self.select([*hit, player()])
        self.assertEqual(groin["kind"], "groin")
        g = dict(zip(prompts.REACTION_FEATURES, groin["reactionFeatures"]))
        self.assertAlmostEqual(g["groinDistance"], 0.)
        self.assertEqual((g["groinViews"], g["kneesDown"]), (1, 1))
        _, _, (kick,) = self.select([*hit, player(raised=True)])
        self.assertEqual(kick["kind"], "body")
        self.assertEqual(kick["reactionFeatures"][prompts.REACTION_FEATURES.index("raisedFoot")], 1)

    def test_voluntary_marks_have_measurements_without_candidates_or_calls(self):
        contexts = {}
        rows = [camera(), player(), ball(10000, .52)]
        self.assertEqual(self.select(rows, contexts=contexts), ([], [], []))
        for t in (9900, 10000, 10100):
            moment = prompts.measure(contexts, t)
            self.assertEqual(set(moment), {"ms", "features", "reactionFeatures"})
            self.assertEqual(moment["ms"], t)
            self.assertEqual(len(moment["features"]), len(prompts.FEATURES))
            self.assertEqual(len(moment["reactionFeatures"]), len(prompts.REACTION_FEATURES))
            self.assertTrue(all(type(v) is float for v in moment["features"] + moment["reactionFeatures"]))
        for t in (9850, 10150, 10550):
            self.assertEqual(prompts.measure(contexts, t), dict(ms=t, features=[]))
        # A stale pose cannot supply geometry, but a recent ball still has
        # useful measurements for non-reaction questions.
        self.select([camera(), player(9000), *rows[2:]], contexts=contexts)
        moment = prompts.measure(contexts, 10000)
        self.assertTrue(moment["features"])
        self.assertNotIn("reactionFeatures", moment)

    def test_arbitrary_browser_frame_and_recorded_calls_keep_observations_independent(self):
        contexts = {}
        rows = [camera(), ball(10000, .31), ball(10050, .41)]
        times = [0, 9937, 10042, 10187, 12500]
        self.select(rows, contexts=contexts, times=times)
        mark = prompts.measure(contexts, 10042)
        self.assertEqual(mark["ms"], 10042)
        self.assertEqual(mark["features"][prompts.FEATURES.index("y")], .41)
        self.assertEqual(prompts.measure(contexts, 10187)["features"], [])
        self.select([*rows, dict(decision(10042, "count"), effect="groin", score=3)],
                    contexts=contexts, times=times)
        self.assertEqual(mark, prompts.measure(contexts, 10042))
        self.select([camera(), decision(10042, "floor")], contexts=contexts, times=times)
        self.assertEqual(prompts.measure(contexts, 10042), dict(ms=10042, features=[]))

    def test_long_clip_index_is_bounded_and_never_uses_distant_measurements(self):
        contexts = {}
        times = range(0, 1000, 50)
        with patch.object(prompts, "MAX_MEASUREMENTS", 5):
            self.select([camera(), ball(200, .65), ball(800, .55)], times=times, contexts=contexts)
        self.assertEqual(len(contexts), 5)
        self.assertEqual(prompts.measure(contexts, 250)["features"][3], .65)
        self.assertEqual(prompts.measure(contexts, 300)["features"], [])
        self.assertEqual(prompts.measure(contexts, 800)["features"][3], .55)

    def test_sparse_diverse_and_clear_of_resets(self):
        rows = [camera(), decision(9000, "hand")]
        for i in range(0, 120000, 1500):
            rows.extend(reversal(i, upper=i % 3000 == 0))
            rows.append(decision(i, "ceiling" if i % 3000 == 0 else "unknown"))
        _, _, cues = self.select(rows, 120000)
        extra = [c for c in cues if c["kind"] != "reset"]
        self.assertTrue(2 <= len(extra) <= 5)
        self.assertEqual(set(c["kind"] for c in extra), {"touch", "upper"})
        self.assertTrue(all(abs(c["ms"] - 9000) > 1800 for c in extra))
        self.assertTrue(all(b["ms"] - a["ms"] >= 19000 for a, b in zip(extra, extra[1:])))
        self.assertEqual(self.select([camera(), ball(5000, float("nan")), decision(5000, "count")])[2], [])

    def test_untracked_video_asks_about_motion_only_and_never_scans_whole_movie(self):
        seen = []
        def image(i):
            seen.append(i)
            frame = np.zeros((720, 1280, 3), np.uint8)
            cv.circle(frame, (200 + 20 * (i % 28) * moving, 350), 19, (245, 160, 10), -1)
            cv.circle(frame, (295, 350), 19, (245, 160, 10), -1)
            return frame

        media = SimpleNamespace(legacy=True, path="test.webm", movie="test.webm", duration=90000,
                                times=range(0, 90000, 50), frame=image)
        moving = False
        self.assertEqual(prompts.select(media), ([], [], []))
        self.assertLessEqual(len(seen), 32)
        moving = True
        points, stops, (cue,) = prompts.select(media)
        self.assertFalse(points or stops)
        self.assertEqual(cue["kind"], "ball")
        self.assertEqual(cue["features"][-1], 1.)
        self.assertEqual(len(cue["features"]), len(prompts.FEATURES))
        self.assertLess(cue["ms"], 20000)
