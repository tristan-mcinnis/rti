//! Builds `rti.db` from the files. The database is only an index: it is
//! written to a temporary file and swapped in whole, and deleting it loses
//! nothing.

use crate::link::{link_all, MeetingLinks};
use crate::load::{Layout, Record};
use crate::text::{clock, norm};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub const SCHEMA: &str = "
CREATE TABLE clients  (id TEXT PRIMARY KEY, name TEXT NOT NULL, aliases TEXT, domains TEXT);
CREATE TABLE projects (id TEXT PRIMARY KEY, client_id TEXT REFERENCES clients(id), name TEXT NOT NULL,
                       aliases TEXT, status TEXT, folder TEXT);
CREATE TABLE people   (id TEXT PRIMARY KEY, name TEXT NOT NULL, org TEXT, emails TEXT, aliases TEXT,
                       role TEXT, is_self INTEGER, colleague INTEGER);
CREATE TABLE meetings (id TEXT PRIMARY KEY, project_id TEXT REFERENCES projects(id), link_why TEXT,
                       kind TEXT, title TEXT, started TEXT, duration_min INTEGER, folder TEXT);
CREATE TABLE meeting_people (meeting_id TEXT, person_id TEXT, role TEXT, speaker_label TEXT,
                       PRIMARY KEY (meeting_id, person_id));
CREATE TABLE utterances (id TEXT PRIMARY KEY, meeting_id TEXT REFERENCES meetings(id), start_ms INTEGER,
                       speaker_label TEXT, person_id TEXT, text TEXT, confidence REAL);
CREATE TABLE facts    (id INTEGER PRIMARY KEY, project_id TEXT REFERENCES projects(id), keys TEXT,
                       value TEXT, source TEXT, utterance_id TEXT, verified INTEGER, why TEXT);
CREATE VIRTUAL TABLE utterances_fts USING fts5(norm, utterance_id UNINDEXED);
CREATE VIRTUAL TABLE facts_fts USING fts5(keys, value, fact_id UNINDEXED);
CREATE INDEX meetings_project ON meetings(project_id, started);
CREATE INDEX utterances_meeting ON utterances(meeting_id, start_ms);
";

/// The id of a transcript line: `<meeting id>@mm:ss`, unique within a
/// meeting by suffixing a counter when two lines share a second.
pub fn utterance_id(meeting_id: &str, start_ms: i64, seen: &mut std::collections::HashMap<String, u32>) -> String {
    let base = format!("{meeting_id}@{}", clock(start_ms));
    let n = seen.entry(base.clone()).or_insert(0);
    *n += 1;
    if *n == 1 { base } else { format!("{base}#{n}") }
}

pub fn build(conn: &Connection, rec: &Record, links: &[MeetingLinks]) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    let tx = conn.unchecked_transaction()?;
    for c in &rec.clients {
        tx.execute("INSERT INTO clients VALUES (?1,?2,?3,?4)", params![c.id, c.name, c.aliases.join("|"), c.domains.join("|")])?;
    }
    for p in &rec.projects {
        tx.execute(
            "INSERT OR IGNORE INTO projects VALUES (?1,?2,?3,?4,?5,?6)",
            params![p.id, p.client_id, p.name, p.aliases.join("|"), p.status, p.folder.to_string_lossy()],
        )?;
    }
    for p in &rec.people {
        tx.execute(
            "INSERT INTO people VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![p.id, p.name, p.org, p.emails.join("|"), p.aliases.join("|"), p.role, p.is_self, p.colleague],
        )?;
    }
    for (m, l) in rec.meetings.iter().zip(links) {
        tx.execute(
            "INSERT INTO meetings VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![m.id, l.project, l.why, m.kind, m.title, m.started, m.duration_min, m.folder.to_string_lossy()],
        )?;
        for (pid, role) in &l.people {
            let label = l.speakers.iter().find(|(_, p)| p == pid).map(|(lab, _)| lab.clone());
            tx.execute("INSERT OR IGNORE INTO meeting_people VALUES (?1,?2,?3,?4)", params![m.id, pid, role, label])?;
        }
        for (label, pid) in &l.speakers {
            if !l.people.iter().any(|(p, _)| p == pid) {
                tx.execute("INSERT OR IGNORE INTO meeting_people VALUES (?1,?2,'speaker',?3)", params![m.id, pid, label])?;
            }
        }
        let mut seen = std::collections::HashMap::new();
        for u in &m.utterances {
            let id = utterance_id(&m.id, u.start_ms, &mut seen);
            let person = l.speakers.iter().find(|(lab, _)| *lab == u.label).map(|(_, p)| p.clone());
            tx.execute("INSERT INTO utterances VALUES (?1,?2,?3,?4,?5,?6,?7)", params![id, m.id, u.start_ms, u.label, person, u.text, u.confidence])?;
            tx.execute("INSERT INTO utterances_fts VALUES (?1,?2)", params![norm(&u.text), id])?;
        }
    }
    for (i, f) in rec.facts.iter().enumerate() {
        let keys = f.keys.join(" | ");
        let (uid, verified, why) = verify_fact(&tx, &f.source, &f.value)?;
        tx.execute("INSERT INTO facts VALUES (?1,?2,?3,?4,?5,?6,?7,?8)", params![i as i64, f.project_id, keys, f.value, f.source, uid, verified, why])?;
        tx.execute("INSERT INTO facts_fts VALUES (?1,?2,?3)", params![norm(&keys), norm(&f.value), i as i64])?;
    }
    tx.commit()
}

