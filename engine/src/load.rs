//! Reads the plain-file record into memory. The files are the truth; this is
//! the only place that knows their layout (see engine/README.md).

use crate::fm;
use crate::text;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Client {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub domains: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub id: String,
    pub client_id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub status: Option<String>,
    pub folder: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub org: Option<String>,
    pub emails: Vec<String>,
    pub aliases: Vec<String>,
    /// Mail domains from the people file (`mail`), lowercase.
    pub domains: Vec<String>,
    pub role: Option<String>,
    pub is_self: bool,
    pub colleague: bool,
}

#[derive(Debug, Clone)]
pub struct Utterance {
    pub start_ms: i64,
    pub label: String,
    pub text: String,
    /// Recognition confidence, 0 to 1, when the transcript records it.
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Meeting {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub started: String,
    pub duration_min: Option<i64>,
    pub attendees: Vec<String>,
    pub explicit_project: Option<String>,
    pub speakers: Vec<(String, String)>,
    /// Discussion guide file, relative to the project folder (or absolute).
    pub guide: Option<String>,
    pub folder: PathBuf,
    pub utterances: Vec<Utterance>,
}

#[derive(Debug, Clone)]
pub struct Fact {
    pub project_id: String,
    pub keys: Vec<String>,
    pub value: String,
    pub source: String,
}

#[derive(Debug, Default)]
pub struct Record {
    pub clients: Vec<Client>,
    pub projects: Vec<Project>,
    pub people: Vec<Person>,
    pub meetings: Vec<Meeting>,
    pub facts: Vec<Fact>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub work_roots: Vec<PathBuf>,
    pub people_dir: PathBuf,
    pub meetings_dir: PathBuf,
    pub db: PathBuf,
    /// Hex Meetings folders to import from (`rti sync`).
    pub hex_dirs: Vec<PathBuf>,
    /// Old RTI session archive folders to import from.
    pub rti_session_dirs: Vec<PathBuf>,
    /// The whole `rti.json`, for settings read elsewhere (the model step).
    pub config: serde_json::Value,
}

impl Layout {
    /// `<root>/rti.json` may name other folders; every path is relative to
    /// the root unless absolute.
    pub fn for_root(root: &Path) -> Layout {
        let cfg: serde_json::Value = crate::paths::read_text(root.join("rti.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(serde_json::Value::Null);
        let path = |key: &str, default: &str| -> PathBuf {
            let raw = cfg.get(key).and_then(|v| v.as_str()).unwrap_or(default);
            expand(root, raw)
        };
        let work_roots = match cfg.get("work_roots").and_then(|v| v.as_array()) {
            Some(list) => list.iter().filter_map(|v| v.as_str()).map(|s| expand(root, s)).collect(),
            None => first_dir(&[root.join("work"), crate::paths::home().join("Documents/Work")], root.join("work")),
        };
        let list = |key: &str, default: Vec<PathBuf>| -> Vec<PathBuf> {
            match cfg.get(key).and_then(|v| v.as_array()) {
                Some(l) => l.iter().filter_map(|v| v.as_str()).map(|s| expand(root, s)).collect(),
                None => default.into_iter().filter(|p| p.is_dir()).collect(),
            }
        };
        Layout {
            hex_dirs: list("hex_dirs", vec![crate::paths::hex_meetings()]),
            rti_session_dirs: list("rti_session_dirs", Vec::new()),
            config: cfg.clone(),
            work_roots,
            people_dir: path("people_dir", "people"),
            meetings_dir: path("meetings_dir", "meetings"),
            db: path("db", "rti.db"),
        }
    }
}

/// The first folder that exists, or the fallback. Folders inside the RTI
/// root win, so a root that carries its own record (the eval corpus) never
/// reads the owner's real files.
fn first_dir(candidates: &[PathBuf], fallback: PathBuf) -> Vec<PathBuf> {
    vec![candidates.iter().find(|p| p.is_dir()).cloned().unwrap_or(fallback)]
}

fn expand(root: &Path, raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        return crate::paths::home().join(rest);
    }
    let p = PathBuf::from(raw);
    if p.is_absolute() { p } else { root.join(p) }
}

fn dirs(path: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !name(p).starts_with('.'))
        .collect();
    out.sort();
    out
}

fn name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

fn pretty(slug: &str) -> String {
    slug.split(['-', '_']).filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    }).collect::<Vec<_>>().join(" ")
}

