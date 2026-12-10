//! `rti eval`: scores linking and recall on a corpus against expected
//! answers, and fails when a score drops below its target or the baseline.

use crate::ask::ask;
use crate::index::build;
use crate::link::link_all;
use crate::load::{load, Layout};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Deserialize)]
struct Cases {
    links: Vec<LinkCase>,
    speakers: Vec<SpeakerCase>,
    questions: Vec<Question>,
    #[serde(default)]
    research: Option<ResearchCase>,
}

#[derive(Deserialize)]
struct ResearchCase {
    meeting: String,
    checkpoints: Vec<Checkpoint>,
    skipped: Vec<String>,
    not_recorded: Vec<String>,
    overrun: Vec<String>,
    tally: std::collections::BTreeMap<String, u32>,
}

#[derive(Deserialize)]
struct Checkpoint {
    at: String,
    qid: String,
}

#[derive(Deserialize)]
struct LinkCase {
    meeting: String,
    project: Option<String>,
}

#[derive(Deserialize)]
struct SpeakerCase {
    meeting: String,
    label: String,
    person: String,
}

#[derive(Deserialize)]
struct Question {
    q: String,
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    expect: Option<String>,
    #[serde(default)]
    sources: Vec<String>,
    /// Text the answer must not contain: a fact from the wrong project.
    #[serde(default)]
    not: Vec<String>,
    #[serde(default = "yes")]
    gate: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Scores {
    pub link_accuracy: f64,
    pub wrong_links: usize,
    pub speaker_accuracy: f64,
    pub recall_accuracy: f64,
    pub stretch_accuracy: f64,
    pub p95_ms: f64,
    #[serde(default)]
    pub research_accuracy: f64,
}

/// Targets from docs/v2/GOAL.md.
pub const TARGET: Scores = Scores {
    link_accuracy: 1.0,
    wrong_links: 0,
    speaker_accuracy: 0.9,
    recall_accuracy: 0.9,
    stretch_accuracy: 0.0,
    p95_ms: 50.0,
    research_accuracy: 0.9,
};

fn correct(q: &Question, answer: &str, sources: &[String]) -> bool {
    if q.not.iter().any(|n| answer.to_lowercase().contains(&n.to_lowercase())) {
        return false;
    }
    if q.expect.is_none() && q.sources.is_empty() {
        return !q.not.is_empty();
    }
    let by_text = q.expect.as_ref().map(|e| answer.to_lowercase().contains(&e.to_lowercase()));
    let by_source = if q.sources.is_empty() { None } else { Some(sources.iter().any(|s| q.sources.contains(s))) };
    match (by_text, by_source) {
        (Some(a), Some(b)) => a || b,
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => false,
    }
}

pub fn run(root: &Path, cases_path: &Path, verbose: bool) -> Result<Scores, String> {
    let layout = Layout::for_root(root);
    let rec = load(&layout);
    let links = link_all(&rec);
    let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
    build(&conn, &rec, &links).map_err(|e| e.to_string())?;
    let cases: Cases = serde_json::from_str(&std::fs::read_to_string(cases_path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", cases_path.display()))?;

    let mut ok = 0;
    let mut wrong = 0;
    for c in &cases.links {
        let got = links.iter().find(|l| l.meeting_id == c.meeting);
        let got_p = got.and_then(|l| l.project.clone());
        if got.is_none() {
            return Err(format!("case names unknown meeting {}", c.meeting));
        }
        if got_p == c.project {
            ok += 1;
        } else if got_p.is_some() {
            wrong += 1;
        }
        if verbose || got_p != c.project {
            let mark = if got_p == c.project { "ok  " } else { "MISS" };
            println!("{mark} link {} -> {:?} (want {:?}; {})", c.meeting, got_p, c.project, got.unwrap().why);
        }
    }
    let link_accuracy = ok as f64 / cases.links.len().max(1) as f64;

    let mut sok = 0;
    for c in &cases.speakers {
        let got = links.iter().find(|l| l.meeting_id == c.meeting)
            .and_then(|l| l.speakers.iter().find(|(lab, _)| *lab == c.label).map(|(_, p)| p.clone()));
        let hit = got.as_deref() == Some(c.person.as_str());
        if hit {
            sok += 1;
        }
        if verbose || !hit {
            println!("{} speaker {} {} -> {:?} (want {})", if hit { "ok  " } else { "MISS" }, c.meeting, c.label, got, c.person);
        }
    }
    let speaker_accuracy = sok as f64 / cases.speakers.len().max(1) as f64;

    let (mut gated, mut gated_ok, mut stretch, mut stretch_ok) = (0, 0, 0, 0);
    let mut times = Vec::new();
    for q in &cases.questions {
        let mut last = None;
        for _ in 0..5 {
            let a = ask(&conn, &q.q, q.context.as_deref()).map_err(|e| e.to_string())?;
            times.push(a.ms);
            last = Some(a);
        }
        let a = last.unwrap();
        let hit = correct(q, &a.answer, &a.sources);
        if q.gate {
            gated += 1;
            gated_ok += hit as usize;
        } else {
            stretch += 1;
            stretch_ok += hit as usize;
        }
        if verbose || (!hit && q.gate) {
            let mark = if hit { "ok  " } else if q.gate { "MISS" } else { "gap " };
            println!("{mark} ask {:?} -> [{}] {} {:?}", q.q, a.kind, a.answer, a.sources);
        }
    }
    let research_accuracy = match &cases.research {
        Some(r) => score_research(&layout, r, verbose)?,
        None => 1.0,
    };
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p95 = times.get(((times.len() as f64) * 0.95) as usize).or(times.last()).copied().unwrap_or(0.0);
    Ok(Scores {
        link_accuracy,
        wrong_links: wrong,
        speaker_accuracy,
        recall_accuracy: gated_ok as f64 / gated.max(1) as f64,
        stretch_accuracy: if stretch == 0 { 1.0 } else { stretch_ok as f64 / stretch as f64 },
        p95_ms: (p95 * 100.0).round() / 100.0,
        research_accuracy,
    })
}

/// Share of research expectations met: each checkpoint, then the skipped,
/// not-recorded and overrun sets and the tally as one item each.
fn score_research(layout: &Layout, r: &ResearchCase, verbose: bool) -> Result<f64, String> {
    let mut items = 0;
    let mut ok = 0;
    let mut mark = |hit: bool, what: String| {
        items += 1;
        ok += hit as usize;
        if verbose || !hit {
            println!("{} research {what}", if hit { "ok  " } else { "MISS" });
        }
    };
    for c in &r.checkpoints {
        let at = crate::text::parse_clock(&c.at).ok_or("bad checkpoint time")?;
        let p = crate::guide_progress(layout, &r.meeting, Some(at))?;
        mark(p.current.as_deref() == Some(c.qid.as_str()), format!("at {} -> {:?} (want {})", c.at, p.current, c.qid));
    }
    let p = crate::guide_progress(layout, &r.meeting, None)?;
    let with = |status: &str| -> Vec<String> { p.questions.iter().filter(|q| q.status == status).map(|q| q.qid.clone()).collect() };
    mark(with("skipped") == r.skipped, format!("skipped {:?} (want {:?})", with("skipped"), r.skipped));
    mark(with("not_recorded") == r.not_recorded, format!("not recorded {:?} (want {:?})", with("not_recorded"), r.not_recorded));
    let over: Vec<String> = p.sections.iter().filter(|s| s.over).map(|s| s.id.clone()).collect();
    mark(over == r.overrun, format!("overrun {over:?} (want {:?})", r.overrun));
    let votes: std::collections::BTreeMap<String, u32> = p.tallies.iter().flat_map(|t| t.votes.clone()).collect();
    mark(votes == r.tally, format!("tally {votes:?} (want {:?})", r.tally));
    Ok(ok as f64 / items as f64)
}

/// Failures against the targets and the baseline. Latency is held to its
/// target only, since CI machines vary.
pub fn check(s: &Scores, base: &Scores) -> Vec<String> {
    let mut f = Vec::new();
    let floor = |name: &str, got: f64, target: f64, base: f64, f: &mut Vec<String>| {
        let need = target.max(base);
        if got + 1e-9 < need {
            f.push(format!("{name} {got:.3} is below {need:.3}"));
        }
    };
    floor("link_accuracy", s.link_accuracy, TARGET.link_accuracy, base.link_accuracy, &mut f);
    floor("speaker_accuracy", s.speaker_accuracy, TARGET.speaker_accuracy, base.speaker_accuracy, &mut f);
    floor("recall_accuracy", s.recall_accuracy, TARGET.recall_accuracy, base.recall_accuracy, &mut f);
    floor("research_accuracy", s.research_accuracy, TARGET.research_accuracy, base.research_accuracy, &mut f);
    floor("stretch_accuracy", s.stretch_accuracy, 0.0, base.stretch_accuracy, &mut f);
    if s.wrong_links > TARGET.wrong_links.min(base.wrong_links) {
        f.push(format!("wrong_links {} (allowed {})", s.wrong_links, TARGET.wrong_links));
    }
    if s.p95_ms > TARGET.p95_ms {
        f.push(format!("p95_ms {} is over {}", s.p95_ms, TARGET.p95_ms));
    }
    f
}
