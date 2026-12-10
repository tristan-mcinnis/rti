# RTI v2: project contract

Guidance for coding agents (AGENTS.md links here). The goal and targets are in
`docs/v2/GOAL.md`, the plan by the five steps in `docs/v2/PLAN.md`, and the
file format in `engine/README.md`.

## What RTI is

Start it and forget it, on Mac and Windows. Hex records each meeting. `rti` turns every
meeting into a linked record (client, project, people, time, facts) and
answers recall questions from it in under 2 seconds. A thin native app on each
platform is the surface: a recall hotkey (⌃⌥Space / Ctrl+Alt+Space), a
research window (⌃⌥R / Ctrl+Alt+R) and background sync.
Soniox is the after-call transcript option (`rti upgrade`).

## Layout

- `engine/`: the Rust `rti` binary. It owns the data model, import, linking,
  facts, recall, research progress, the model step and the eval.
- `engine/eval/`: the invented corpus, `cases.json` and `baseline.json`.
  Never put real client material here.
- `mac/`: `RTIv2`, a SwiftPM menubar app. `engine/app/`: the Windows tray
  app and window, drawn with Rune (Hex's UI toolkit, same rev and theme) so
  it looks like Hex. Its own Cargo workspace; `cargo run -- --snap out.png
  --scene meetings --theme light` renders a screen headless from
  `fixtures/status.json`. Both apps call `rti` (`rti status --json` for the
  window) and keep no state.
- `packaging/windows/rti.iss`: the per-user Windows installer.
- `e2e/`: speech to answer through Hex's real transcription (CI only).
- `scripts/v2-package.sh` builds `RTI v2.app` with the engine inside it;
  `scripts/v2-loc.sh` reports lines for the size goal.

## Build and verify

    cd engine && cargo test && cargo build --release
    cd engine/app && cargo build     # Windows app (Linux needs libxkbcommon-dev, libwayland-dev)
    engine/target/release/rti --root engine/eval/corpus eval -v
    scripts/v2-package.sh            # macOS only: app and dmg

CI (`.github/workflows/engine.yml`) runs tests with warnings as errors and the
eval gate on Linux, macOS and Windows, builds both installers, installs and
smoke-tests both apps, and reports the held-out eval without gating it. A change that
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
- **One log per platform** (`engine/src/paths.rs`); every command and app
  event goes there. Read text files with `paths::read_text` (CRLF-safe).
- **The held-out set is not for tuning.** Fix general rules on the dev corpus;
  write a fresh held-out set after a round of fixes.
- **Delete before adding.** Every milestone leaves the line count lower.
- Hex stays an unmodified separate app. `rti` only reads its meetings folder;
  the Windows tray may run Hex's own `hex meetings record|stop`. How to use it:
  `docs/v2/USING.md`.
