"""Control the private learning vault from Teaching or a local terminal."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

import storage

WINDOWS = ("sessions", "guided", "review", "coach", "balls", "check-vision", "check-replay", "studies")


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


def explain_pilot(result):
    print("Timing check passed." if result["passed"] else "Timing check still needs examples.")
    print(f"Matched scoring contacts    {result['matched']} / 20 required")
    if result["p95Ms"] is not None:
        print(f"Agreement within 125 ms     {result['agreement']:.1%} (need 90% or more)")
        print(f"95th percentile difference  {result['p95Ms']} ms (need under 100 ms)")
    for reason, count in result["excludedWindows"].items():
        print(f"Excluded {count} clips. {reason}")
    if result["passed"]:
        print("Review another play session as Validation. Reserve two more as Test before "
              "training a model for live use. Then choose Train.")
    else:
        print("\n1. Record Team play with the laptop camera. Choose Video only.")
        print("2. Open the ZIP in Review. Assign Train and mark contacts. In each clip,")
        print("   press V only for clear laptop footage, then Enter. Press S to save.")
        print("3. Check that the summary includes timed clips. Seal and choose Finish.")
        print("4. Later, open the same ZIP as pass 2. Repeat without revealing the calls.")
        print("   Pilot uses the first saved copy of each pass. Add new ZIPs if needed.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=[*WINDOWS, "footage", "pilot", "diagnose", "train", "models", "rules",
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
        if os.environ.get("JONGLAGE_INTERACTIVE") == "1":
            explain_pilot(result)
        else:
            print(json.dumps(result, indent=2))
    elif action == "train":
        if os.environ.get("JONGLAGE_INTERACTIVE") == "1":
            import annotations
            result = annotations.pilot()
            if not result["passed"]:
                print("Before training, check your timing in Pilot.\n")
                explain_pilot(result)
                return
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
        if action in ("guided", "review", "coach") and footage.is_file():
            os.environ.setdefault("JONGLAGE_FOOTAGE", json.loads(footage.read_bytes())["folder"])
        if action in WINDOWS and action != "review":
            try:
                if action == "sessions" or (
                        os.environ.get("JONGLAGE_DASHBOARD") and action in ("guided", "coach")):
                    import sessions
                    return sessions.run(args.args[0] if args.args else None)
                if action == "coach":
                    import coach
                    return coach.run(args.args[0] if args.args else None)
                if action == "balls":
                    import ball_guide
                    return ball_guide.run()
                if action.startswith("check-") or action == "studies":
                    import experiment_guide
                    return experiment_guide.run(action.removeprefix("check-"))
                import guided
                return guided.main(args.args)
            except ModuleNotFoundError as exc:
                if exc.name == "PySide6":
                    raise RuntimeError(r"To enable video review, update the teaching tools with learning\install.ps1.") from exc
                raise
        if action == "review" and os.environ.get("JONGLAGE_INTERACTIVE") == "1":
            # Run the picker in this process. It owns its own GUI and needs
            # neither a terminal nor a second Python interpreter.
            import review
            return review.main(args.args)
        script = Path(__file__).with_name(action + ".py")
        console = dict(stdin=sys.stdin, stdout=sys.stdout, stderr=sys.stderr) if os.environ.get("JONGLAGE_INTERACTIVE") == "1" else {}
        return subprocess.run([sys.executable, script, *args.args], **console).returncode


def desktop_console():
    # Rust deliberately passes null streams. The tool has its own new
    # console and must bind to it before the first prompt or status message.
    sys.stdin = open("CONIN$", "r", encoding="utf-8")
    sys.stdout = open("CONOUT$", "w", encoding="utf-8", buffering=1)
    sys.stderr = sys.stdout


if __name__ == "__main__":
    desktop = os.name == "nt" and os.environ.get("JONGLAGE_INTERACTIVE") == "1"
    console = False
    try:
        if desktop and len(sys.argv) > 1 and sys.argv[1] not in WINDOWS:
            desktop_console()
            console = True
        sys.exit(main())
    except EOFError:
        sys.exit(0)
    except (ValueError, OSError, KeyError, ImportError, RuntimeError, subprocess.SubprocessError) as exc:
        if desktop and not console:
            import ctypes
            ctypes.windll.user32.MessageBoxW(None, str(exc), "Jonglage Teaching", 0x10)
        else:
            print("Teaching stopped.", exc)
        sys.exit(1)
    finally:
        if console and sys.stdin.isatty():
            try:
                input("\nPress Enter to close.")
            except EOFError:
                pass
