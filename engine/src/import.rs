//! `rti sync`: brings meetings recorded elsewhere into v2 meeting folders.
//!
//! Sources: Hex Meetings folders (`manifest.json` + `transcript.ndjson`) and
//! old RTI session archives (`session.json` + `transcript.md`). Running it
//! again changes nothing unless a source changed. `meeting.md` is written
//! once and then left to the user (a `project:` added by hand survives);
//! `transcript.md` is rewritten only when the source transcript changed.

use crate::text::clock;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
pub struct SyncReport {
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Hex meetings still recording or transcribing: they import once Hex
    /// finishes them, so they are not failures.
    pub recording: usize,
    pub skipped: Vec<String>,
}

/// One meeting read from a source, ready to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub id: String,
    pub title: String,
    pub kind: Option<String>,
    pub started: String,
    pub duration_min: Option<i64>,
    pub attendees: Vec<String>,
    pub project: Option<String>,
    pub speakers: Vec<(String, String)>,
    pub source: String,
    /// (start ms, label, text)
    pub lines: Vec<(i64, String, String)>,
}

pub use crate::paths::iso_utc;

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// A Hex Meetings folder. Unfinished recordings are skipped.
pub fn read_hex(dir: &Path) -> Result<Imported, String> {
    read_hex_as(dir, false)
}

/// The Hex meeting recording now, if any: its folder and manifest.
pub fn live_dir(hex_dirs: &[PathBuf]) -> Option<(PathBuf, Value)> {
    let mut live: Vec<(i64, PathBuf, Value)> = Vec::new();
    for d in hex_dirs {
        for m in subdirs(d) {
            let Some(v) = read_json(&m.join("manifest.json")) else { continue };
            if matches!(v["status"].as_str(), Some("recording" | "starting" | "transcribing")) {
                live.push((v["created_at_ms"].as_i64().unwrap_or(0), m, v));
            }
        }
    }
    live.sort_by_key(|x| x.0);
    live.pop().map(|(_, dir, v)| (dir, v))
}

/// The Hex meeting recording now, if any: its rolling transcript so far.
pub fn read_hex_live(hex_dirs: &[PathBuf]) -> Result<Imported, String> {
    let (dir, _) = live_dir(hex_dirs).ok_or("no Hex meeting is recording")?;
    read_hex_as(&dir, true)
}

fn read_hex_as(dir: &Path, live: bool) -> Result<Imported, String> {
    let m = read_json(&dir.join("manifest.json")).ok_or("no readable manifest.json")?;
    let status = m["status"].as_str().unwrap_or("");
    if !live && !matches!(status, "complete" | "interrupted") {
        return Err(format!("status {status}"));
    }
    let hex_id = m["id"].as_str().ok_or("manifest has no id")?.to_string();
    let created = m["created_at_ms"].as_i64().ok_or("manifest has no created_at_ms")?;
    let started = iso_utc(created);
    let title = m["calendar"]["title"].as_str().or(m["title"].as_str()).unwrap_or("Meeting").to_string();
    let attendees = m["calendar"]["attendees"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    // A finished meeting has its published transcript; a live one only the
    // rolling snapshot (entry lines among coverage lines).
    let file = if live { "transcript.rolling.ndjson" } else { "transcript.ndjson" };
    let text = crate::paths::read_text(dir.join(file)).map_err(|_| format!("no {file}"))?;
    let mut lines = Vec::new();
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(e) = serde_json::from_str::<Value>(l) else { continue };
        let said = e["text"].as_str().unwrap_or("").trim().to_string();
        if said.is_empty() {
            continue;
        }
        let label = if e["source"].as_str() == Some("microphone") { "Me" } else { "Them" };
        lines.push((e["start_ms"].as_i64().unwrap_or(0), label.to_string(), said));
    }
    if lines.is_empty() && !live {
        return Err("empty transcript".into());
    }
    let tail: String = hex_id.chars().filter(|c| c.is_ascii_alphanumeric()).rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
    Ok(Imported {
        id: format!("{}-{}-hex-{tail}", &started[..10], started[11..16].replace(':', "")),
        title,
        kind: None,
        started,
        duration_min: m["duration_ms"].as_i64().map(|d| (d + 30_000) / 60_000),
        attendees,
        project: None,
        speakers: Vec::new(),
        source: format!("hex:{hex_id}"),
        lines,
    })
}

