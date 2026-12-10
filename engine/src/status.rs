//! What the app shows, in one call: the Hex meeting recording now (its
//! transcript so far, its project and research progress), the projects to
//! link it to, and the meetings RTI holds. `rti status --json`.

use serde::Serialize;
use serde_json::{json, Value};

use crate::load::{Layout, Meeting, Record, Utterance};
use crate::{import, link, links, research};

/// The most transcript lines a status carries; the app shows the newest.
const LIVE_LINES: usize = 400;

#[derive(Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub client: String,
    /// The project folder has a `guide.md` for research calls.
    pub guide: bool,
}

/// How the live meeting got its project: picked in the app (or `--project`),
/// guessed from its title and words, or none yet.
fn project_entry(rec: &Record, id: &Option<String>) -> Value {
    match id.as_ref().and_then(|id| rec.projects.iter().find(|p| &p.id == id)) {
        Some(p) => json!({ "id": p.id, "name": p.name }),
        None => Value::Null,
    }
}

pub fn projects(rec: &Record) -> Vec<Project> {
    let mut out: Vec<Project> = rec
        .projects
        .iter()
        .map(|p| Project {
            id: p.id.clone(),
            name: p.name.clone(),
            client: rec.clients.iter().find(|c| c.id == p.client_id).map(|c| c.name.clone()).unwrap_or_else(|| p.client_id.clone()),
            guide: p.folder.join("guide.md").is_file(),
        })
        .collect();
    // Projects with a guide first: those are the ones a research call needs.
    out.sort_by(|a, b| b.guide.cmp(&a.guide).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// The guide file for a meeting: front matter `guide:` (absolute, or relative
/// to the linked project's folder or the meeting's), else the project's guide.md.
pub fn guide_path(rec: &Record, m: &Meeting, project: Option<&str>) -> Option<std::path::PathBuf> {
    let project_dir = project.and_then(|p| rec.projects.iter().find(|x| x.id == p).map(|x| x.folder.clone()));
    let g = m.guide.clone().unwrap_or_else(|| "guide.md".into());
    [Some(std::path::PathBuf::from(&g)), project_dir.map(|d| d.join(&g)), Some(m.folder.join(&g))]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
}

pub fn progress(rec: &Record, m: &Meeting, project: Option<&str>, at: Option<i64>) -> Option<research::Progress> {
    let path = guide_path(rec, m, project)?;
    let guide = research::parse_guide(&crate::paths::read_text(&path).ok()?);
    Some(research::progress(&guide, &m.utterances, at))
}

/// The live meeting as a `Meeting`, with the project picked for it (links.json,
/// else `project`), else the one its title and words point to.
pub fn live_meeting(layout: &Layout, rec: &Record, project: Option<String>, guide: Option<String>) -> Option<(Meeting, Value, Option<String>, &'static str)> {
    let (_, manifest) = import::live_dir(&layout.hex_dirs)?;
    let imported = import::read_hex_live(&layout.hex_dirs).ok()?;
    let source_id = imported.source.trim_start_matches("hex:").to_string();
    let picked = links::load(&layout.meetings_dir).get(&source_id).cloned().or(project);
    let mut meeting = Meeting {
        id: imported.id.clone(),
        title: imported.title.clone(),
        kind: "research".into(),
        started: imported.started.clone(),
        duration_min: None,
        attendees: imported.attendees.clone(),
        explicit_project: picked.clone(),
        speakers: Vec::new(),
        guide,
        folder: layout.meetings_dir.clone(),
        utterances: imported.lines.iter().map(|(ms, l, t)| Utterance { start_ms: *ms, label: l.clone(), text: t.clone(), confidence: None }).collect(),
    };
    let linked = link::link_meeting(rec, &meeting);
    let how = match (&picked, &linked.project) {
        (Some(_), Some(_)) => "picked",
        (None, Some(_)) => "guessed",
        _ => "none",
    };
    meeting.explicit_project = linked.project.clone();
    Some((meeting, manifest, linked.project, how))
}

pub fn status(layout: &Layout, project: Option<String>) -> Value {
    let rec = crate::load::load(layout);
    let recording = live_meeting(layout, &rec, project, None).map(|(m, manifest, project, how)| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let started_ms = manifest["created_at_ms"].as_i64().unwrap_or(now);
        let lines: Vec<Value> = m.utterances[m.utterances.len().saturating_sub(LIVE_LINES)..]
            .iter()
            .map(|u| json!([u.start_ms, u.label, u.text]))
            .collect();
        let guide = guide_path(&rec, &m, project.as_deref()).is_some();
        json!({
            "source_id": manifest["id"],
            "id": m.id,
            "title": m.title,
            "status": manifest["status"],
            "started": m.started,
            "elapsed_ms": (now - started_ms).max(0),
            "lines": lines,
            "project": project_entry(&rec, &project),
            "project_how": how,
            "guide": guide,
            "progress": progress(&rec, &m, project.as_deref(), None),
        })
    });
    let mut meetings: Vec<&Meeting> = rec.meetings.iter().collect();
    meetings.sort_by(|a, b| b.started.cmp(&a.started));
    let meetings: Vec<Value> = meetings
        .iter()
        .take(200)
        .map(|m| {
            let l = link::link_meeting(&rec, m);
            json!({
                "id": m.id,
                "title": m.title,
                "started": m.started,
                "kind": m.kind,
                "duration_min": m.duration_min,
                "project": project_entry(&rec, &l.project),
            })
        })
        .collect();
    json!({
        "recording": recording,
        "projects": projects(&rec),
        "meetings": meetings,
    })
}

/// One meeting's transcript, for the app's detail view.
pub fn show(layout: &Layout, id: &str) -> Result<Value, String> {
    let rec = crate::load::load(layout);
    let m = rec.meetings.iter().find(|m| m.id == id || m.id.starts_with(id)).ok_or(format!("no meeting {id}"))?;
    let l = link::link_meeting(&rec, m);
    let lines: Vec<Value> = m.utterances.iter().map(|u| json!([u.start_ms, u.label, u.text])).collect();
    Ok(json!({
        "id": m.id,
        "title": m.title,
        "started": m.started,
        "kind": m.kind,
        "duration_min": m.duration_min,
        "project": project_entry(&rec, &l.project),
        "lines": lines,
    }))
}
