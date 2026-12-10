//! Links each meeting to a project and its speakers to people. Unlinked beats
//! wrong: a meeting is linked only when one project clearly wins.

use crate::load::{Meeting, Person, Project, Record};
use crate::text::norm;

#[derive(Debug, Clone)]
pub struct MeetingLinks {
    pub meeting_id: String,
    pub project: Option<String>,
    pub why: String,
    /// (person id, role): attendee, self or colleague.
    pub people: Vec<(String, String)>,
    /// (speaker label, person id).
    pub speakers: Vec<(String, String)>,
}

/// The lowest score that may link, and the lead it needs over the runner-up.
const MIN_SCORE: i32 = 4;
const MIN_LEAD: i32 = 2;

fn contains_phrase(haystack_norm: &str, phrase: &str) -> bool {
    let p = norm(phrase);
    !p.is_empty() && format!(" {haystack_norm} ").contains(&format!(" {p} "))
}

pub fn resolve_person<'a>(people: &'a [Person], who: &str) -> Option<&'a Person> {
    let w = who.trim().to_lowercase();
    if w.is_empty() {
        return None;
    }
    people.iter().find(|p| p.id == w || p.emails.iter().any(|e| *e == w))
        .or_else(|| people.iter().find(|p| p.name.to_lowercase() == w || p.aliases.iter().any(|a| a.to_lowercase() == w)))
        .or_else(|| by_mail_name(people, &w))
}

/// People files that keep only a mail domain (`mail: calderfoods.com`) still
/// match a full address: `nina.hart@calderfoods.com` is Nina Hart when the
/// local part spells her name and the domain is hers. Exactly one match, or
/// none.
fn by_mail_name<'a>(people: &'a [Person], w: &str) -> Option<&'a Person> {
    let (local, domain) = w.rsplit_once('@')?;
    let spelled: String = local.split(['.', '_', '-']).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    let mut hits = people.iter().filter(|p| {
        p.domains.iter().any(|d| d == domain)
            && (p.name.to_lowercase() == spelled || p.aliases.iter().any(|a| a.to_lowercase() == spelled))
    });
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

fn email_domain(s: &str) -> Option<String> {
    s.rsplit_once('@').map(|(_, d)| d.trim().to_lowercase())
}

fn project_phrases(p: &Project) -> Vec<String> {
    let mut v = vec![p.name.clone()];
    v.extend(p.aliases.iter().cloned());
    v
}

fn score(rec: &Record, m: &Meeting, p: &Project, title: &str, lines: &[String]) -> (i32, Vec<String>) {
    let mut s = 0;
    let mut why = Vec::new();
    let phrases = project_phrases(p);
    if phrases.iter().any(|ph| contains_phrase(title, ph)) {
        s += 4;
        why.push("title".to_string());
    }
    if let Some(c) = rec.clients.iter().find(|c| c.id == p.client_id) {
        let mut names = vec![c.name.clone()];
        names.extend(c.aliases.iter().cloned());
        if names.iter().any(|n| contains_phrase(title, n)) {
            s += 1;
            why.push("client in title".into());
        }
        let from_client = m.attendees.iter().any(|a| {
            email_domain(a).is_some_and(|d| c.domains.contains(&d))
                || resolve_person(&rec.people, a).and_then(|p| p.org.clone()).as_deref() == Some(c.id.as_str())
        });
        if from_client {
            s += 2;
            why.push("client attendee".into());
        }
    }
    let hits = lines.iter().filter(|l| phrases.iter().any(|ph| contains_phrase(l, ph))).count();
    if hits >= 2 {
        s += 3;
        why.push(format!("said {hits}x"));
    } else if hits == 1 {
        s += 1;
        why.push("said once".into());
    }
    (s, why)
}

pub fn link_meeting(rec: &Record, m: &Meeting) -> MeetingLinks {
    let mut out = MeetingLinks {
        meeting_id: m.id.clone(),
        project: None,
        why: String::new(),
        people: Vec::new(),
        speakers: Vec::new(),
    };

    // People present.
    for a in &m.attendees {
        if let Some(p) = resolve_person(&rec.people, a) {
            let role = if p.is_self { "self" } else if p.colleague { "colleague" } else { "attendee" };
            if !out.people.iter().any(|(id, _)| *id == p.id) {
                out.people.push((p.id.clone(), role.into()));
            }
        }
    }

    // Project.
    if let Some(explicit) = &m.explicit_project {
        let e = explicit.to_lowercase();
        if let Some(p) = rec.projects.iter().find(|p| p.id == e || p.name.to_lowercase() == e) {
            out.project = Some(p.id.clone());
            out.why = "explicit".into();
        }
    }
    if out.project.is_none() && m.kind != "personal" {
        let title = norm(&m.title);
        let lines: Vec<String> = m.utterances.iter().map(|u| norm(&u.text)).collect();
        let mut scored: Vec<(i32, &Project, Vec<String>)> =
            rec.projects.iter().map(|p| { let (s, w) = score(rec, m, p, &title, &lines); (s, p, w) }).collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        let best = scored.first();
        let second = scored.get(1).map(|x| x.0).unwrap_or(0);
        match best {
            Some((s, p, why)) if *s >= MIN_SCORE && s - second >= MIN_LEAD => {
                out.project = Some(p.id.clone());
                out.why = format!("score {s} ({}), next {second}", why.join(", "));
            }
            Some((s, _, _)) => out.why = format!("unlinked: best {s}, next {second}"),
            None => out.why = "unlinked: no projects".into(),
        }
    }

    // Speakers.
    let labels: Vec<String> = {
        let mut v: Vec<String> = m.utterances.iter().map(|u| u.label.clone()).collect();
        v.sort();
        v.dedup();
        v
    };
    for (label, who) in &m.speakers {
        if let Some(p) = resolve_person(&rec.people, who) {
            out.speakers.push((label.clone(), p.id.clone()));
        }
    }
    let named = |label: &str, out: &MeetingLinks| out.speakers.iter().any(|(l, _)| l == label);
    let externals: Vec<&String> = out.people.iter().filter(|(_, r)| r == "attendee").map(|(id, _)| id).collect();
    let others: Vec<&String> = labels.iter().filter(|l| l.as_str() != "Me").collect();
    for label in &labels {
        if named(label, &out) {
            continue;
        }
        let person = if label == "Me" {
            rec.people.iter().find(|p| p.is_self).map(|p| p.id.clone())
        } else if let Some(p) = resolve_person(&rec.people, label) {
            Some(p.id.clone())
        } else if label == "Them" && others.len() == 1 && externals.len() == 1 {
            Some(externals[0].clone())
        } else {
            None
        };
        if let Some(pid) = person {
            out.speakers.push((label.clone(), pid));
        }
    }
    out
}

pub fn link_all(rec: &Record) -> Vec<MeetingLinks> {
    rec.meetings.iter().map(|m| link_meeting(rec, m)).collect()
}