/// Fact lines: `- cities | markets | 城市: 2 (Shanghai, Chengdu) [src: <meeting>@04:10]`.
pub fn parse_facts(project_id: &str, text: &str, default_source: &str) -> Vec<Fact> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(item) = line.trim().strip_prefix("- ") else { continue };
        let Some((keys, rest)) = item.split_once(':') else { continue };
        let (value, source) = match rest.rfind("[src:") {
            Some(i) => (rest[..i].trim(), rest[i + 5..].trim_end_matches(']').trim()),
            None => (rest.trim(), default_source),
        };
        let keys: Vec<String> = keys.split('|').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
        if keys.is_empty() || value.is_empty() {
            continue;
        }
        out.push(Fact { project_id: project_id.into(), keys, value: value.into(), source: source.into() });
    }
    out
}

/// The lines under a `## Facts` heading, up to the next heading.
fn facts_section(body: &str) -> String {
    let mut inside = false;
    let mut out = String::new();
    for line in body.lines() {
        if line.starts_with('#') {
            inside = line.trim_start_matches('#').trim().eq_ignore_ascii_case("facts");
            continue;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// `[04:10] Speaker: text` lines, optionally `[04:10] Speaker (0.62): text`
/// with a recognition confidence. Anything else is ignored.
pub fn parse_transcript(text: &str) -> Vec<Utterance> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some((clock, rest)) = rest.split_once(']') else { continue };
        let Some(ms) = text::parse_clock(clock) else { continue };
        let Some((label, said)) = rest.split_once(':') else { continue };
        let said = said.trim();
        if said.is_empty() {
            continue;
        }
        let label = label.trim();
        let (label, confidence) = match label.strip_suffix(')').and_then(|l| l.rsplit_once(" (")) {
            Some((name, c)) if c.parse::<f64>().is_ok() => (name.trim(), c.parse::<f64>().ok()),
            _ => (label, None),
        };
        out.push(Utterance { start_ms: ms, label: label.to_string(), text: said.to_string(), confidence });
    }
    out
}

fn load_projects(rec: &mut Record, work_root: &Path) {
    for client_dir in dirs(work_root) {
        let client_id = name(&client_dir);
        let (cfm, _) = crate::paths::read_text(client_dir.join("client.md")).map(|t| fm::parse(&t)).unwrap_or_default();
        rec.clients.push(Client {
            id: client_id.clone(),
            name: cfm.str("name").unwrap_or_else(|| pretty(&client_id)),
            aliases: cfm.list("aliases"),
            domains: cfm.list("domains").into_iter().map(|d| d.to_lowercase()).collect(),
        });
        // <client>/<year>/<project>/ and <client>/<project>/ both count.
        let mut candidates = Vec::new();
        for d in dirs(&client_dir) {
            let n = name(&d);
            if n.len() == 4 && n.chars().all(|c| c.is_ascii_digit()) {
                candidates.extend(dirs(&d));
            } else {
                candidates.push(d);
            }
        }
        for folder in candidates {
            let status_path = folder.join("00-status.md");
            let Ok(status) = crate::paths::read_text(&status_path) else { continue };
            let (pfm, body) = fm::parse(&status);
            let id = name(&folder);
            let status_line = body.lines().find_map(|l| l.strip_prefix("Status:").map(|s| s.trim().to_string()));
            rec.facts.extend(parse_facts(&id, &facts_section(&body), "00-status.md"));
            if let Ok(extra) = crate::paths::read_text(folder.join("facts.md")) {
                rec.facts.extend(parse_facts(&id, &extra, "facts.md"));
            }
            rec.projects.push(Project {
                id: id.clone(),
                client_id: client_id.clone(),
                name: pfm.str("name").unwrap_or_else(|| pretty(&id)),
                aliases: pfm.list("aliases"),
                status: status_line,
                folder,
            });
        }
    }
}

/// People files. Two dialects are read, both written by hand or by the
/// owner's own tools, never by RTI:
///
/// - RTI's: `name`, `aliases`, `emails`, `org` (client id), `role`,
///   `self: true`, `colleague: true`.
/// - The owner's memory harness (`<people_dir>/first-last.md`): `aka`
///   (aliases, list or comma separated), `mail` (a domain, or an address),
///   `org: "[[Org Name]]"` (a wiki link), `type` (`staff` is a colleague,
///   `self` or `me` is the owner), `brief`, `since`, `left`.
///
/// `org` is resolved to a client id afterwards (`resolve_orgs`), so either
/// spelling links a person to a client.
fn load_people(rec: &mut Record, dir: &Path, self_id: Option<&str>) {
    let mut files: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "md")).collect();
    files.sort();
    for f in files {
        let Ok(t) = crate::paths::read_text(&f) else { continue };
        let (pfm, _) = fm::parse(&t);
        let id = f.file_stem().unwrap().to_string_lossy().to_string();
        let kind = pfm.str("type").unwrap_or_default().to_lowercase();
        let mut emails: Vec<String> = pfm.list("emails").into_iter().map(|e| e.to_lowercase()).collect();
        let mut domains = Vec::new();
        for m in pfm.list("mail").iter().flat_map(|m| m.split(',')) {
            let m = m.trim().trim_start_matches('@').to_lowercase();
            if m.is_empty() {
                continue;
            }
            if let Some((_, d)) = m.rsplit_once('@') {
                domains.push(d.to_string());
                emails.push(m);
            } else {
                domains.push(m);
            }
        }
        let mut aliases = pfm.list("aliases");
        aliases.extend(pfm.list("aka").iter().flat_map(|a| a.split(',')).map(|a| a.trim().to_string()).filter(|a| !a.is_empty()));
        rec.people.push(Person {
            name: pfm.str("name").unwrap_or_else(|| pretty(&id)),
            org: pfm.str("org").map(|o| wiki_target(&o)).filter(|o| !o.is_empty()),
            emails,
            domains,
            aliases,
            role: pfm.str("role"),
            is_self: pfm.flag("self") || kind == "self" || kind == "me" || self_id == Some(id.as_str()),
            colleague: pfm.flag("colleague") || kind == "staff" || kind == "colleague",
            id,
        });
    }
}

