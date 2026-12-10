#!/usr/bin/env python3
"""macOS only: speaks every line of calls.json with `say` into 16 kHz mono
WAV files, one per line, plus a degraded copy (noise at 0 dB SNR, telephone
band, quieter) of each. Writes OUT/<condition>/<hex_id>/<n>.wav and
OUT/voices.json.

    python3 e2e/make_audio.py OUT
"""
import json, random, re, struct, subprocess, sys, wave
from pathlib import Path

here = Path(__file__).resolve().parent
out = Path(sys.argv[1])
calls = json.loads((here / "calls.json").read_text(encoding="utf-8"))

voices = []
for line in subprocess.run(["say", "-v", "?"], capture_output=True, text=True).stdout.splitlines():
    m = re.match(r"(.+?)\s+([a-z]{2}_[A-Z]{2})\s+#", line)
    if m:
        voices.append((m[1].strip(), m[2]))

def pick(locale, prefer):
    names = [n for n, l in voices if l == locale]
    for p in prefer:
        if p in names:
            return p
    if names:
        return names[0]
    raise SystemExit(f"no {locale} voice; installed: {voices}")

chosen = {
    ("en", "mic"): pick("en_US", ["Samantha", "Alex", "Allison"]),
    ("en", "system"): pick("en_GB", ["Daniel", "Kate", "Serena"]),
    ("zh", "mic"): pick("zh_CN", ["Tingting", "Lili", "Ting-Ting"]),
    ("zh", "system"): pick("zh_CN", ["Tingting", "Lili", "Ting-Ting"]),
}

def read(path):
    with wave.open(str(path)) as w:
        return list(struct.unpack(f"<{w.getnframes()}h", w.readframes(w.getnframes())))

def write(path, samples):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(16000)
        w.writeframes(struct.pack(f"<{len(samples)}h", *[max(-32768, min(32767, int(s))) for s in samples]))

def degrade(samples, rng):
    # Telephone band (a 4-tap average halves the top end), half the level,
    # then white noise as loud as the speech (0 dB SNR).
    low = [sum(samples[max(0, i - 3):i + 1]) / 4 for i in range(len(samples))]
    quiet = [s * 0.5 for s in low]
    power = (sum(s * s for s in quiet) / max(1, len(quiet))) ** 0.5
    return [s + rng.gauss(0, power) for s in quiet]

rng = random.Random(7)
for m in calls["meetings"]:
    for cond in ("clean", "degraded"):
        (out / cond / m["hex_id"]).mkdir(parents=True, exist_ok=True)
    for n, (_, leg, text) in enumerate(m["lines"]):
        aiff = out / "tmp.aiff"
        clean = out / "clean" / m["hex_id"] / f"{n}.wav"
        subprocess.run(["say", "-v", chosen[(m["language"], leg)], "-o", str(aiff), text], check=True)
        subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", str(aiff), str(clean)], check=True)
        write(out / "degraded" / m["hex_id"] / f"{n}.wav", degrade(read(clean), rng))
(out / "tmp.aiff").unlink(missing_ok=True)
(out / "voices.json").write_text(json.dumps({f"{k[0]}-{k[1]}": v for k, v in chosen.items()}, indent=1))
print(json.dumps({f"{k[0]}-{k[1]}": v for k, v in chosen.items()}))
