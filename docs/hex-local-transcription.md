# Local live transcription through Hex (experiment)

RTI can transcribe both legs on this Mac with [Hex](https://github.com/anomalyco/hex)
instead of Soniox. Hex stays a separate, unmodified app; RTI talks to its
authenticated local API on `127.0.0.1`. No audio leaves the Mac for transcription.

## Use it

1. Install and open Hex. Leave it running.
2. Install the model: in Hex's model picker, or `hex model install cohere_transcribe_2_nano`.
3. In RTI, open the menu (or Command+K) and pick **Transcription: Hex (local)**.
4. Start a session as usual (Command+Shift+R).

Optional, per machine:

```bash
defaults write com.tristan.rti.personal rti.stt.hex.model cohere_transcribe_2   # any `hex model list` id
defaults write com.tristan.rti.personal rti.stt.hex.language auto              # or en, zh, ...
```

## How it works

- RTI reads `~/Library/Application Support/hex/local-api.json` (port and token).
- Hex's `/streams` serves one live stream at a time, so it cannot carry RTI's
  mic and system legs together. Instead each leg is cut into speech windows at
  pauses (0.6 s of quiet, at most 12 s) and each window goes to
  `POST /transcriptions`. That works with any Hex model, including clip-only
  ones like Cohere Transcribe 2.
- A window's words land final about 0.6 s after the speaker pauses, plus
  inference time. While someone talks, a provisional pass about once a second
  fills the interim line when Hex is idle.
- Hex admits one clip at a time; the legs (and Hex's own dictation) take turns
  and retry on `429 queue-full`.

## Limits

- No translation, context hints or live speaker diarization on this provider.
- Word times inside a window are estimated from character counts.
- The after-call transcript upgrade still uses Soniox; without a Soniox key it
  is skipped and the live transcript is kept.
- If Hex quits mid-session the legs show reconnecting and resume when it is back.
