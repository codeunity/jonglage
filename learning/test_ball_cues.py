"""Synthetic, anonymous replay frames for colour calibration."""
import json
import unittest

import cv2 as cv
import numpy as np

import ball_cues


def picture(hue, x=189, y=372):
    frame = np.full((720, 1280, 3), 91, np.uint8)
    frame[:64] = 0
    color = cv.cvtColor(np.array([[[hue, .9, .8]]], np.float32), cv.COLOR_HSV2BGR)
    cv.circle(frame, (x, y), 9, (color[0, 0] * 255).tolist(), -1)
    return frame


def click(hue):
    return dict(kind="ball", answer="visible", sample=ball_cues.sample(picture(hue), 189, 372))


class BallCues(unittest.TestCase):
    def test_compressed_off_center_highlight_is_only_scalar_evidence(self):
        frame = picture(197, 933, 626)
        frame[625:628, 932:935] = 255
        _, jpg = cv.imencode(".jpg", frame, [cv.IMWRITE_JPEG_QUALITY, 60])
        image = cv.imdecode(jpg, cv.IMREAD_COLOR)
        image.flags.writeable = False
        sample = ball_cues.sample(image, 935, 625)
        self.assertAlmostEqual(sample["hue"], 197, delta=8)
        self.assertEqual(set(sample), {"hue", "spread", "support", "quality", "chroma"})
        self.assertGreater(sample["chroma"], .4)
        self.assertEqual(json.loads(json.dumps(sample, allow_nan=False)), sample)

    def test_reject_mask_border_blank_ambiguous_and_flat_color(self):
        frame = picture(198)
        for x, y in ((189, 65), (0, 400), (-1, 200), (1280, 200), (210, 170), (400, 720)):
            self.assertEqual(ball_cues.sample(frame, x, y), {})
        frame[:, 189:] = (0, 0, 255)
        self.assertEqual(ball_cues.sample(frame, 189, 372), {})
        self.assertEqual(ball_cues.sample(frame, 1050, 550), {})
        frame[360:385, 180:208] = (5, 1, 0)
        self.assertEqual(ball_cues.sample(frame, 189, 372), {})

    def test_wrap_and_outlier_rejection_only_use_visible_ball_clicks(self):
        clicks = [click(hue) for hue in (357, 359, 2, 195)]
        clicks.extend([dict(kind="ball", answer="hidden", sample=clicks[-1]["sample"]),
                       dict(clicks[-1], kind="other")])
        result = ball_cues.summarize(clicks)
        self.assertEqual(result["unit"], "degrees")
        self.assertLess(min(result["hue"], 360 - result["hue"]), 4)
        self.assertTrue(8 <= result["tolerance"] <= 26)
        self.assertEqual((result["support"], result["visible"], result["hidden"]), (3, 4, 1))
        json.dumps(result, allow_nan=False)

    def test_no_baseline_from_too_few_mixed_or_invalid_clicks(self):
        a, b = click(194), click(35)
        weak = dict(a, sample={})
        broken = dict(a, sample=dict(a["sample"], hue=float("nan")))
        for answers in ([], [a] * 2, [a, b] * 4, [a, a, a, weak, broken], [None, weak, b]):
            self.assertEqual(ball_cues.summarize(answers), {})
