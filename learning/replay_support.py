"""Shared offline experiment safeguards. No test-set evaluation or model export."""
from pathlib import Path

import numpy as np

from train import used


def sources(reviews, *, bursts=False):
    """Keep one primary review per source. A physical session stays in one split."""
    sessions, files, chosen = {}, {}, {}
    for review in reviews:
        split, session, digest = (review[k] for k in ("split", "session", "sourceId"))
        if not session or not digest or split not in ("train", "validation", "test"):
            raise ValueError("Missing or invalid physical session, split or sourceId")
        if sessions.setdefault(session, split) != split:
            raise ValueError("A physical session spans multiple splits")
        if split != "test" and used(session).exists():
            raise ValueError("A final session can never be reused for tuning")
        if files.setdefault(digest, (session, split)) != (session, split):
            raise ValueError("A source has conflicting session assignments")
        if split == "test" or review.get("passId", "1") != "1":
            continue
        if (Path(review["path"]).name == "burst.json") == bursts:
            chosen.setdefault(digest, review)
    return [chosen[key] for key in sorted(chosen)]


def quantile(values, q=0.95):
    return round(float(np.quantile(values, q)), 4) if len(values) else None


def ratio(numerator, denominator):
    return round(float(numerator / denominator), 4) if denominator else None
