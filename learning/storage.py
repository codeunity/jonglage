"""Shared file conventions for the optional, local-only teaching tools."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import tempfile
from zipfile import ZipFile


HOME = Path(os.environ.get("JONGLAGE_HOME") or
            Path(os.environ.get("LOCALAPPDATA") or Path.home()) / "Jonglage").resolve()
ROOT = HOME / "learning"
RECORDINGS = HOME / "recordings"


@contextmanager
def tracking(path):
    path = Path(path)
    if path.suffix.lower() == ".zip":
        with ZipFile(path) as archive:
            logs = [entry for entry in archive.infolist() if entry.filename.endswith(".tracking.jsonl")]
            if len(logs) != 1:
                raise ValueError("Expected exactly one native tracking log")
            with archive.open(logs[0]) as stream:
                yield stream
    else:
        with path.open("rb") as stream:
            yield stream


def rows(path):
    with tracking(path) as stream:
        while line := stream.readline(1024 * 1024):
            if len(line) >= 1024 * 1024:
                raise ValueError("Oversized tracking row")
            if line.strip():
                yield json.loads(line)


def header(path):
    path = Path(path)
    if path.name == "burst.json":
        return json.loads(path.read_bytes())
    reader = rows(path)
    try:
        start = next(reader, {})
    finally:
        reader.close()
    if start.get("type") != "start" or start.get("version") != 1:
        raise ValueError("Expected a native version 1 tracking log")
    return start


def source_id(path):
    """Renaming, extracting a log, or re-zipping it preserves its identity."""
    path = Path(path)
    if path.name != "burst.json":
        with tracking(path) as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    data = path.read_bytes()
    digest = hashlib.sha256(data)
    for frame in json.loads(data)["frames"]:
        name = frame["file"]
        image = path.parent / name
        if (not name or Path(name).name != name or ":" in name or image.suffix != ".png"
                or image.resolve().parent != path.parent.resolve()):
            raise ValueError("Invalid local burst frame")
        with image.open("rb") as stream:
            digest.update(hashlib.file_digest(stream, "sha256").digest())
    return digest.hexdigest()


def save(path, data, *, exclusive=False):
    """Flush before publishing. Exclusive writes never reuse a sealed name."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
        tmp = Path(out.name)
        try:
            out.write(json.dumps(data, allow_nan=False, sort_keys=True,
                                 separators=(",", ":")).encode())
            out.flush()
            os.fsync(out.fileno())
        except BaseException:
            out.close()
            tmp.unlink(missing_ok=True)
            raise
    try:
        if exclusive:
            os.link(tmp, path)
        else:
            tmp.replace(path)
    finally:
        tmp.unlink(missing_ok=True)
