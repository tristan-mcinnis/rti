# rti: the RTI v2 engine

One small Rust binary that owns the meeting record: it reads plain files,
links meetings to projects and speakers to people, and answers recall
questions. The goal and the plan are in `docs/v2/GOAL.md`.

```sh
cargo build --release
rti --root <dir> reindex                  # files -> rti.db, prints each meeting's link and why
rti --root <dir> ask "how many cities in this study" --project oat-drink-ua
rti --root <dir> ask "..." --json         # for the Mac app's recall panel
rti --root <dir> meetings [--project ID]
rti --root <dir> facts PROJECT
rti --root <dir> sync                     # import new Hex meetings and old RTI sessions
rti --root <dir> ask "..." --llm          # one model sentence for passage answers
rti --root <dir> extract MEETING          # model pulls cited facts into the project's facts.md
rti --root <dir> upgrade MEETING          # Soniox file transcript over the meeting's audio
rti --root <dir> live                     # research progress of the Hex meeting recording now
rti --root <dir> guide MEETING --at 30:00 # research progress of a past meeting
rti --root eval/corpus eval -v            # the verification loop (CI runs it)
```

`rti upgrade` runs the Soniox script RTI already uses (`soniox_file_script`
in `rti.json`, default `~/skills/file-transcriber/scripts/transcribe-soniox.py`)
on each audio file in the meeting's source folder. Mic files become `Me`,
system files `Them` (or `Them N` when Soniox heard several voices). The live
transcript is kept as `transcript.live.md`, and later syncs update that copy
only. Facts cite times, so one whose line moved reads Unverified until it is
checked again.

## The files are the record

`rti.db` is an index. Delete it and `rti reindex` rebuilds it.

```
<root>/
  rti.json                     optional: {"work_roots": [...], "people_dir", "meetings_dir", "db"}
  work/<client>/client.md      front matter: name, aliases, domains
  work/<client>/<year>/<project>/
      00-status.md             front matter: name, aliases; a "## Facts" section
      facts.md                 more facts, usually written after calls
  people/<id>.md               front matter: name, org (client folder), emails, aliases, role, self, colleague
  meetings/**/<meeting>/
      meeting.md               front matter: id, title, kind, started, duration_min, attendees, project?, speakers?
      transcript.md            lines: [mm:ss] Label: text, or [mm:ss] Label (0.62): text with confidence
```

`work_roots` defaults to `<root>/work`; point it at `~/Documents/Work` to read
the real project folders in place (read only).

A fact is one line: `- cities | markets | 城市: 2 (Shanghai, Chengdu) [src: <meeting id>@04:10]`.
Keys before the colon are alternatives. A source of the form
`<meeting id>@mm:ss` must name a real transcript line heard with confidence
0.8 or more, or `ask` answers "Unverified: ... check the transcript" instead
of asserting it. A fact with no source, or a file as source, was written by a
person and stands.

Transcript labels: `Me` is the mic, `Them` the other side; a person's name or
id also works. `speakers:` in `meeting.md` names a label explicitly
(`Them: mei-lin`).

## How it decides

- **Meeting to project.** Each project scores: its name or alias in the title
  (+4), the client in the title (+1), a client attendee by email domain or
  person org (+2), the project said twice or more in the transcript (+3, once
  +1). A meeting links only with a score of 4 or more and a lead of 2 over the
  next project. Personal meetings never link. `project:` in front matter wins.
- **Speaker to person.** `Me` is the person with `self: true`. A label equal
  to a person's name links to them. `Them` links when exactly one outside
  attendee was there and no other remote label spoke.
- **Recall.** The project comes from the question, else `--project`, else the
  latest linked meeting. Then, cheapest first: "when did we last talk to X",
  "who" questions, a fact whose key covers the question (at most one content
  word left over), and last a passage search (SQLite FTS5, English stemmed,
  Chinese as character pairs). A named project never borrows another
  project's lines. Only passage answers would ever need a model.

## Eval

`eval/corpus/` is invented. `eval/cases.json` lists the expected links,
speakers and answers; `eval/baseline.json` holds the scores to beat. A case
with `"gate": false` is a known gap (today: English questions over a Chinese
transcript). Add a case for every real miss before fixing it.
