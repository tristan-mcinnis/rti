# RTI v2: the plan, step by step

The five steps, in order: question the requirements, delete, simplify, speed
up, then automate. Each step below says what was done and what is left.

## 1. Question every requirement

A requirement stays only if Tristan asked for it in his own words. "A
previous version had it" is not a reason.

| Requirement | Whose | Kept because |
| --- | --- | --- |
| Every meeting is captured without thought, on Mac and Windows | Tristan | Hex already does this on both, and he uses it daily. RTI stops recording. |
| Ask a question, get the answer in under 2 s ("how many cities" gives "2") | Tristan | This is the reason RTI exists. |
| In a research group: elapsed time, guide position, what is answered, what to go back to, themes | Tristan | It is only possible live, so it can't be left to later tools. |
| The full transcript stays, and every claim cites a line; doubtful lines are never asserted | Tristan | Wrong facts from bad transcripts were his main worry. |
| Soniox remains an option | Tristan | It is better on Mandarin until the bake-off says otherwise. |
| One installer and one log per platform, as simple as possible | Tristan | |

Questioned and dropped: live copilot cards, the codebook, live notes, chat
threads and their asset store, screenshots and OCR, the workspace, sidebar
and Lite mode, the sessions browser, the command palette, meeting briefs,
in-app settings screens, a folder picker, RTI's own recorder and its live
Soniox streaming. None of them is one of the six requirements, and
`/meeting` and the findings skills already do the analysis after a call.

## 2. Delete

| Delete | Lines | Status |
| --- | --- | --- |
| The Swift RTI app, its tests and tooling | about 101,000 | `scripts/v2-retire-swift.sh` is ready and was checked on a scratch copy. It runs after the bake-off and two weeks of real use, because it is the recorder Tristan uses today. |
| The Mac folder picker and UserDefaults | 15 | Done. The folder is `~/RTI`, or `RTI_ROOT`. |
| A separate settings store | n/a | Never built. One `rti.json`, optional. |

Expect to put about 10% back. The likely candidates are a live Soniox leg
for Mandarin, if Hex loses the bake-off on Chinese, and naming speakers by
voice. Each comes back only when a real call shows it is needed.

## 3. Simplify

What remains, and why each part exists:

- **`rti`, one Rust binary (about 3,000 lines).** It holds the data model,
  import, linking, facts, recall, research progress, the Soniox upgrade, the
  eval and the log. One binary keeps the logic identical on both platforms.
- **Plain files are the record; `rti.db` is a rebuildable index.** People and
  agents can read and edit the files. The index builds itself on first use.
- **Two thin native shells:** `RTI v2.app` (Swift, menubar) and `rti-app.exe`
  (tray and one window). Each has a hotkey that asks, a hotkey for research,
  a sync timer, "open folder" and "open log". Both call `rti` for everything
  and keep no state. On 2026-12-10 the owner asked for the Windows app to look
  exactly like Hex, so `rti-app.exe` moved from plain Win32 to Rune, the MIT
  toolkit Hex is drawn with, at Hex's pinned rev, reusing Hex's theme, metrics
  and layout code (`engine/app/`).
- **One log per platform.** The engine logs every command, and the apps log
  start, hotkeys and sync to the same file:

  | | macOS | Windows |
  | --- | --- | --- |
  | Installer | `RTI-v2.dmg` (drag to Applications) | `RTI-Setup.exe` (per user, no admin) |
  | Log | `~/Library/Logs/RTI/rti.log` | `%LOCALAPPDATA%\RTI\logs\rti.log` |
  | RTI folder | `~/RTI` | `%USERPROFILE%\RTI` |
  | Hex meetings (read only) | `~/Library/Application Support/hex/meetings` | `%APPDATA%\hex\meetings` |
  | Hotkeys | ⌃⌥Space ask, ⌃⌥R research | Ctrl+Alt+Space, Ctrl+Alt+R |

## 4. Speed up (measured in CI)

| | macOS | Windows |
| --- | --- | --- |
| Engine answer (fact or passage) | under 1 ms (eval p95 0.13 ms) | 10 ms per `rti ask`, process start included |
| `rti sync` | 70 ms, 4.9 MB peak | 61 ms |
| App answer, first question (builds the index) | 0.9 s | under 1 s |
| App idle | 106 MB RSS, 0% CPU | 17 MB working set, 0.09 s CPU in 30 s |
| Hex transcription (Cohere Nano, CPU) | | 0.9 s a line, model load included |

The next speed-up is the Mac app's 106 MB at idle, against 17 MB for the
Windows app. Most of it is AppKit and the two windows kept alive. That is
fine for now.

## 5. Automate (last)

- CI on every change: unit tests, the eval gate, the held-out report, both
  installers, and a smoke test of both installed apps (launch, hotkeys,
  question, research view, screenshot, memory).
- `e2e`: speech to answer through Hex's real transcription.
- Sync every 10 minutes in both apps.
- Not yet automated, on purpose: `rti extract` after each call (it costs a
  model call; run by hand until its facts are trusted) and the backfill of
  past transcripts (after real use).
