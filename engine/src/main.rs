//! `rti`: the RTI v2 engine. See engine/README.md.

mod ask;
mod eval;
mod fm;
mod import;
mod index;
mod link;
mod load;
mod research;
mod text;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "rti [--root DIR] <command>

  sync [--dry-run]                import new or changed Hex meetings and old RTI sessions, then reindex
  reindex                         rebuild rti.db from the files and print the links
  meetings [--project ID]         list meetings, newest first
  facts PROJECT                   list a project's facts
  ask QUESTION [--project ID] [--json]
  guide MEETING [--at mm:ss] [--json]   research progress against the meeting's guide
  eval [--cases FILE] [--baseline FILE] [--write-baseline] [-v]

DIR defaults to $RTI_ROOT, else the current folder.";

struct Args {
    root: PathBuf,
    rest: Vec<String>,
}

impl Args {
    fn parse() -> Args {
        let mut raw: Vec<String> = std::env::args().skip(1).collect();
        let mut root = std::env::var_os("RTI_ROOT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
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
            }
            println!("{} created, {} updated, {} unchanged, {} skipped{}", r.created, r.updated, r.unchanged, r.skipped.len(), if dry { " (dry run)" } else { "" });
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
            let conn = index::open(&layout.db)?;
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
            let conn = index::open(&layout.db)?;
            let mut st = conn.prepare("SELECT keys, value, source FROM facts WHERE project_id = ?1").map_err(|e| e.to_string())?;
            let rows = st.query_map([project], |r| Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?])).map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                println!("{}: {}\t[{}]", r[0], r[1], r[2]);
            }
        }
        "ask" => {
            let project = args.option("--project");
            let json = args.flag("--json");
            let q = args.rest.join(" ");
            if q.trim().is_empty() {
                return Err(USAGE.into());
            }
            let conn = index::open(&layout.db)?;
            let a = ask::ask(&conn, &q, project.as_deref()).map_err(|e| e.to_string())?;
            if json {
                println!("{}", serde_json::to_string(&a).map_err(|e| e.to_string())?);
            } else {
                println!("{}", a.answer);
                for s in &a.sources {
                    println!("  source: {s}");
                }
            }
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

/// Loads a meeting, finds its guide (front matter `guide:`, relative to the
/// linked project's folder or the meeting's) and tracks it.
pub fn guide_progress(layout: &load::Layout, meeting_id: &str, at: Option<i64>) -> Result<research::Progress, String> {
    let rec = load::load(layout);
    let m = rec.meetings.iter().find(|m| m.id == meeting_id || m.id.starts_with(meeting_id))
        .ok_or(format!("no meeting {meeting_id}"))?;
    let g = m.guide.as_ref().ok_or(format!("{} has no guide: in its meeting.md", m.id))?;
    let links = link::link_meeting(&rec, m);
    let project_dir = links.project.and_then(|p| rec.projects.iter().find(|x| x.id == p).map(|x| x.folder.clone()));
    let path = [Some(std::path::PathBuf::from(g)), project_dir.map(|d| d.join(g)), Some(m.folder.join(g))]
        .into_iter().flatten().find(|p| p.is_file()).ok_or(format!("guide {g} not found"))?;
    let guide = research::parse_guide(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?);
    Ok(research::progress(&guide, &m.utterances, at))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