/// `` `12:05` **Remote speaker 1:** text `` lines from an RTI archive.
fn parse_rti_transcript(text: &str) -> Vec<(i64, String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix('`') else { continue };
        let Some((clock_s, rest)) = rest.split_once('`') else { continue };
        let Some(ms) = crate::text::parse_clock(clock_s) else { continue };
        let Some(rest) = rest.trim().strip_prefix("**") else { continue };
        let Some((label, said)) = rest.split_once(":**") else { continue };
        let label = label.trim();
        if label.contains("Note") {
            continue;
        }
        out.push((ms, label.to_string(), said.trim().to_string()));
    }
    out
}

/// An old RTI session archive folder, named `yyyy-MM-dd HHmmss`.
pub fn read_rti_session(dir: &Path) -> Result<Imported, String> {
    let name = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let (date, time) = name.split_once(' ').ok_or("folder name is not a session stamp")?;
    if date.len() != 10 || time.len() != 6 || !time.chars().all(|c| c.is_ascii_digit()) {
        return Err("folder name is not a session stamp".into());
    }
    let meta = read_json(&dir.join("session.json")).unwrap_or(Value::Null);
    let transcript = ["transcript.upgraded.md", "transcript.md"].iter()
        .find_map(|f| crate::paths::read_text(dir.join(f)).ok()).ok_or("no transcript")?;
    let mut lines = parse_rti_transcript(&transcript);
    if lines.is_empty() {
        return Err("empty transcript".into());
    }
    // You -> Me; a single remote voice -> Them, as Hex and v2 call them.
    let mut remotes: Vec<String> = lines.iter().map(|l| l.1.clone()).filter(|l| l.starts_with("Remote speaker")).collect();
    remotes.sort();
    remotes.dedup();
    for l in lines.iter_mut() {
        if l.1 == "You" {
            l.1 = "Me".into();
        } else if remotes.len() == 1 && l.1 == remotes[0] {
            l.1 = "Them".into();
        }
    }
    let mut speakers = Vec::new();
    if let Some(map) = read_json(&dir.join("speaker-names.json")).and_then(|v| v.as_object().cloned()) {
        for (label, v) in map {
            let name = v.as_str().map(String::from).or_else(|| v["name"].as_str().map(String::from));
            let Some(name) = name.filter(|n| !n.trim().is_empty()) else { continue };
            let label = if remotes.len() == 1 && label == remotes[0] { "Them".to_string() } else { label };
            speakers.push((label, name));
        }
    }
    speakers.sort();
    let title = meta["calendarTitle"].as_str().map(String::from)
        .or_else(|| crate::paths::read_text(dir.join("title.txt")).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()))
        .unwrap_or_else(|| format!("Session {name}"));
    let kind = meta["mode"].as_str().map(|m| match m {
        "research" | "personal" | "internal" => m.to_string(),
        _ => "client".to_string(),
    });
    // The project the user picked is a folder path: its last part is the id.
    let project = meta["workstream"].as_str().and_then(|w| w.trim_end_matches('/').rsplit('/').next()).filter(|p| !p.is_empty()).map(String::from);
    Ok(Imported {
        id: format!("{date}-{}-rti", time),
        title,
        kind,
        started: format!("{date}T{}:{}:{}", &time[0..2], &time[2..4], &time[4..6]),
        duration_min: meta["durationSeconds"].as_i64().map(|s| (s + 30) / 60),
        attendees: Vec::new(),
        project,
        speakers,
        source: format!("rti:{name}"),
        lines,
    })
}

fn yaml_str(s: &str) -> String {
    if s.contains(':') || s.contains('#') || s.starts_with(['[', '{', '"', '\'']) {
        format!("\"{}\"", s.replace('"', "'"))
    } else {
        s.to_string()
    }
}

