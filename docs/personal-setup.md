# Personal setup

This is how the author runs RTI on his own Mac. Nothing here is needed to use
RTI. The README covers the public install and the optional integrations in
general terms. This file records the specific wiring, with `~` paths.

## Names

- Repo: `rti`. It builds `RTI.app`, bundle id `com.tristan.rti.personal`, display name RTI.
- The bundle id kept the old "personal" suffix on purpose. macOS ties Microphone, System Audio Recording and Screen Recording grants to the bundle id and the signing identity, so a rename would reset them.
- One launchd job lives outside this repo: `com.tristan.rti-crash-watchdog` relaunches RTI after a crash. The `com.tristan.rti-meeting-drain` drain is a vault tool that no longer runs on this Mac (see Meeting processing below).
- General chat lives in Quick Launch's AI Chat. RTI and Quick Launch share `HouseChatCore` code, not histories, settings or keys.

## Config file

`~/.config/rti/config.json` anchors every vault path (`VaultPaths.swift` reads it; set `RTI_CONFIG_HOME` to point tests elsewhere). The live values:

```json
{
  "recordings_dir": "~/Documents/Work/Inner-Chapter/meetings/recordings",
  "transcripts_dir": "~/Documents/Work/Inner-Chapter/meetings/transcripts-raw",
  "sessions_dir": "~/Documents/Work/Inner-Chapter/meetings/sessions",
  "auto_process": true,
  "auto_process_scoped_tools": true,
  "local_vision": {
    "enabled": true,
    "endpoint": "http://127.0.0.1:8078",
    "model": "qwen3-vl",
    "max_tokens": 400,
    "timeout_seconds": 45,
    "save_frames": true,
    "ambient_describe": false
  }
}
```

The file can carry `auto_process_prompt`, a custom prompt for the unattended `/meeting` run (`{transcript}`, `{openboard}` and `{memory}` are filled in). This Mac leaves it out and uses the built-in prompt, which points at the skill's "Unattended runs" rules and gives the exact OpenBoard read commands (`~/.local/bin/openboard projects` and `search`); the run adds no card and marks each action `[card?]` for Tristan to confirm; the rules live only in the skill. The run no longer writes to `~/memory`. `auto_process` (default false) turns that run on; `auto_process_scoped_tools` (default false) adds the fixed `--allowedTools` list; the run always uses `--permission-mode acceptEdits` and never skips permissions. Optional keys: `soniox_file_script` moves the transcript-upgrade script. The local vision lane talks to the local-models daemon.

## Where everything goes

**1. The session archive**, one folder per session:

```
~/Documents/Work/Inner-Chapter/meetings/sessions/<yyyy-MM-dd HHmmss>/   # sessions_dir in the config
  transcript.md         # live transcript, YAML frontmatter, inline notes
  chat.md               # assistant chat log (only if you chatted)
  screen-context.md     # screen trail: OCR, vision summaries, frame refs (only if any)
  frames/               # compressed JPEG frames per capture
  notes.md              # generated live notes (only if enabled and produced)
  title.txt             # session title (only if you renamed it)
  session.json          # metadata: mode, workstream, duration, audio file names
  speaker-names.json    # speaker names, Guide seat assignments and moderator roles
  dg-questions.json     # parsed Word or Markdown guide for this session
  guide-cells-G1.json   # Guide calls only. Uses the entered group ID, or "unassigned"
  transcript.live.md    # Guide calls only. Original timestamped turns, retained after upgrade
  audio-mic.wav         # mic leg, kept for the transcript upgrade
  audio-system.wav      # system-audio leg
```

Every `.md` file carries YAML frontmatter (`title`, `type: reference`, `date`, `source: rti`, `workstream:` when a project was picked in Setup, `projects: [rti]`, `tags: [rti]`) so downstream tools can title and link it. Structured chat threads live under `the RTI owner folder under `chats/threads/``. Their source and request blobs live in `~/Library/Application Support/RTI/chat-assets/`.

**2. The canonical meeting lane.** On finish, and again after the automatic transcript upgrade, RTI exports plain text into the raw-transcript lane:

