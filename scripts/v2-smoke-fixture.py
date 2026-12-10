#!/usr/bin/env python3
"""Builds a throwaway RTI folder for the app smoke tests (macOS and Windows CI).

It copies the invented eval corpus, then adds a Hex meetings folder holding
one meeting still recording: the first 30 minutes of the invented Shanghai
group, as Hex's rolling transcript. The research window then has a live group
to show, and `rti sync` has nothing finished to import.

    python3 scripts/v2-smoke-fixture.py OUT_DIR
"""
import json, re, shutil, sys, time
from pathlib import Path

repo = Path(__file__).resolve().parent.parent
out = Path(sys.argv[1]).resolve()
shutil.rmtree(out, ignore_errors=True)
root, hex_dir = out / "root", out / "hex"
shutil.copytree(repo / "engine/eval/corpus", root)
(root / "rti.db").unlink(missing_ok=True)
(root / "rti.json").write_text(json.dumps({"hex_dirs": [str(hex_dir)]}), encoding="utf-8")

src = next((repo / "engine/eval/corpus/meetings").rglob("*shanghai-group-2/transcript.md"))
now = int(time.time() * 1000)
meeting = hex_dir / f"{now}-smoke"
meeting.mkdir(parents=True)
(meeting / "manifest.json").write_text(json.dumps({
    "schema_version": 1, "id": f"{now}-smoke", "title": "燕麦饮 座谈会 第3组", "status": "recording",
    "created_at_ms": now - 30 * 60_000, "calendar": {"title": "燕麦饮 座谈会 第3组", "attendees": []}}, ensure_ascii=False), encoding="utf-8")
lines = []
for line in src.read_text(encoding="utf-8").splitlines():
    m = re.match(r"\[(\d+):(\d\d)\] (Me|Them): (.*)", line)
    if not m:
        continue
    ms = (int(m[1]) * 60 + int(m[2])) * 1000
    if ms > 30 * 60_000:
        break
    source = "microphone" if m[3] == "Me" else "system"
    lines.append(json.dumps({"source": source, "start_ms": ms, "end_ms": ms + 3000, "text": m[4]}, ensure_ascii=False))
(meeting / "transcript.rolling.ndjson").write_text("\n".join(lines) + "\n", encoding="utf-8")
print(root)