pub fn meeting_md(m: &Imported) -> String {
    let mut out = format!("---\nid: {}\ntitle: {}\n", m.id, yaml_str(&m.title));
    if let Some(k) = &m.kind {
        out += &format!("kind: {k}\n");
    }
    out += &format!("started: {}\n", m.started);
    if let Some(d) = m.duration_min {
        out += &format!("duration_min: {d}\n");
    }
    out += &format!("attendees: [{}]\n", m.attendees.iter().map(|a| a.replace([',', ']'], " ")).collect::<Vec<_>>().join(", "));
    if let Some(p) = &m.project {
        out += &format!("project: {p}\n");
    }
    if !m.speakers.is_empty() {
        out += "speakers:\n";
        for (l, n) in &m.speakers {
            out += &format!("  {l}: {}\n", yaml_str(n));
        }
    }
    out += &format!("source: {}\n---\n", m.source);
    out
}

pub fn transcript_md(m: &Imported) -> String {
    let mut out = format!("# Transcript\n\nImported from {}.\n\n", m.source);
    for (ms, label, text) in &m.lines {
        let text = text.replace('\n', " ");
        out += &format!("[{}] {}: {}\n", clock(*ms), label, text);
    }
    out
}

/// Writes one meeting folder. Returns created, updated or unchanged.
pub fn write(meetings_dir: &Path, m: &Imported, dry_run: bool) -> Result<&'static str, String> {
    let dir: PathBuf = meetings_dir.join(&m.started[..4]).join(&m.started[5..7]).join(&m.id);
    let meeting = dir.join("meeting.md");
    // After `rti upgrade`, the source feeds the live copy and the upgraded
    // transcript.md is left alone.
    let live = dir.join("transcript.live.md");
    let transcript = if live.exists() { live } else { dir.join("transcript.md") };
    let new_t = transcript_md(m);
    if meeting.exists() {
        if fs::read_to_string(&transcript).ok().as_deref() == Some(new_t.as_str()) {
            return Ok("unchanged");
        }
        if !dry_run {
            fs::write(&transcript, new_t).map_err(|e| e.to_string())?;
        }
        return Ok("updated");
    }
    if !dry_run {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::write(&transcript, new_t).map_err(|e| e.to_string())?;
        fs::write(&meeting, meeting_md(m)).map_err(|e| e.to_string())?;
    }
    Ok("created")
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

