#!/usr/bin/env python3
"""Climb measure: reuse baseline answers, score only new RTI requests."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import threading
from urllib.error import URLError

ROOT = Path(__file__).resolve().parent.parent
WORK = ROOT / ".deriveddata/meeting-close"
BASE = "42c9ab12"
CAP = 140
ACTION = "closeLoop"
LOCK = threading.Lock()

spec = importlib.util.spec_from_file_location("score", ROOT / "scripts/meeting-close-eval.py")
score = importlib.util.module_from_spec(spec)
spec.loader.exec_module(score)


def records(path):
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines()]


def baseline():
    cases = {}
    stages = {}
    for row in records(WORK / "baseline.jsonl"):
        cases[row["run"], row["case"]] = row["verdicts"]
        stages[row["run"], row["case"], "recap"] = row["answers"]["recap"]
    for row in records(WORK / "baseline-resume.jsonl"):
        if row.get("event") == "result":
            tag = (row["run"], row["case"])
            stages[(*tag, row["stage"])] = row["result"]
            if row["stage"] == "judge":
                cases[tag] = row["result"]
    common = [case for run, case in cases if run == 1 and all((i, case) in cases for i in (2, 3))]
    if len(common) != 11:
        raise RuntimeError("expected the approved 11-case baseline")
    return cases, stages, common


def export(folder, fixture=None):
    filename = folder / "requests.json"
    if not filename.exists():
        env = dict(os.environ, TEST_RUNNER_RTI_CLOSE_REPLAY_OUTPUT=str(filename),
                   TEST_RUNNER_RTI_CLOSE_REPLAY_ACTION=ACTION)
        if fixture:
            env["TEST_RUNNER_RTI_CLOSE_REPLAY_FIXTURE"] = str(fixture)
        cmd = ["xcodebuild", "-project", "RTI/RTI.xcodeproj", "-scheme", "RTI", "-configuration", "Debug",
               "-destination", "platform=macOS", "-derivedDataPath", ".deriveddata", "-disableAutomaticPackageResolution",
               "-parallel-testing-enabled", "NO", "-only-testing:RTIRenderTests/MeetingCloseReplayTests", "test"]
        with (folder / "export.log").open("w") as log:
            result = subprocess.run(cmd, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=180)
        if result.returncode or not filename.exists():
            raise RuntimeError(f"request export failed; see {folder / 'export.log'}")
    return score.load(filename, fixture or score.FIXTURE)


def key_from_store():
    sys.path.insert(0, str(Path.home() / "skills" / "_lib"))
    from auth import SecretError, secret
    try:
        return secret("DEEPSEEK_API_KEY")
    except SecretError:
        raise RuntimeError("approved 1Password key unavailable; no provider calls made") from None


def run_variant(fixture, fingerprint, reference, common):
    label = "holdout" if fixture else "dev"
    folder = WORK / (label + "-" + fingerprint)
    folder.mkdir(exist_ok=True)
    cases, requests = export(folder, fixture)
    journal = WORK / "climb-receipt.jsonl"
    history = records(journal)
    reserved = {tuple(row["tag"]) for row in history if row.get("event") == "start"}
    results = {tuple(row["tag"]): row["result"] for row in history if row.get("event") == "result"}
    tags = [(run, cid) for run in ([1] if fixture else [1, 2, 3]) for cid in (cases if fixture else common)]
    key = None
    # Sent but unacknowledged requests are never repeated. Read the key only
    # when a request still has enough evidence to make progress.
    for run, cid in tags:
        answer = (label, fingerprint, run, cid, "answer")
        judge = (label, fingerprint, run, cid, "judge")
        if answer not in reserved or (answer in results and judge not in reserved):
            key = key_from_store()
            break
    stopped = threading.Event()

    def record(row):
        with journal.open("a") as stream:
            stream.write(json.dumps(row, ensure_ascii=False) + "\n")
            stream.flush()
            os.fsync(stream.fileno())

    def invoke(tag, fn):
        with LOCK:
            if tag in results:
                return results[tag]
            if tag in reserved or len(reserved) >= CAP or not key or stopped.is_set():
                return None
            record({"event": "start", "tag": tag})
            reserved.add(tag)
        try:
            result = fn()
        except (URLError, TimeoutError, OSError, ValueError, KeyError, IndexError, TypeError) as error:
            with LOCK:
                status = getattr(error, "code", None)
                record({"event": "failed", "tag": tag, "error": type(error).__name__, "status": status})
                if status in (401, 402, 403, 429):
                    stopped.set()
            return None
        with LOCK:
            record({"event": "result", "tag": tag, "result": result})
            results[tag] = result
        return result

    def compare(pair):
        run, cid = pair
        tag = (label, fingerprint, run, cid)
        answer = invoke((*tag, "answer"), lambda: score.post(requests[cid, "ask"], key))
        if not answer:
            return pair, None
        other = "[No comparison answer supplied]" if fixture else reference[run, cid, "recap"]
        verdict = invoke((*tag, "judge"), lambda: score.score_case(cases[cid], {"ask": answer, "recap": other},
                                                                 key, random.Random(f"{run}:{cid}")))
        return pair, verdict["ask"] if verdict else None

    with ThreadPoolExecutor(max_workers=3) as pool:
        verdicts = dict(pool.map(compare, tags))
    values = []
    summary = []
    for run in sorted({i for i, _ in tags}):
        row = [value for (i, _), value in verdicts.items() if i == run]
        useful = sum(bool(v and v["useful"] and v["grounded"]) for v in row)
        unsupported = sum(bool(v and not v["grounded"]) for v in row)
        missing = sum(v is None for v in row)
        print(f"{label} run {run}: {useful}/{len(row)} pass, {unsupported} unsupported, {missing} unavailable")
        summary.append({"run": run, "cases": len(row), "pass": useful, "unsupported": unsupported, "unavailable": missing})
        if fixture:
            values.append(9 if useful >= 3 and unsupported == 0 and missing == 0 else 0)
        else:
            values.append(-unsupported if unsupported else useful)
    (folder / "score.json").write_text(json.dumps(summary, indent=2) + "\n")
    return min(values)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--holdout", action="store_true")
    args = parser.parse_args()
    cases, reference, common = baseline()
    delta = subprocess.check_output(["git", "diff", "--binary", BASE, "--", "RTI/Core", "RTI/Sources"], cwd=ROOT)
    if not delta:
        path = WORK / "climb-baseline-position"
        index = int(path.read_text()) if path.exists() else 0
        values = []
        for i in (1, 2, 3):
            row = [cases[i, c]["ask"] for c in common]
            unsupported = sum(not v["grounded"] for v in row)
            values.append(-unsupported if unsupported else sum(v["useful"] for v in row))
        path.write_text(str((index + 1) % len(values)))
        print(values[index % len(values)])
        return
    fingerprint = hashlib.sha256(delta).hexdigest()[:18]
    print(run_variant(WORK / "holdout.json" if args.holdout else None, fingerprint, reference, common))


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired) as error:
        sys.exit(f"no climb score: {error}")
