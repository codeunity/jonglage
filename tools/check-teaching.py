"""Fail closed on unexpected files in a teaching patch, including intermediate commits.

Run from the checkout root against the intended remote base before publishing.
Separate source review is required. File type checks cannot prove anonymization.
"""
import argparse
import re
import subprocess


ALLOWED = set("""
.gitignore Cargo.toml README.md tools/check-teaching.py
src/audit.rs src/audit/tests.rs src/capture.rs src/desktop.rs src/desktop/dialogs.rs
src/desktop/live.rs src/desktop/recording.rs src/desktop/sampling.rs src/desktop/teaching.rs
src/desktop/tests.rs src/desktop/view.rs src/game.rs src/game/tests.rs src/learning.rs
src/main.rs src/quick.rs src/record.rs src/record/microphone.rs src/replay.rs src/site.rs
learning/annotations.py learning/classifiers.py learning/contacts.py learning/demo.py
learning/install.ps1 learning/manage.py learning/proposals.py learning/replay.py
learning/replay_geometry.py learning/replay_support.py learning/requirements.txt
learning/review.py learning/scoring.py learning/storage.py learning/timing.py
learning/totals.py learning/train.py learning/vision.py learning/vision_detector.rs
learning/vision_models.py learning/test_contacts.py learning/test_experiments.py
learning/test_proposals.py learning/test_review.py learning/test_timing.py
learning/test_training.py learning/guided.py learning/guided_ui.py
learning/test_guided.py learning/test_guided_ui.py
learning/coach.py learning/test_coach.py learning/test_score_path.py
learning/ball_guide.py learning/test_ball_guide.py
learning/experiment_guide.py learning/test_experiment_guide.py
learning/sessions.py learning/session_review.py learning/test_sessions.py
learning/video_library.py learning/test_video_library.py
learning/session_fit.py learning/test_session_fit.py
learning/lesson_prompts.py learning/test_lesson_prompts.py
learning/ball_cues.py learning/test_ball_cues.py
""".split())
# Literal machine paths, embedded media, common credential formats, or serialized sessions.
PRIVATE = re.compile(
    rb"(?i)(?:[a-z]:[\\/]+users[\\/]+|/(?:users|home)/[^/\s]+/|data:\w+/\w+;base64,[a-z0-9+/]{128}"
    rb"|-----BEGIN [\w ]*PRIVATE KEY|gh[pousr]_[a-z0-9]{30,}|github_pat_[a-z0-9_]{40,}"
    rb"|^\s*\{\s*\"type\"\s*:\s*\"(?:ball|pose|decision|tick)\".{20,}$)", re.M)


def git(*args):
    return subprocess.check_output(["git", *args])


def check(revision, names):
    count = 0
    for name in filter(None, names.decode().split("\0")):
        if name not in ALLOWED:
            raise SystemExit("Unexpected file in teaching patch. Review the allowlist before publishing.")
        data = git("show", f"{revision}:{name}")
        mode = (git("ls-tree", revision, "--", name) if revision else git("ls-files", "-s", "--", name))
        # Existing public referee tests contain inline JSONL examples. Scan all
        # added lines of each commit while checking the entire blob's type.
        pair = [revision + "^", revision] if revision else ["--cached", "HEAD"]
        diff = git("diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--text",
                   "--unified=0", *pair, "--", name)
        additions = b"\n".join(line[1:] for line in diff.splitlines() if line.startswith(b"+"))
        if (not mode.startswith(b"100644 ") or b"\0" in data or len(data) > 512_000
                or PRIVATE.search(additions)):
            raise SystemExit(f"Review flagged source or file type in {name}")
        data.decode("utf-8")
        count += 1
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", help="Upstream Git ref already reviewed for publication")
    args = parser.parse_args()
    base = git("rev-parse", "--verify", f"{args.base}^{{commit}}").decode().strip()
    git("merge-base", "--is-ancestor", base, "HEAD")
    commits = git("rev-list", f"{base}..HEAD").decode().splitlines()
    for commit in commits:
        if len(git("show", "-s", "--format=%P", commit).split()) != 1:
            raise SystemExit("Review merge history separately")
        check(commit, git("diff", "--no-renames", "--name-only", "-z", commit + "^", commit))
    staged = check("", git("diff", "--cached", "--no-renames", "--name-only", "-z", "HEAD"))
    print(f"Checked {len(commits)} outgoing commits and {staged} staged files.")


if __name__ == "__main__":
    main()
