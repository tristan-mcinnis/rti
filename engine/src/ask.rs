//! Recall. A question is routed to the cheapest path that can answer it:
//! a fact, a people or meeting lookup, then a passage search. Only the
//! passage path would ever need a model, and the engine returns its sources
//! so the caller can write one sentence from them.

use crate::text::{norm, query_terms, fts_any, Term};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::time::Instant;

#[derive(Debug, Serialize)]
pub struct Answer {
    /// fact, unverified, people, meeting, passage or none.
    pub answer: String,
    pub kind: &'static str,
    pub project: Option<String>,
    pub sources: Vec<String>,
    pub ms: f64,
}

struct ProjectRow {
    id: String,
    client_id: String,
    phrases: Vec<String>,
}

fn has_phrase(q_norm: &str, phrase: &str) -> bool {
    let p = norm(phrase);
    !p.is_empty() && format!(" {q_norm} ").contains(&format!(" {p} "))
}

fn projects(conn: &Connection) -> rusqlite::Result<Vec<ProjectRow>> {
    let mut st = conn.prepare("SELECT p.id, p.client_id, p.name, p.aliases, c.name, c.aliases,
        (SELECT COUNT(*) FROM projects p2 WHERE p2.client_id = p.client_id)
        FROM projects p JOIN clients c ON c.id = p.client_id")?;
    let rows = st.query_map([], |r| {
        let mut phrases = vec![r.get::<_, String>(2)?];
        phrases.extend(r.get::<_, String>(3)?.split('|').filter(|s| !s.is_empty()).map(String::from));
        // A client's name names the project only when the client has one.
        if r.get::<_, i64>(6)? == 1 {
            phrases.push(r.get::<_, String>(4)?);
            phrases.extend(r.get::<_, String>(5)?.split('|').filter(|s| !s.is_empty()).map(String::from));
        }
        Ok(ProjectRow { id: r.get(0)?, client_id: r.get(1)?, phrases })
    })?;
    rows.collect()
}

/// The project a question is about: named in it, else the given context,
/// else the project of the latest linked meeting.
/// Whether the project came from a guess (the latest meeting), so a search
/// may widen past it.
fn resolve_project<'a>(conn: &Connection, all: &'a [ProjectRow], q_norm: &str, context: Option<&str>) -> (Option<&'a ProjectRow>, Vec<String>, bool) {
    let mut best: Option<(&ProjectRow, usize, String)> = None;
    for p in all {
        for ph in &p.phrases {
            if has_phrase(q_norm, ph) {
                let len = norm(ph).len();
                if best.as_ref().is_none_or(|(_, l, _)| len > *l) {
                    best = Some((p, len, ph.clone()));
                }
            }
        }
    }
    if let Some((p, _, _)) = best {
        let named: Vec<String> = p.phrases.iter().filter(|ph| has_phrase(q_norm, ph)).cloned().collect();
        return (Some(p), named, false);
    }
    if let Some(c) = context {
        return (all.iter().find(|p| p.id == c), Vec::new(), false);
    }
    let ctx: Option<String> = conn.query_row("SELECT project_id FROM meetings WHERE project_id IS NOT NULL ORDER BY started DESC LIMIT 1", [], |r| r.get(0))
            .optional().ok().flatten();
    (ctx.and_then(|c| all.iter().find(|p| p.id == c)), Vec::new(), true)
}

fn without_phrases(terms: Vec<Term>, phrases: &[String]) -> Vec<Term> {
    let drop: Vec<Term> = phrases.iter().flat_map(|p| query_terms(p)).collect();
    terms.into_iter().filter(|t| !drop.contains(t)).collect()
}