pub fn sync(meetings_dir: &Path, hex_dirs: &[PathBuf], rti_dirs: &[PathBuf], dry_run: bool) -> SyncReport {
    let mut report = SyncReport::default();
    let links = crate::links::load(meetings_dir);
    let sources = hex_dirs.iter().flat_map(|d| subdirs(d).into_iter().map(|p| (p, true)))
        .chain(rti_dirs.iter().flat_map(|d| subdirs(d).into_iter().map(|p| (p, false))));
    for (dir, hex) in sources {
        let read = if hex { read_hex(&dir) } else { read_rti_session(&dir) };
        if let Err(e) = &read {
            if matches!(e.as_str(), "status recording" | "status starting" | "status transcribing") {
                report.recording += 1;
                continue;
            }
        }
        let read = read.map(|mut m| {
            if let Some(p) = m.source.strip_prefix("hex:").and_then(|id| links.get(id)) {
                m.project = Some(p.clone());
            }
            m
        });
        match read.and_then(|m| write(meetings_dir, &m, dry_run)) {
            Ok("created") => report.created += 1,
            Ok("updated") => report.updated += 1,
            Ok(_) => report.unchanged += 1,
            Err(e) => report.skipped.push(format!("{}: {e}", dir.display())),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rti-import-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_794_510_000_000), "2026-11-12T19:00:00Z");
    }

    #[test]
    fn hex_meeting_is_idempotent() {
        let root = temp("hex");
        let src = root.join("hex/1794510000000-1002");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("manifest.json"), r#"{"schema_version":1,"id":"1794510000000-1002","title":"Call","status":"complete",
            "created_at_ms":1794510000000,"duration_ms":1800000,"calendar":{"title":"Weekly check-in","attendees":["mei.lin@lumo-foods.example"]}}"#).unwrap();
        fs::write(src.join("transcript.ndjson"), "{\"source\":\"microphone\",\"start_ms\":4000,\"end_ms\":6000,\"text\":\"Hello\"}\n{\"source\":\"system\",\"start_ms\":7000,\"end_ms\":9000,\"text\":\"Hi there\"}\n").unwrap();
        let out = root.join("meetings");
        let r = sync(&out, &[root.join("hex")], &[], false);
        assert_eq!(r.created, 1, "{:?}", r.skipped);
        let again = sync(&out, &[root.join("hex")], &[], false);
        assert_eq!(again.unchanged, 1);
        let dir = out.join("2026/11/2026-11-12-1900-hex-001002");
        let t = fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert!(t.contains("[00:04] Me: Hello") && t.contains("[00:07] Them: Hi there"));
        let m = fs::read_to_string(dir.join("meeting.md")).unwrap();
        assert!(m.contains("title: Weekly check-in") && m.contains("mei.lin@lumo-foods.example") && m.contains("duration_min: 30"));
        // A hand edit to meeting.md survives a transcript change.
        fs::write(dir.join("meeting.md"), m.replace("source:", "project: oat-drink-ua\nsource:")).unwrap();
        fs::write(src.join("transcript.ndjson"), "{\"source\":\"system\",\"start_ms\":7000,\"end_ms\":9000,\"text\":\"Hi again\"}\n").unwrap();
        assert_eq!(sync(&out, &[root.join("hex")], &[], false).updated, 1);
        assert!(fs::read_to_string(dir.join("meeting.md")).unwrap().contains("project: oat-drink-ua"));
    }

    #[test]
    fn live_meeting_reads_rolling_snapshot() {
        let root = temp("live");
        let done = root.join("hex/1");
        let live = root.join("hex/2");
        fs::create_dir_all(&done).unwrap();
        fs::create_dir_all(&live).unwrap();
        fs::write(done.join("manifest.json"), r#"{"id":"1","status":"complete","created_at_ms":1}"#).unwrap();
        fs::write(live.join("manifest.json"), r#"{"id":"2","status":"recording","created_at_ms":2,"title":"Group"}"#).unwrap();
        fs::write(live.join("transcript.rolling.ndjson"), "{\"covered_ms\":{}}\n{\"source\":\"system\",\"start_ms\":1000,\"end_ms\":2000,\"text\":\"你好\"}\n").unwrap();
        let m = read_hex_live(&[root.join("hex")]).unwrap();
        assert_eq!(m.source, "hex:2");
        assert_eq!(m.lines, vec![(1000, "Them".to_string(), "你好".to_string())]);
        assert!(read_hex(&live).is_err(), "sync never imports a meeting still recording");
        let r = sync(&root.join("out"), &[root.join("hex")], &[], true);
        assert_eq!(r.recording, 1, "a recording meeting is counted, not skipped: {:?}", r.skipped);
    }

    #[test]
    fn rti_session_reads_labels_and_names() {
        let root = temp("rti");
        let src = root.join("sessions/2026-11-05 153000");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("session.json"), r#"{"sessionId":"x","durationSeconds":1200,"calendarTitle":"Weekly check-in","mode":"client","workstream":"work/lumo-foods/2026/oat-drink-ua"}"#).unwrap();
        fs::write(src.join("transcript.md"), "# Transcript\n\n`0:04` **You:** Quick update.\n\n`0:30` **Remote speaker 1:** Thanks.\n\n`1:00` **📝 Note:** check price\n").unwrap();
        fs::write(src.join("speaker-names.json"), r#"{"Remote speaker 1":{"name":"Mei Lin"}}"#).unwrap();
        let m = read_rti_session(&src).unwrap();
        assert_eq!(m.id, "2026-11-05-153000-rti");
        assert_eq!(m.project.as_deref(), Some("oat-drink-ua"));
        assert_eq!(m.lines.len(), 2);
        assert_eq!(m.lines[0].1, "Me");
        assert_eq!(m.lines[1].1, "Them");
        assert_eq!(m.speakers, vec![("Them".to_string(), "Mei Lin".to_string())]);
        assert_eq!(m.duration_min, Some(20));
    }
}
