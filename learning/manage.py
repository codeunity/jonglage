"""Control the private learning vault from Teaching or a local terminal."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

import storage


def choices():
    import train
    roots = []
    for path in sorted(train.vault().glob("*/receipt.json"), key=lambda p: p.stat().st_mtime, reverse=True):
        try:
            data = train.receipt(path.parent)
        except (ValueError, KeyError, OSError):
            print("Unavailable model", path.parent.name[:12])
            continue
        roots.append(path.parent)
        metric = data.get("final", {}).get("model", data["validation"][data["name"]])
        phase = "Approved" if data["eligible"] else "Shadow only"
        print(f"{len(roots)}. {path.parent.name[:12]}  {data['name']}  {phase}")
        print("   ", metric.get("misses", 0), "missed,", metric.get("extras", 0),
              "extra,", metric.get("exact", 0), "exact rounds")
    return roots


def select(root, mode):
    import train
    selection = storage.ROOT / "selection.json"
    if mode == "rules":
        selection.unlink(missing_ok=True)
    else:
        data = train.receipt(root)
        if mode not in ("active", "shadow") or mode == "active" and not data["eligible"]:
            raise ValueError("This model is eligible for shadow comparison only")
        storage.save(selection, dict(id=root.name, mode=mode, receipt=train.digest(root / "receipt.json")))
    print("Selected", mode, "for the next game launch")


def models():
    import train
    selection = storage.ROOT / "selection.json"
    if selection.exists():
        try:
            current = train.read(selection)
            print("Selected on restart", current["mode"], current["id"][:12])
        except (ValueError, KeyError):
            print("Invalid selection. The game will use standard rules.")
    roots = choices()
    if not roots:
        print("No candidates yet. Use Review and Pilot first, then Train.")
    if not sys.stdin.isatty() or (not roots and not selection.exists()):
        return
    print("\nR restores standard rules. Enter closes this menu.")
    chosen = input("Model number or R > ").strip().lower()
    if chosen == "r":
        select(None, "rules")
        return
    if not chosen:
        return
    if not chosen.isdigit() or not 1 <= int(chosen) <= len(roots):
        raise ValueError("Unknown model number")
    root = roots[int(chosen) - 1]
    data = train.receipt(root)
    print("Validation rules", data["rules"])
    for name, result in data["validation"].items():
        print(name, result)
    if "final" in data:
        print("Final result", {k: v for k, v in data["final"].items() if k != "shadow"})
    print("S compares in the background without changing the score.")
    print("E checks shadow agreement and consumes the reserved final test sessions once.")
    if data["eligible"]:
        print("A activates this model for Team play.")
    action = input("Choose an action or Enter to cancel > ").lower().strip()
    if action in ("s", "a"):
        select(root, "active" if action == "a" else "shadow")
    elif action == "e":
        files = list(storage.RECORDINGS.glob("*.tracking.jsonl")) + list(storage.RECORDINGS.glob("*.zip"))
        train.final_test(root, files)
        # Evaluation adds evidence to the receipt. Preserve existing shadow choice.
        if selection.exists() and train.read(selection).get("id") == root.name and train.read(selection)["mode"] == "shadow":
            select(root, "shadow")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["review", "footage", "pilot", "diagnose", "train", "models", "rules",
                                          "vision", "replay", "contacts", "proposals", "demo", "timing", "totals"])
    parser.add_argument("args", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    action = args.action
    footage = storage.ROOT / "footage.json"
    if action == "footage":
        if not args.args:
            footage.unlink(missing_ok=True)
            print("Removed local folder shortcut. The original footage is unchanged.")
        elif len(args.args) == 1 and Path(args.args[0]).is_dir():
            storage.save(footage, {"folder": str(Path(args.args[0]).resolve())})
            print("Added a local shortcut to Review. No footage was copied.")
        else:
            raise ValueError("Choose one folder containing WebM recordings")
    elif action == "pilot":
        import annotations
        result = annotations.pilot()
        print(json.dumps(result, indent=2))
        if not result["passed"]:
            print("Repeat the same blind training windows as pass 2. Need at least 20 matching "
                  "points, 90% agreement within 125 ms and p95 disagreement under 100 ms.")
    elif action == "train":
        import train
        train.fit()
    elif action == "models":
        models()
    elif action == "rules":
        select(None, "rules")
    elif action == "diagnose":
        from classifiers import export
        if not args.args:
            raise ValueError("Pass a closed ZIP or tracking file")
        for path in args.args:
            result = export(Path(path))
            print(len(result["calls"]), "calls,", len(result["candidates"]), "eligible decisions.")
            print("Exact replay verified." if result["parity"] else "Diagnostic only. Exact replay unavailable.")
    else:
        if action == "review" and footage.is_file():
            os.environ.setdefault("JONGLAGE_FOOTAGE", json.loads(footage.read_bytes())["folder"])
        script = Path(__file__).with_name(action + ".py")
        console = dict(stdin=sys.stdin, stdout=sys.stdout, stderr=sys.stderr) if os.environ.get("JONGLAGE_INTERACTIVE") == "1" else {}
        return subprocess.run([sys.executable, script, *args.args], **console).returncode


if __name__ == "__main__":
    # The dashboard detaches its original Windows console. Always use the
    # interactive child's own console handles, including after FreeConsole.
    if os.name == "nt" and os.environ.get("JONGLAGE_INTERACTIVE") == "1":
        sys.stdin = open("CONIN$", "r", encoding="utf-8")
        sys.stdout = open("CONOUT$", "w", encoding="utf-8", buffering=1)
        sys.stderr = sys.stdout
    try:
        sys.exit(main())
    except EOFError:
        sys.exit(0)
    except (ValueError, OSError, KeyError, subprocess.SubprocessError) as exc:
        print("Teaching stopped.", exc)
        sys.exit(1)
    finally:
        if os.environ.get("JONGLAGE_INTERACTIVE") == "1" and sys.stdin.isatty():
            try:
                input("\nPress Enter to close.")
            except EOFError:
                pass
