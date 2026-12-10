#!/usr/bin/env python3
"""Scores the pipeline: for each condition (script = a perfect transcript,
clean = Hex on clean speech, degraded = Hex on noisy telephone-band speech)
it writes Hex meeting folders from the per-line transcripts, runs `rti sync`,
checks the links and asks every question.

    python3 e2e/score.py RTI_BIN TRANSCRIPTS_DIR OUT_DIR

TRANSCRIPTS_DIR/<condition>/<hex_id>/<n>.txt holds Hex's text for line n.
Writes OUT_DIR/results.json and OUT_DIR/results.md.
"""
import json, shutil, subprocess, sys, unicodedata
from datetime import datetime
from pathlib import Path

here = Path(__file__).resolve().parent
rti, transcripts, out = str(Path(sys.argv[1]).resolve()), Path(sys.argv[2]).resolve(), Path(sys.argv[3]).resolve()
calls = json.loads((here / "calls.json").read_text(encoding="utf-8"))
out.mkdir(parents=True, exist_ok=True)

def cer(ref, hyp):
    """Character error rate over letters, digits and CJK, ignoring case and punctuation."""
    keep = lambda s: [c for c in s.lower() if unicodedata.category(c)[0] in "LN"]
    r, h = keep(ref), keep(hyp)
    d = list(range(len(h) + 1))
    for i, rc in enumerate(r, 1):
        prev, d[0] = d[0], i
        for j, hc in enumerate(h, 1):
            prev, d[j] = d[j], min(d[j] + 1, d[j - 1] + 1, prev + (rc != hc))
    return d[len(h)] / max(1, len(r))

def run(root, *args):
    p = subprocess.run([rti, "--root", str(root), *args], capture_output=True, text=True, encoding="utf-8")
    if p.returncode:
        raise SystemExit(f"rti {' '.join(args)} failed: {p.stderr}")
    return p.stdout

results = {}
for cond in ("script", "clean", "degraded"):
    base = out / cond
    shutil.rmtree(base, ignore_errors=True)
    root = base / "root"
    shutil.copytree(here / "root", root)
    hex_dir = base / "hex"
    (root / "rti.json").write_text(json.dumps({"hex_dirs": [str(hex_dir)]}))
    errors, chars = [], 0
    for m in calls["meetings"]:
        ms = int(datetime.fromisoformat(m["started"].replace("Z", "+00:00")).timestamp() * 1000)
        hex_id = f"{ms}-{m['hex_id']}"
        d = hex_dir / hex_id
        d.mkdir(parents=True)
        (d / "manifest.json").write_text(json.dumps({"id": hex_id, "status": "complete", "created_at_ms": ms,
            "duration_ms": 120_000, "calendar": {"title": m["title"], "attendees": m["attendees"]}}, ensure_ascii=False), encoding="utf-8")
        lines = []
        for n, (start, leg, text) in enumerate(m["lines"]):
            if cond == "script":
                heard = text
            else:
                f = transcripts / cond / m["hex_id"] / f"{n}.txt"
                heard = f.read_text(encoding="utf-8").strip() if f.exists() else ""
                errors.append(cer(text, heard) * len(text))
                chars += len(text)
            lines.append(json.dumps({"source": "microphone" if leg == "mic" else "system", "start_ms": start * 1000,
                                     "end_ms": start * 1000 + 4000, "text": heard}, ensure_ascii=False))
        (d / "transcript.ndjson").write_text("\n".join(lines) + "\n", encoding="utf-8")
    run(root, "sync")
    links = {}
    for line in run(root, "reindex").splitlines():
        parts = line.split("\t")
        if parts[0] in calls["links"]:
            want = calls["links"][parts[0]]
            links[parts[0]] = {"want": want, "line": line.strip(), "ok": len(parts) > 1 and parts[1] == want}
    asked = []
    for q in calls["questions"]:
        a = json.loads(run(root, "ask", q["q"], "--json"))
        hit = any(e.lower() in a["answer"].lower() for e in q["expect"])
        if a["kind"] in ("unverified", "none"):
            verdict = {"unverified": "unverified", "none": "no answer"}[a["kind"]]
        else:
            verdict = "correct" if hit else "wrong"
        asked.append({"q": q["q"], "expect": q["expect"], "answer": a["answer"], "kind": a["kind"], "verdict": verdict})
    counts = {v: sum(1 for a in asked if a["verdict"] == v) for v in ("correct", "unverified", "no answer", "wrong")}
    results[cond] = {"cer": round(sum(errors) / chars, 3) if chars else 0.0, "links": links, "answers": asked, "counts": counts}

(out / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")
md = ["| Condition | Character error | Links right | Correct | Unverified | No answer | Wrong |", "| --- | --- | --- | --- | --- | --- | --- |"]
for cond, r in results.items():
    c = r["counts"]
    md.append(f"| {cond} | {r['cer']:.1%} | {sum(l['ok'] for l in r['links'].values())} of {len(calls['links'])} | {c['correct']} | {c['unverified']} | {c['no answer']} | {c['wrong']} |")
md.append("")
for cond, r in results.items():
    md.append(f"**{cond}**")
    for a in r["answers"]:
        md.append(f"- {a['verdict']}: {a['q']} -> {a['answer'][:90]}")
    md.append("")
(out / "results.md").write_text("\n".join(md), encoding="utf-8")
print("\n".join(md))
