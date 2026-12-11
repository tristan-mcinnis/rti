//! `rti`: the RTI v2 engine. See engine/README.md.

mod ask;
mod eval;
mod fm;
mod import;
mod index;
mod link;
mod links;
mod llm;
mod load;
mod paths;
mod research;
mod status;
mod text;
mod upgrade;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "rti [--root DIR] <command>

  sync [--dry-run]                import new or changed Hex meetings and old RTI sessions, then reindex
  reindex                         rebuild rti.db from the files and print the links
  meetings [--project ID]         list meetings, newest first
  facts PROJECT                   list a project's facts
  ask QUESTION [--project ID] [--json] [--llm]   --llm: one model sentence for passage answers
  extract MEETING [--dry-run]     model pulls cited facts from a meeting into its project's facts.md
  upgrade MEETING                 re-transcribe the meeting's audio with Soniox (keeps transcript.live.md)
  live [--guide FILE] [--project ID] [--json]   research progress of the Hex meeting recording now
  status --json [--project ID]    everything the app shows: the live meeting, projects, meetings
  show MEETING --json             one meeting's transcript
  link HEX_MEETING_ID PROJECT     link a Hex meeting to a project (live or imported)
  guide MEETING [--at mm:ss] [--json]   research progress against the meeting's guide
  eval [--cases FILE] [--baseline FILE] [--write-baseline] [-v]

DIR defaults to $RTI_ROOT, else ~/RTI. Every command is logged to one file:
~/Library/Logs/RTI/rti.log (macOS), %LOCALAPPDATA%\\RTI\\logs\\rti.log (Windows).
  log                             print the log file's path and its last 40 lines";

struct Args {
    root: PathBuf,
    rest: Vec<String>,
}

impl Args {
    fn parse() -> Args {
        let mut raw: Vec<String> = std::env::args().skip(1).collect();
        let mut root = std::env::var_os("RTI_ROOT").map(PathBuf::from).unwrap_or_else(paths::default_root);
        if let Some(i) = raw.iter().position(|a| a == "--root") {
            if i + 1 < raw.len() {
                root = PathBuf::from(raw.remove(i + 1));
            }
            raw.remove(i);
        }
        Args { root, rest: raw }
    }

    fn flag(&mut self, name: &str) -> bool {
        match self.rest.iter().position(|a| a == name) {
            Some(i) => {
                self.rest.remove(i);
                true
            }
            None => false,
        }
    }

    fn option(&mut self, name: &str) -> Option<String> {
        let i = self.rest.iter().position(|a| a == name)?;
        if i + 1 >= self.rest.len() {
            return None;
        }
        let v = self.rest.remove(i + 1);
        self.rest.remove(i);
        Some(v)
    }
}