/// The best fact: (value, source, verified, why).
/// How many things the question asks beyond the key: English words left
/// over, plus each run of Chinese characters the key and the project's name
/// do not cover (a run is roughly one word, since Chinese has no spaces).
fn uncovered(question: &str, terms: &[Term], key: &str, kt: &[Term]) -> usize {
    let words = terms.iter().filter(|t| matches!(t, Term::Word(_)) && !kt.contains(t)).count();
    let covered: Vec<char> = kt.iter().filter_map(|t| match t { Term::Cjk(p) => Some(p), _ => None })
        .flat_map(|p| p.chars().filter(|c| *c != ' ')).chain(key.chars()).collect();
    let in_terms: Vec<char> = terms.iter().filter_map(|t| match t { Term::Cjk(p) => Some(p), _ => None })
        .flat_map(|p| p.chars().filter(|c| *c != ' ')).collect();
    let mut runs = 0;
    let mut open = false;
    for c in question.chars() {
        let counts = crate::text::is_cjk(c) && !crate::text::CJK_STOP.contains(c) && in_terms.contains(&c) && !covered.contains(&c);
        if counts && !open {
            runs += 1;
        }
        open = counts;
    }
    words + runs
}

fn fact_answer(conn: &Connection, project: Option<&str>, question: &str, all: &[Term], terms: &[Term]) -> rusqlite::Result<Option<(String, String, bool, String)>> {
    let mut st = conn.prepare("SELECT keys, value, source, project_id, verified, why FROM facts WHERE ?1 IS NULL OR project_id = ?1")?;
    let rows: Vec<(String, String, String, String, bool, String)> = st
        .query_map(params![project], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
        .collect::<Result<_, _>>()?;
    let mut best: Option<(usize, (String, String, bool, String))> = None;
    for (keys, value, source, pid, verified, why) in rows {
        for key in keys.split(" | ") {
            let kt = query_terms(key);
            // Every key term must be asked, counting the project's own name
            // ("groups" in "the soy milk groups" still asks about groups).
            if kt.is_empty() || !kt.iter().all(|t| all.contains(t)) {
                continue;
            }
            // The key must be what the question is about, not one word of a
            // longer question: at most one thing left uncovered.
            if uncovered(question, terms, key, &kt) > 1 {
                continue;
            }
            if best.as_ref().is_none_or(|(n, _)| kt.len() > *n) {
                best = Some((kt.len(), (value.clone(), format!("{pid}: {source}"), verified, why.clone())));
            }
        }
    }
    Ok(best.map(|(_, a)| a))
}

struct PersonRow {
    id: String,
    phrases: Vec<String>,
}

fn people(conn: &Connection) -> rusqlite::Result<Vec<PersonRow>> {
    let mut st = conn.prepare("SELECT id, name, aliases FROM people WHERE is_self = 0")?;
    let rows = st.query_map([], |r| {
        let name: String = r.get(1)?;
        let mut phrases = vec![name.clone()];
        if let Some(first) = name.split_whitespace().next().filter(|f| f.chars().count() >= 3) {
            phrases.push(first.to_string());
        }
        phrases.extend(r.get::<_, String>(2)?.split('|').filter(|s| !s.is_empty()).map(String::from));
        Ok(PersonRow { id: r.get(0)?, phrases })
    })?;
    rows.collect()
}

fn starts_with_any(q: &str, words: &[&str]) -> bool {
    let first = q.split_whitespace().next().unwrap_or("");
    words.contains(&first)
}

pub fn ask(conn: &Connection, question: &str, context: Option<&str>) -> rusqlite::Result<Answer> {
    let t0 = Instant::now();
    let q_norm = norm(question);
    let all = projects(conn)?;
    let (project, named, guessed) = resolve_project(conn, &all, &q_norm, context);
    let pid = project.map(|p| p.id.clone());
    let terms = without_phrases(query_terms(question), &named);
    let done = |answer: String, kind: &'static str, sources: Vec<String>| Answer {
        answer,
        kind,
        project: pid.clone(),
        sources,
        ms: t0.elapsed().as_secs_f64() * 1000.0,
    };
    let persons = people(conn)?;
    let person = persons.iter().find(|p| p.phrases.iter().any(|ph| has_phrase(&q_norm, ph)));

    // When did we last talk to <person>?
    if starts_with_any(&q_norm, &["when"]) && person.is_some()
        && ["last", "talk", "talked", "meet", "met", "spoke", "call"].iter().any(|w| format!(" {q_norm} ").contains(&format!(" {w} ")))
    {
        let p = person.unwrap();
        let row: Option<(String, String, String)> = conn.query_row(
            "SELECT m.id, m.title, m.started FROM meetings m JOIN meeting_people mp ON mp.meeting_id = m.id
             WHERE mp.person_id = ?1 ORDER BY m.started DESC LIMIT 1", params![p.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        if let Some((id, title, started)) = row {
            return Ok(done(format!("{} ({title})", &started[..started.len().min(10)]), "meeting", vec![id]));
        }
    }

    // Who ...?
    if starts_with_any(&q_norm, &["who"]) || question.contains('谁') {
        let attended = ["attend", "attended", "join", "joined", "wa", "was"].iter().any(|w| format!(" {q_norm} ").contains(&format!(" {w} ")));
        if attended {
            // The meeting whose title shares the most words with the question.
            let mut st = conn.prepare("SELECT id, title FROM meetings")?;
            let meetings: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            let q_terms = query_terms(question);
            let best = meetings.iter().map(|(id, t)| (q_terms.iter().filter(|x| x.in_norm(&norm(t))).count(), id))
                .filter(|(n, _)| *n > 0).max_by_key(|(n, _)| *n);
            if let Some((_, mid)) = best {
                let mut st = conn.prepare("SELECT p.name FROM meeting_people mp JOIN people p ON p.id = mp.person_id
                    WHERE mp.meeting_id = ?1 AND p.is_self = 0 ORDER BY p.name")?;
                let names: Vec<String> = st.query_map(params![mid], |r| r.get(0))?.collect::<Result<_, _>>()?;
                if !names.is_empty() {
                    return Ok(done(names.join(", "), "people", vec![mid.clone()]));
                }
            }
        }
        if let Some(p) = project {
            let mut st = conn.prepare("SELECT pe.name, COUNT(*) n FROM meeting_people mp JOIN meetings m ON m.id = mp.meeting_id
                JOIN people pe ON pe.id = mp.person_id WHERE m.project_id = ?1 AND pe.org = ?2
                GROUP BY pe.id ORDER BY n DESC, pe.name")?;
            let names: Vec<String> = st.query_map(params![p.id, p.client_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
            if !names.is_empty() {
                return Ok(done(names.join(", "), "people", vec![p.id.clone()]));
            }
        }
    }

    // A fact.
    // A fact whose source line is missing or was misheard is shown as a
    // lead to check, never asserted.
    if let Some((value, source, verified, why)) = fact_answer(conn, pid.as_deref(), question, &query_terms(question), &terms)? {
        if verified {
            return Ok(done(value, "fact", vec![source]));
        }
        return Ok(done(format!("Unverified: {value} ({why}; check the transcript)"), "unverified", vec![source]));
    }

    // A passage: the best transcript lines, in the project first.
    if let Some(q) = fts_any(&terms) {
        let sql = "SELECT u.id, u.text FROM utterances_fts f JOIN utterances u ON u.id = f.utterance_id
                   JOIN meetings m ON m.id = u.meeting_id
                   WHERE utterances_fts MATCH ?1 AND (?2 IS NULL OR m.project_id = ?2)
                   ORDER BY bm25(utterances_fts) LIMIT 3";
        let mut st = conn.prepare(sql)?;
        let mut hits: Vec<(String, String)> = st.query_map(params![q, pid], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        if hits.is_empty() && guessed {
            hits = st.query_map(params![q, Option::<String>::None], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        }
        if let Some((_, text)) = hits.first() {
            let answer = text.clone();
            return Ok(done(answer, "passage", hits.into_iter().map(|(id, _)| id).collect()));
        }
    }
    Ok(done("No answer in the record.".into(), "none", Vec::new()))
}
