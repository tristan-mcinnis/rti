# RTI v2: project contract

Guidance for coding agents (AGENTS.md links here). The goal, targets and
milestones are in `docs/v2/GOAL.md`; the file format is in `engine/README.md`.

## What RTI is

Start it and forget it. Hex records each meeting on the Mac. `rti` turns every
meeting into a linked record (client, project, people, time, facts) and
answers recall questions from it in under 2 seconds. The menubar app is the
surface: a recall panel (⌃⌥Space), a research window (⌃⌥R) and background sync.
Soniox is the after-call transcript option (`rti upgrade`).

## Layout

- `engine/`: the Rust `rti` binary. It owns the data model, import, linking,
  facts, recall, research progress, the model step and the eval.
- `engine/eval/`: the invented corpus, `cases.json` and `baseline.json`.
  Never put real client material here.
- `mac/`: `RTIv2`, a SwiftPM menubar app. It calls `rti` and keeps no meeting
  state of its own.
- `scripts/v2-package.sh` builds `RTI v2.app` with the engine inside it;
  `scripts/v2-loc.sh` reports lines for the size goal.

## Build and verify

    cd engine && cargo test && cargo build --release
    engine/target/release/rti --root engine/eval/corpus eval -v
    scripts/v2-package.sh            # macOS only

CI (`.github/workflows/engine.yml`) runs tests with warnings as errors, the
eval gate on Linux and macOS, packages the app and uploads it. A change that
drops any eval score below `baseline.json` fails. Raise the baseline only with
`--write-baseline` after a real improvement.

## Rules

- **Files are the record; `rti.db` is an index.** It can always be deleted
  and rebuilt with `rti reindex`. No state lives only in the database.
- **The full transcript is first-class.** Every fact cites a line
  (`<meeting id>@mm:ss`). A missing line, or one heard under 0.8 confidence,
  is answered "Unverified", never asserted.
- **Unlinked beats wrong.** A meeting without a confident project match stays
  unlinked; `project:` in `meeting.md` always wins.
- **No model on the hot path when a fact answers it.** The model writes one
  sentence for passage answers and extracts cited facts after a call.
- **`meeting.md` belongs to the user after import.** `rti sync` writes it once.
  `transcript.md` is rewritten only when its source changed, and never after
  `rti upgrade` (sync then updates `transcript.live.md`).
- **Secrets** go through the environment (`RTI_LLM_KEY`, `SONIOX_API_KEY`) or
  RTI's saved `credentials.json`, never argv, never the repo.
- **Delete before adding.** Every milestone leaves the line count lower.
- Hex stays an unmodified separate app; `rti` only reads its meetings folder.