fn run() -> Result<(), String> {
    let mut args = Args::parse();
    let layout = load::Layout::for_root(&args.root);
    let cmd = if args.rest.is_empty() { String::new() } else { args.rest.remove(0) };
    match cmd.as_str() {
        "sync" => {
            let dry = args.flag("--dry-run");
            let r = import::sync(&layout.meetings_dir, &layout.hex_dirs, &layout.rti_session_dirs, dry);
            for s in &r.skipped {
                eprintln!("skipped {s}");
                paths::log(&format!("sync skipped {s}"));
            }
            println!("{}{}", sync_line(&r), if dry { " (dry run)" } else { "" });
            if !dry {
                let (rec, _) = index::reindex(&layout)?;
                println!("{} meetings indexed -> {}", rec.meetings.len(), layout.db.display());
            }
        }
        "reindex" => {
            let (rec, links) = index::reindex(&layout)?;
            for w in &rec.warnings {
                eprintln!("warning: {w}");
            }
            for l in &links {
                println!("{}\t{}\t{}", l.meeting_id, l.project.as_deref().unwrap_or("-"), l.why);
            }
            println!(
                "{} clients, {} projects, {} people, {} meetings, {} facts -> {}",
                rec.clients.len(), rec.projects.len(), rec.people.len(), rec.meetings.len(), rec.facts.len(), layout.db.display()
            );
        }
        "meetings" => {
            let project = args.option("--project");
            let conn = index::open_or_build(&layout)?;
            let mut st = conn
                .prepare("SELECT started, id, COALESCE(project_id, '-'), kind, title FROM meetings
                          WHERE ?1 IS NULL OR project_id = ?1 ORDER BY started DESC")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([project], |r| Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]))
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                println!("{}", r.join("\t"));
            }
        }
        "facts" => {
            let project = args.rest.first().cloned().ok_or(USAGE)?;
            let conn = index::open_or_build(&layout)?;
            let mut st = conn.prepare("SELECT keys, value, source FROM facts WHERE project_id = ?1").map_err(|e| e.to_string())?;
            let rows = st.query_map([project], |r| Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?])).map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                println!("{}: {}\t[{}]", r[0], r[1], r[2]);
            }
        }
        "ask" => {
            let project = args.option("--project");
            let json = args.flag("--json");
            let use_llm = args.flag("--llm");
            let q = args.rest.join(" ");
            if q.trim().is_empty() {
                return Err(USAGE.into());
            }
            let conn = index::open_or_build(&layout)?;
            let mut a = ask::ask(&conn, &q, project.as_deref()).map_err(|e| e.to_string())?;
            if use_llm && a.kind == "passage" {
                let cfg = llm::LlmConfig::from(&layout.config).ok_or("no model key: set RTI_LLM_KEY or save a DeepSeek key in RTI Settings")?;
                let lines = source_lines(&conn, &a.sources)?;
                a.answer = llm::chat(&cfg, llm::ANSWER_SYSTEM, &llm::answer_prompt(&q, &lines), 200)?.trim().to_string();
                a.kind = "passage_llm";
            }
            if json {
                println!("{}", serde_json::to_string(&a).map_err(|e| e.to_string())?);
            } else {
                println!("{}", a.answer);
                for s in &a.sources {
                    println!("  source: {s}");
                }
            }
        }
        "extract" => {
            let dry = args.flag("--dry-run");
            let id = args.rest.first().cloned().ok_or(USAGE)?;
            let (rec, links) = index::reindex(&layout)?;
            let (m, l) = rec.meetings.iter().zip(&links).find(|(m, _)| m.id == id || m.id.starts_with(&id)).ok_or(format!("no meeting {id}"))?;
            let project = l.project.as_ref().and_then(|p| rec.projects.iter().find(|x| &x.id == p))
                .ok_or(format!("{} is not linked to a project; add project: to its meeting.md", m.id))?;
            let conn = index::open_or_build(&layout)?;
            let mut st = conn.prepare("SELECT id, speaker_label, text FROM utterances WHERE meeting_id = ?1
                AND (confidence IS NULL OR confidence >= ?2) ORDER BY start_ms").map_err(|e| e.to_string())?;
            let lines: Vec<(String, String, String)> = st.query_map(rusqlite::params![m.id, index::MIN_CONFIDENCE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| e.to_string())?.flatten().collect();
            let cfg = llm::LlmConfig::from(&layout.config).ok_or("no model key: set RTI_LLM_KEY or save a DeepSeek key in RTI Settings")?;
            let reply = llm::chat(&cfg, llm::EXTRACT_SYSTEM, &llm::extract_prompt(&lines), 1500)?;
            let ids: Vec<String> = lines.iter().map(|l| l.0.clone()).collect();
            let (facts, dropped) = llm::parse_facts(&reply, &ids);
            let path = project.folder.join("facts.md");
            let existing = std::fs::read_to_string(&path).unwrap_or_default();
            let new: Vec<String> = facts.iter().map(|(k, v, src)| format!("- {k}: {v} [src: {src}]"))
                .filter(|line| !existing.contains(line.split(" [src:").next().unwrap())).collect();
            for line in &new {
                println!("{line}");
            }
            println!("{} new facts, {} already known, {} dropped for no valid citation{}", new.len(), facts.len() - new.len(), dropped, if dry { " (dry run)" } else { "" });
            if !dry && !new.is_empty() {
                let sep = if existing.is_empty() || existing.ends_with('\n') { "" } else { "\n" };
                std::fs::write(&path, format!("{existing}{sep}{}\n", new.join("\n"))).map_err(|e| e.to_string())?;
                index::reindex(&layout)?;
            }
        }
        "upgrade" => {
            let id = args.rest.first().cloned().ok_or(USAGE)?;
            let dir = upgrade::meeting_dir(&layout.meetings_dir, &id).ok_or(format!("no meeting folder {id}"))?;
            let source = upgrade::source_dir(&dir, &layout.hex_dirs, &layout.rti_session_dirs)?;
            let n = upgrade::Upgrade::from(&layout.config)?.run(&dir, &source)?;
            index::reindex(&layout)?;
            println!("{id}: {n} lines from Soniox; the live transcript is in transcript.live.md");
        }
        "live" => {
            let json = args.flag("--json");
            let guide_arg = args.option("--guide");
            let project = args.option("--project");
            let rec = load::load(&layout);
            let (meeting, _, project, _) = status::live_meeting(&layout, &rec, project, guide_arg).ok_or("no Hex meeting is recording")?;
            let p = status::progress(&rec, &meeting, project.as_deref(), None).ok_or_else(|| no_guide(&meeting))?;
            if json {
                println!("{}", serde_json::to_string(&p).map_err(|e| e.to_string())?);
            } else {
                print!("{}", research::render(&p));
            }
        }
        "status" => {
            let project = args.option("--project");
            args.flag("--json");
            println!("{}", status::status(&layout, project));
        }
        "show" => {
            args.flag("--json");
            let id = args.rest.first().cloned().ok_or(USAGE)?;
            println!("{}", status::show(&layout, &id)?);
        }
        "link" => {
            let (Some(source), Some(project)) = (args.rest.first().cloned(), args.rest.get(1).cloned()) else { return Err(USAGE.into()) };
            let rec = load::load(&layout);
            if !rec.projects.iter().any(|p| p.id == project) {
                return Err(format!("no project {project}"));
            }
            links::set(&layout.meetings_dir, &source, &project)?;
            println!("{source} -> {project}");
        }
        "guide" => {
            let at = args.option("--at").and_then(|t| text::parse_clock(&t));
            let json = args.flag("--json");
            let id = args.rest.first().cloned().ok_or(USAGE)?;
            let p = guide_progress(&layout, &id, at)?;
            if json {
                println!("{}", serde_json::to_string(&p).map_err(|e| e.to_string())?);
            } else {
                print!("{}", research::render(&p));
            }
        }
        "log" => {
            let path = paths::log_file();
            println!("{}", path.display());
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let lines: Vec<&str> = text.lines().collect();
            for l in &lines[lines.len().saturating_sub(40)..] {
                println!("{l}");
            }
        }
        "eval" => {
            let verbose = args.flag("-v");
            let write = args.flag("--write-baseline");
            let cases = args.option("--cases").map(PathBuf::from).unwrap_or_else(|| args.root.join("../cases.json"));
            let baseline = args.option("--baseline").map(PathBuf::from).unwrap_or_else(|| args.root.join("../baseline.json"));
            let s = eval::run(&args.root, &cases, verbose)?;
            println!("{}", serde_json::to_string_pretty(&s).unwrap());
            if write {
                std::fs::write(&baseline, serde_json::to_string_pretty(&s).unwrap() + "\n").map_err(|e| e.to_string())?;
                println!("baseline written to {}", baseline.display());
                return Ok(());
            }
            let base: eval::Scores = std::fs::read_to_string(&baseline)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            let failures = eval::check(&s, &base);
            if !failures.is_empty() {
                return Err(format!("eval failed:\n  {}", failures.join("\n  ")));
            }
            println!("eval passed");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

/// (id, speaker, text) for the given utterance ids and the line either side
/// of each, in transcript order, so the model sees what a line answers.
fn source_lines(conn: &rusqlite::Connection, ids: &[String]) -> Result<Vec<(String, String, String)>, String> {
    let mut rows: Vec<i64> = Vec::new();
    for id in ids {
        let Ok((rowid, meeting)) = conn.query_row("SELECT rowid, meeting_id FROM utterances WHERE id = ?1", [id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) else { continue };
        let mut st = conn.prepare("SELECT rowid FROM utterances WHERE meeting_id = ?1 AND rowid BETWEEN ?2 - 1 AND ?2 + 1").map_err(|e| e.to_string())?;
        rows.extend(st.query_map(rusqlite::params![meeting, rowid], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?.flatten());
    }
    rows.sort();
    rows.dedup();
    let mut out = Vec::new();
    for r in rows {
        if let Ok(row) = conn.query_row("SELECT id, speaker_label, text FROM utterances WHERE rowid = ?1", [r], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))) {
            out.push(row);
        }
    }
    Ok(out)
}

/// Loads a meeting and tracks its guide.
pub fn guide_progress(layout: &load::Layout, meeting_id: &str, at: Option<i64>) -> Result<research::Progress, String> {
    let rec = load::load(layout);
    let m = rec.meetings.iter().find(|m| m.id == meeting_id || m.id.starts_with(meeting_id))
        .ok_or(format!("no meeting {meeting_id}"))?;
    progress_for(&rec, m, at)
}

/// The meeting's guide, or why there is none, in words the app can show.
fn progress_for(rec: &load::Record, m: &load::Meeting, at: Option<i64>) -> Result<research::Progress, String> {
    let links = link::link_meeting(rec, m);
    status::progress(rec, m, links.project.as_deref(), at).ok_or_else(|| no_guide(m))
}

fn no_guide(m: &load::Meeting) -> String {
    format!("No discussion guide for \"{}\". Link it to a project that has a guide.md (rti link), or pass --guide FILE.", m.title)
}

/// `rti sync`'s one line, as the tray shows it.
fn sync_line(r: &import::SyncReport) -> String {
    let mut parts = vec![format!("{} created", r.created), format!("{} updated", r.updated), format!("{} unchanged", r.unchanged)];
    if r.recording > 0 {
        parts.push(format!("{} still recording (imports when Hex finishes it)", r.recording));
    }
    if !r.skipped.is_empty() {
        parts.push(format!("{} skipped (see the log)", r.skipped.len()));
    }
    parts.join(", ")
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // eval runs thousands of asks; it is a test, not use worth logging.
    let command = args.iter().enumerate().find(|(i, a)| *a != "--root" && (*i == 0 || args[i - 1] != "--root")).map(|x| x.1.as_str());
    let logged = !matches!(command, Some("eval" | "log") | None);
    let started = std::time::Instant::now();
    let result = run();
    if logged {
        let ms = started.elapsed().as_millis();
        match &result {
            Ok(()) => paths::log(&format!("ok {ms}ms rti {}", args.join(" "))),
            Err(e) => paths::log(&format!("error {ms}ms rti {}: {e}", args.join(" "))),
        }
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