/// `[[Calder Foods]]` or `[[calder-foods|Calder]]` to `Calder Foods` or
/// `calder-foods`; plain text is returned as is.
fn wiki_target(s: &str) -> String {
    let s = s.trim();
    let inner = s.strip_prefix("[[").and_then(|x| x.strip_suffix("]]")).unwrap_or(s);
    inner.split('|').next().unwrap_or("").trim().to_string()
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Mail domains that say nothing about a person's company.
const FREE_MAIL: &[&str] = &["gmail.com", "outlook.com", "hotmail.com", "icloud.com", "qq.com", "163.com", "126.com", "yahoo.com", "me.com", "foxmail.com"];

/// Points each person's `org` at a client id when it names one (by id, name,
/// alias or slug), and teaches that client its people's mail domains, so an
/// attendee address from that domain counts as the client's. An org that
/// names no client keeps its text: unlinked beats wrong.
fn resolve_orgs(rec: &mut Record) {
    for p in rec.people.iter_mut() {
        let Some(org) = p.org.clone() else { continue };
        let o = org.to_lowercase();
        let hit = rec.clients.iter().find(|c| {
            c.id == o || slug(&c.name) == slug(&org) || c.name.to_lowercase() == o || c.aliases.iter().any(|a| a.to_lowercase() == o)
        });
        if let Some(c) = hit {
            p.org = Some(c.id.clone());
        }
    }
    for i in 0..rec.people.len() {
        let (Some(org), domains) = (rec.people[i].org.clone(), rec.people[i].domains.clone()) else { continue };
        if rec.people[i].colleague || rec.people[i].is_self {
            continue;
        }
        if let Some(c) = rec.clients.iter_mut().find(|c| c.id == org) {
            for d in domains {
                if !FREE_MAIL.contains(&d.as_str()) && !c.domains.contains(&d) {
                    c.domains.push(d);
                }
            }
        }
    }
}

fn find_meeting_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let p = dir.join("meeting.md");
    if p.is_file() {
        out.push(p);
        return;
    }
    for d in dirs(dir) {
        find_meeting_files(&d, out);
    }
}

fn load_meetings(rec: &mut Record, dir: &Path) {
    let mut files = Vec::new();
    find_meeting_files(dir, &mut files);
    for f in files {
        let folder = f.parent().unwrap().to_path_buf();
        let Ok(t) = crate::paths::read_text(&f) else {
            rec.warnings.push(format!("unreadable {}", f.display()));
            continue;
        };
        let (mfm, _) = fm::parse(&t);
        let id = mfm.str("id").unwrap_or_else(|| name(&folder));
        let utterances = crate::paths::read_text(folder.join("transcript.md")).map(|t| parse_transcript(&t)).unwrap_or_default();
        if utterances.is_empty() {
            rec.warnings.push(format!("{id}: no transcript lines"));
        }
        rec.meetings.push(Meeting {
            title: mfm.str("title").unwrap_or_else(|| id.clone()),
            id,
            kind: mfm.str("kind").unwrap_or_else(|| "client".into()),
            started: mfm.str("started").unwrap_or_default(),
            duration_min: mfm.str("duration_min").and_then(|s| s.parse().ok()),
            attendees: mfm.list("attendees"),
            explicit_project: mfm.str("project"),
            speakers: mfm.map("speakers"),
            guide: mfm.str("guide"),
            folder,
            utterances,
        });
    }
    rec.meetings.sort_by(|a, b| a.started.cmp(&b.started));
}

