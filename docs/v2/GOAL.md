# RTI v2: goal, plan and delete list

## Goal

Start it and forget it. Every meeting becomes a linked record (people, client,
project, time, facts, topics) that answers a recall question correctly in under
2 seconds. The codebase ends smaller than today.

## Done means

Every number below is checked by `rti eval` (engine/), in CI, on every PR.

| Measure | Target | Where it is checked |
| --- | --- | --- |
| Meeting to project | every expected link right, 0 wrong links | `rti eval` |
| Speaker to person | 90% or more of labelled speakers | `rti eval` |
| Recall correctness | 90% or more of questions | `rti eval` |
| Engine latency | p95 under 50 ms per question on the corpus | `rti eval` |
| End-to-end recall | under 2 s, hotkey to answer on screen, one model call at most | on the Mac (M3) |
| Size | Swift + Rust lines fall at every milestone after M1; under 20,000 app lines at the end (today: 64,934 app + 34,351 test lines of Swift) | `scripts/v2-loc.sh` |

A recall answer is correct when it contains the expected text (fact and entity
questions) or when the expected source line is in the top 3 sources (open
questions, where a model writes the final sentence).

## Principles

- **Files are the record; `rti.db` is an index.** Delete it and `rti reindex`
  rebuilds it. Markdown with a little front matter, readable by people and
  agents (the OpenBoard idea).
- **One engine, thin surfaces.** The Rust `rti` binary owns the data model,
  linking and recall. The Mac app records and shows; it does not keep its own
  copy of meeting state.
- **No model on the hot path when a fact answers it.** A fact lookup is a
  SQLite query. A model writes one sentence only when the answer is a passage.
- **Unlinked beats wrong.** A meeting with no confident match stays unlinked.
- **The full transcript is first-class, and every claim cites it.** A fact,
  decision or person link points at the transcript line it came from
  (`<meeting id>@mm:ss`). A fact whose line is missing, or was heard with
  confidence under 0.8, is shown as "Unverified ... check the transcript" and
  never asserted. The eval holds cases for both.
- **Sources are pluggable.** People, projects and meetings each come from one
  reader. The people reader will adopt the format of the existing people files
  on the Mac rather than invent one.
- **Delete before adding.** A milestone that adds code names what it removes.

## The verification loop

```
change -> cargo test -> rti eval (fails below eval/baseline.json) -> line count -> PR
```

- The corpus (`engine/eval/corpus/`) is invented: an English client project,
  a Mandarin focus group, a look-alike distractor project, an internal call and
  a personal call. Nothing in it is real.
- `eval/cases.json` holds the expected links and the recall questions with
  expected answers or sources.
- The baseline only moves up. A PR that lowers a score fails CI.
- Every real miss Tristan reports becomes an invented case in the corpus
  before it is fixed.

## Milestones

| # | Ships | Needs the Mac | Gate |
| --- | --- | --- | --- |
| M1 | Engine: file format, `reindex`, linking, facts, `ask`, `eval`; corpus; CI job | No | Eval targets above, on the invented corpus |
| M2 | Recall panel first (see M3), then importers for new meetings: RTI session folders and Hex meeting folders into v2 folders | Yes | Eval holds; new meetings link with 0 wrong links |
| M3 | Recall panel (hotkey) in the Mac app calling `rti ask --json`; one model call for passage answers; post-call extract writes `facts.md` | Yes | Under 2 s end to end, 90% correct |
| M4 | Capture writes v2 meeting folders directly (Soniox or Hex, by bake-off); one research pass replaces four | Yes | Research replay fixture holds |
| M5 | Delete list below | CI builds it | Build and tests green, lines down |
| Later | Backfill: re-run every past transcript through the importer and fact extraction (idempotent: a folder is rewritten only when its content hash changes); read the existing people files | Yes | A sample of 20 backfilled meetings checked by Tristan |

## Status (2026-12-10)

M1 to M3 are built and verified in CI: the engine and eval gate, `rti sync`
from Hex and old RTI sessions, `rti live` and `rti guide` for research,
`rti extract` and `--llm` answers, `rti upgrade` (Soniox over the meeting's
audio), and `RTI v2.app` (menubar, recall panel, research window, background
sync), packaged and uploaded by the macOS CI job. What CI cannot check needs
the Mac: real meetings, the 2 s end-to-end time, and the bake-off.

## M5 has two paths, chosen by the bake-off

- **A. Hex wins capture** (local transcripts good enough in English and
  Mandarin): retire the Swift app whole. `scripts/v2-retire-swift.sh` shows
  what goes (about 101,000 lines) and `--apply` removes it and installs
  `docs/v2/CLAUDE.md` as the contract. Engine tests and the eval still pass
  after it (checked in a scratch worktree on 2026-12-10).
- **B. Soniox live wins**: keep RTI's capture (Audio, Soniox, MeetingRecorder,
  recovery), have it write v2 meeting folders, and strip the rest by the list
  below.

## Delete list for path B (after two weeks of real calls)

| Remove | Lines (approx.) | Why |
| --- | --- | --- |
| `Sources/Auto`, live rail, `AutoAssist*` prompts | 1,500 | Cards during calls; not one of the three workflows |
| `Sources/Codebook` | 2,400 | Analysis; `/meeting` and the findings skills do it after the call |
| `Sources/Notes` live notes pass | 600 | Replaced by the post-call extract |
| `UI/Workspace`, `UI/Lite`, sidebar, full workspace | 800 | One window: transcript, guide, recall |
| `UI/HouseChat`, chat threads, chat assets | 3,200 | Recall is one answer, not a chat history |
| `UI/SessionsControl` | 4,700 | `rti meetings` and a plain list replace the browser |
| `Sources/LLM` tool loop, `VaultSearch`, `LLMTools` | 2,500 | Replaced by `rti ask` |
| `Sources/Screenshot`, OCR, visual frames | 1,400 | Not in the three workflows |
| Duplicate transcript files (`transcript.live.md`, `transcript.upgraded.md`, evidence JSON) | 1,000 | One `transcript.md` per meeting |
| `UI/CommandPalette`, `UI/MeetingBrief`, `Update` | 1,400 | Menubar plus hotkeys cover it |

Kept: `Sources/Audio`, `Soniox`, `MeetingRecorder`, capture-gap and crash
recovery, the transcript upgrade, `Core/Guide` parsing, research replay
fixtures.