/// Lowest recognition confidence a fact's source line may have.
pub const MIN_CONFIDENCE: f64 = 0.8;

/// A fact that cites a transcript span must point at a real line heard with
/// enough confidence. A fact a person wrote (no span) stands as written.
fn is_year(n: &str) -> bool {
    n.len() == 4 && ("1900"..="2100").contains(&n)
}

fn verify_fact(conn: &Connection, source: &str, value: &str) -> rusqlite::Result<(Option<String>, bool, String)> {
    let Some((meeting, _)) = source.split_once('@') else {
        return Ok((None, true, "written".into()));
    };
    let row: Option<(Option<f64>, String)> = conn
        .query_row("SELECT confidence, text FROM utterances WHERE id = ?1", params![source], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(match row {
        None => (None, false, format!("no line at {source} in {meeting}")),
        Some((Some(c), _)) if c < MIN_CONFIDENCE => (Some(source.into()), false, format!("heard with confidence {c:.2}")),
        Some((_, text)) => match crate::text::numbers(value).into_iter().find(|n| !is_year(n) && !crate::text::numbers(&text).contains(n)) {
            // A transcript with no confidence (Hex) can still mishear
            // a number: the cited line must say every number the fact states
            // (a year is often left unsaid, so years are not required).
            Some(n) => (Some(source.into()), false, format!("the cited line does not say {n}")),
            None => (Some(source.into()), true, "cited".into()),
        },
    })
}

/// Loads the files, links them and writes a fresh database at `layout.db`.
pub fn reindex(layout: &Layout) -> Result<(Record, Vec<MeetingLinks>), String> {
    let rec = crate::load::load(layout);
    let links = link_all(&rec);
    // Each build writes its own file, so two at once (the app's sync and a
    // question, say) never share one; the finished index then replaces the
    // old one. Windows refuses to replace a file another process has open,
    // so that step is retried briefly.
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let tmp = layout.db.with_extension(format!("db.{}-{nanos}.tmp", std::process::id()));
    {
        let conn = Connection::open(&tmp).map_err(|e| e.to_string())?;
        build(&conn, &rec, &links).map_err(|e| e.to_string())?;
    }
    let mut tries = 0;
    while let Err(e) = std::fs::rename(&tmp, &layout.db) {
        tries += 1;
        if tries == 20 {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("could not replace {}: {e}", layout.db.display()));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok((rec, links))
}

/// Opens the index, building it first when there is none yet.
pub fn open_or_build(layout: &Layout) -> Result<Connection, String> {
    if !layout.db.exists() {
        reindex(layout)?;
    }
    open(&layout.db)
}

pub fn open(db: &Path) -> Result<Connection, String> {
    if !db.exists() {
        return Err(format!("{} not found; run `rti reindex` first", db.display()));
    }
    Connection::open(db).map_err(|e| e.to_string())
}
