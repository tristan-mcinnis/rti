# Using RTI v2

Hex records; RTI links and answers. RTI never records audio itself.

## Record a meeting

- **Windows:** RTI tray icon > Start meeting (Hex)…, type a title with the
  project's name in it, press Return. Stop meeting (Hex) when it ends. These
  run Hex's own `hex meetings record --title "…"` and `hex meetings stop`.
  The tray turns Hex Meetings on for you. A newer installer upgrades in
  place: run it, no uninstall needed.
- **Mac:** Hex's menu bar > Record Meeting, or `hex meetings record --title "…"`.

The title is how RTI links the meeting to a project, so name the project
(or its alias) in it. A `project:` line in the meeting's `meeting.md` always
wins.

## Ask

Ctrl+Alt+Space (⌃⌥Space on the Mac), type the question, press Return.
Finished meetings come in every 10 minutes, one minute after Stop meeting, or
at once with tray > Sync meetings now.

## Research groups

Ctrl+Alt+R (⌃⌥R) while Hex is recording shows elapsed time, the guide
position, what is answered or thin, what to go back to, and the most repeated
words. The guide is `guide.md` in the project folder, for example
`RTI\work\<client>\<project>\guide.md`:

```
## S2 Morning habits (15 min)
- S2Q1: 你平时早上喝什么？ | What do you drink in the morning?
- S2Q2 [instruction]: Show stimulus card A.
```

## Where things are

| | Windows | Mac |
| --- | --- | --- |
| RTI folder (projects, people, meetings) | `%USERPROFILE%\RTI` | `~/RTI` |
| Log | `%LOCALAPPDATA%\RTI\logs\rti.log` (tray > Open log) | `~/Library/Logs/RTI/rti.log` |
| Hex meetings it reads | `%APPDATA%\hex\meetings` | `~/Library/Application Support/hex/meetings` |
