"""Small per-shot validator for the desktop setup wizard."""
import argparse
import json
from pathlib import Path

from detect import detect


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["lens", "room"])
    parser.add_argument("photos", nargs="+", type=Path)
    args = parser.parse_args()
    print(json.dumps([p.stem for p in args.photos if detect(p, args.mode == "lens")]))