```
~/Documents/Work/Inner-Chapter/meetings/transcripts-raw/
  rti-session-<yyyyMMdd-HHmmss>-transcript.txt    # canonical raw transcript (plain text)
  rti-session-<yyyyMMdd-HHmmss>-rti.md            # sidecar: notes, screen context and chat (source: rti-live)
```

**3. Meeting processing** happens in the `/meeting` skill, never in the app:

- The `rti-meeting-drain` is a vault tool. It no longer runs on this Mac: the `com.tristan.rti-meeting-drain` LaunchAgent is gone and the last Mac run was 2026-10-18. It runs on the VPS every 30 minutes by cron from vault-private. On this Mac the app's own `auto_process` setting (on) fires `/meeting` after a recording.
- With `auto_process` on, RTI runs `/meeting` itself through `claude -p` once a session's transcript is archived. That writes the canonical meeting note in the project's `07-fieldwork/transcripts/meeting/` (or the meetings inbox, unrouted) as `YYYYMMDD-<type>-<topic>.md`, folds the `-rti.md` sidecar in as priority signal, and writes a speaker-resolved `-transcript.named.txt` sibling. The raw transcript is never edited. This Mac sets `auto_process` and `auto_process_scoped_tools` to true. Both default to false for everyone else. The run uses `--permission-mode acceptEdits` plus a fixed `--allowedTools` list; RTI never passes `--dangerously-skip-permissions`.
- The assistant's `search_vault` tool is a local keyword scan of the notes folder. There is no search index.

Legacy files you may still see: `meetings/recordings/rti-<UUID>-mic.m4a` (old builds kept audio there) and `*.meeting.json` sidecars from Meeting Sentinel. The Sessions browser still lists them as recorded meetings.

## Soniox context

RTI tells Soniox the call type, project, calendar title and participant names, on the live and upgrade paths. Unusual names go in an optional `soniox-terms.txt` in the picked project's folder, one per line; `#` starts a comment. RTI reads it when recording starts and at archive time. Attendee emails, prep notes, briefs and project files are never sent as context.

## Transcript upgrade

The upgrade script is `~/skills/file-transcriber/scripts/transcribe-soniox.py`. RTI calls it with English and Chinese hints and uses the one Soniox key for both lanes. The script reads that key from 1Password first and uses the key RTI passes only when 1Password fails. The Aliyun option was removed on 2026-09-26.

## RTI v2 engine

The engine reads `~/RTI/rti.json`. On this Mac it reads the people files and
work folders in place, read only:

```json
{
  "people_dir": "~/memory/people",
  "work_roots": ["~/Documents/Work"],
  "self": "<your people file id>"
}
```

`work_roots` already defaults to `~/Documents/Work`. People files keep the
memory-harness keys (`aka`, `mail` domain, `org: "[[Org]]"`, `type: staff`,
`brief`, `since`, `left`); the engine reads them as they are and never
writes them. The `/meeting` skill stays the only writer of meeting notes.

## Installing on this Mac

`scripts/install-local.sh` builds Release, re-signs the app with the Apple Development certificate, and replaces `/Applications/RTI.app`.

- The signing identity comes from `RTI_SIGN_IDENTITY` in the environment, or from the gitignored `.release.env`, or from the first available Apple Development identity in the user keychain search list.
- Why a stable identity: an ad hoc signature changes on every build and resets every permission grant. A certificate keeps the designated requirement the same, so the grants survive.
- Run the installer in an interactive shell. In an agent terminal, request a PTY (`tty: true`). A headless invocation can fail with `errSecInternalComponent` even when the same identity is valid and the login keychain is unlocked. A disposable signing probe confirmed the interactive-shell path on 2026-10-30. Keep the same identity; no keychain ACL or trust change is needed.
- The script refuses a dirty tree, because the build compiles the working tree. It stamps the pinned `HouseChatCore` and `HouseDesign` versions and revisions (from the committed `Package.resolved`) into the bundle.
- It will not quit RTI while a recording is running or paused. It asks the running app for its status over the control socket first.

## Tests on this Mac

Run the tests, including the keyword-search tests, with:

```bash
xcodebuild -project RTI/RTI.xcodeproj -scheme RTI -configuration Debug \
  -derivedDataPath .deriveddata test -only-testing:RTITests/VaultSearchTests
```

Render proofs use an invented fixture vault, never the real one.