pub fn load(layout: &Layout) -> Record {
    let mut rec = Record::default();
    for root in &layout.work_roots {
        load_projects(&mut rec, root);
    }
    let self_id = layout.config.get("self").and_then(|v| v.as_str());
    load_people(&mut rec, &layout.people_dir, self_id);
    resolve_orgs(&mut rec);
    load_meetings(&mut rec, &layout.meetings_dir);
    rec
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A people file in the owner's memory-harness format links to the
    /// client folder by its org wiki link, its aka reads as aliases, staff
    /// is a colleague, and its mail domain becomes the client's domain.
    #[test]
    fn harness_people_files() {
        let d = std::env::temp_dir().join(format!("rti-load-people-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("work/calder-foods/granola")).unwrap();
        fs::write(d.join("work/calder-foods/client.md"), "---\nname: Calder Foods\n---\n").unwrap();
        fs::write(d.join("work/calder-foods/granola/00-status.md"), "---\nname: Granola test\n---\n").unwrap();
        fs::create_dir_all(d.join("people")).unwrap();
        fs::write(d.join("people/nina-hart.md"), "---\nname: Nina Hart\naka: Nina, 妮娜\ntype: client\norg: \"[[Calder Foods]]\"\nrole: brand lead\nbrief: Owns the granola launch.\nmail: calderfoods.com\nsince: 2025-03\n---\n").unwrap();
        fs::write(d.join("people/ana-li.md"), "---\nname: Ana Li\naka: [Ana]\ntype: staff\norg: \"[[Studio|the studio]]\"\nmail: gmail.com\nleft: 2026-01\n---\n").unwrap();
        fs::write(d.join("people/owner-x.md"), "---\nname: Owner\n---\n").unwrap();
        fs::write(d.join("rti.json"), r#"{"self": "owner-x"}"#).unwrap();
        let rec = load(&Layout::for_root(&d));
        let nina = rec.people.iter().find(|p| p.id == "nina-hart").unwrap();
        assert_eq!(nina.org.as_deref(), Some("calder-foods"));
        assert_eq!(nina.aliases, vec!["Nina", "妮娜"]);
        assert!(!nina.colleague);
        let ana = rec.people.iter().find(|p| p.id == "ana-li").unwrap();
        assert!(ana.colleague);
        assert_eq!(ana.org.as_deref(), Some("Studio"), "an org with no client folder keeps its text");
        assert!(rec.people.iter().find(|p| p.id == "owner-x").unwrap().is_self);
        let calder = rec.clients.iter().find(|c| c.id == "calder-foods").unwrap();
        assert_eq!(calder.domains, vec!["calderfoods.com"]);
        assert_eq!(crate::link::resolve_person(&rec.people, "妮娜").map(|p| p.id.as_str()), Some("nina-hart"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn fact_lines() {
        let f = parse_facts("p", "- cities | 城市: 2 (Shanghai, Chengdu) [src: m1@04:10]\n- note without colon\n", "x");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].keys, vec!["cities", "城市"]);
        assert_eq!(f[0].value, "2 (Shanghai, Chengdu)");
        assert_eq!(f[0].source, "m1@04:10");
    }

    #[test]
    fn transcript_lines() {
        let u = parse_transcript("# t\n[00:05] Me: Hello there\n[1:02:03] Them (0.6): 你好。\nnot a line\n");
        assert_eq!(u.len(), 2);
        assert_eq!(u[1].confidence, Some(0.6));
        assert_eq!(u[0].confidence, None);
        assert_eq!(u[1].start_ms, 3_723_000);
        assert_eq!(u[1].label, "Them");
    }

    #[test]
    fn facts_heading_only() {
        assert_eq!(facts_section("# P\n- a: b\n## Facts\n- c: d\n## Next\n- e: f\n"), "- c: d\n");
    }
}
