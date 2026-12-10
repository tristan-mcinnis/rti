# End-to-end test

Real speech recognition, invented calls. `.github/workflows/e2e.yml`:

1. **Speak** (macOS runner): `make_audio.py` speaks each line of `calls.json`
   with `say` (English: two voices; Mandarin: a zh_CN voice) into 16 kHz WAV,
   and makes a degraded copy (telephone band, half level, noise as loud as
   the speech).
2. **Transcribe** (Linux runner): Hex's released Linux build, unmodified,
   transcribes each line with Cohere Transcribe 2 Nano (`hex model
   transcribe`, the same engine its Meetings use).
3. **Score**: `score.py` writes Hex meeting folders for three conditions (the
   script itself, clean, degraded), runs `rti sync`, and checks links and
   answers. `root/` holds the invented client, projects, people and cited
   facts.

Verdicts: correct (the answer holds the expected text), unverified (the
engine declined to assert it), no answer, wrong (asserted and not expected).
Wrong is the number that must stay at zero.

Limits: synthesized speech is cleaner than a real call, one line per file
gives Hex perfect segmentation, and the Mandarin is one synthetic voice.
Real recordings on the Mac remain the bake-off.
