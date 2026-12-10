//! Meetings the owner linked to a project by hand, from the app's project
//! picker: `<meetings>/links.json`, `{ "<hex meeting id>": "<project id>" }`.
//! A hand link beats the scored guess (`link.rs`), on a live meeting and
//! when the meeting is imported later.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn file(meetings_dir: &Path) -> PathBuf {
    meetings_dir.join("links.json")
}

pub fn load(meetings_dir: &Path) -> BTreeMap<String, String> {
    crate::paths::read_text(file(meetings_dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Links `source_id` (a Hex meeting id) to `project`, and writes `project:`
/// into the meeting's `meeting.md` if it was imported already.
pub fn set(meetings_dir: &Path, source_id: &str, project: &str) -> Result<(), String> {
    let mut all = load(meetings_dir);
    all.insert(source_id.to_string(), project.to_string());
    fs::create_dir_all(meetings_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())? + "\n";
    fs::write(file(meetings_dir), text).map_err(|e| e.to_string())?;
    let source = format!("source: hex:{source_id}");
    for path in meeting_files(meetings_dir) {
        let Ok(t) = fs::read_to_string(&path) else { continue };
        if t.lines().any(|l| l.trim() == source) {
            fs::write(&path, with_project(&t, project)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn meeting_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().is_some_and(|n| n == "meeting.md") {
                out.push(p);
            }
        }
    }
    out
}

/// The front matter with `project:` set to `project`, replaced or added.
fn with_project(text: &str, project: &str) -> String {
    let Some(rest) = text.strip_prefix("---\n") else { return format!("---\nproject: {project}\n---\n{text}") };
    let Some(end) = rest.find("\n---") else { return text.to_string() };
    let (front, after) = rest.split_at(end);
    let mut lines: Vec<String> = front.lines().filter(|l| !l.starts_with("project:")).map(String::from).collect();
    lines.push(format!("project: {project}"));
    format!("---\n{}{after}", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_and_rewrites_meeting() {
        let d = std::env::temp_dir().join(format!("rti-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let m = d.join("2026/12/x");
        fs::create_dir_all(&m).unwrap();
        fs::write(m.join("meeting.md"), "---\nid: x\nproject: old\nsource: hex:42\n---\nbody\n").unwrap();
        set(&d, "42", "oat-drink").unwrap();
        assert_eq!(load(&d).get("42").map(String::as_str), Some("oat-drink"));
        let t = fs::read_to_string(m.join("meeting.md")).unwrap();
        assert_eq!(t, "---\nid: x\nsource: hex:42\nproject: oat-drink\n---\nbody\n");
    }
}
