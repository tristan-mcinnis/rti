//! Research mode: where the group is in the discussion guide, which questions
//! have been answered and by how many lines, what was skipped, section
//! overruns, spoken show-of-hands counts and the most repeated terms. All of
//! it is worked out from the transcript with no model, so it is instant and
//! testable; a model may add themes on top.

use crate::load::Utterance;
use crate::text::{clock, is_cjk, norm, tokens};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct Question {
    pub qid: String,
    pub section: String,
    pub text: String,
    pub en: String,
    pub instruction: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Section {
    pub id: String,
    pub title: String,
    pub minutes: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Guide {
    pub title: String,
    pub sections: Vec<Section>,
    pub questions: Vec<Question>,
}

/// Guide Markdown: `## S2 Morning routine (15 min)` headings and
/// `- S2Q1: 中文 | English` items; `- S1Q2 [instruction]: ...` is a note to
/// the moderator, never an answerable question.
pub fn parse_guide(text: &str) -> Guide {
    let (fm, body) = crate::fm::parse(text);
    let mut g = Guide { title: fm.str("title").unwrap_or_default(), ..Default::default() };
    for line in body.lines() {
        let line = line.trim();
        if let Some(h) = line.strip_prefix("## ") {
            let (head, minutes) = match h.rsplit_once('(') {
                Some((head, rest)) => (head.trim(), rest.trim_end_matches(')').trim_end_matches("min").trim().parse().ok()),
                None => (h.trim(), None),
            };
            let (id, title) = head.split_once(' ').unwrap_or((head, ""));
            g.sections.push(Section { id: id.into(), title: title.trim().into(), minutes });
        } else if let Some(item) = line.strip_prefix("- ") {
            let Some(section) = g.sections.last().map(|s| s.id.clone()) else { continue };
            let Some((head, rest)) = item.split_once(':') else { continue };
            let instruction = head.contains("[instruction]");
            let qid = head.replace("[instruction]", "").trim().to_string();
            if qid.is_empty() || qid.contains(' ') {
                continue;
            }
            let (text, en) = rest.split_once('|').unwrap_or((rest, ""));
            g.questions.push(Question { qid, section, text: text.trim().into(), en: en.trim().into(), instruction });
        }
    }
    g
}

/// Character pairs for CJK, word pairs otherwise: the unit of overlap.
fn grams(text: &str) -> Vec<String> {
    let t = tokens(text);
    let cjk = t.iter().filter(|x| x.chars().next().is_some_and(is_cjk)).count();
    if cjk * 2 >= t.len() {
        let chars: Vec<char> = text.chars().filter(|c| is_cjk(*c)).collect();
        chars.windows(2).map(|w| w.iter().collect()).collect()
    } else {
        t.windows(2).map(|w| w.join(" ")).collect()
    }
}

/// Dice overlap of the two texts' grams, 0 to 1.
pub fn similarity(a: &str, b: &str) -> f64 {
    let ga = grams(a);
    let gb = grams(b);
    if ga.is_empty() || gb.is_empty() {
        return 0.0;
    }
    let mut pool: HashMap<&str, i32> = HashMap::new();
    for g in &gb {
        *pool.entry(g).or_default() += 1;
    }
    let mut shared = 0;
    for g in &ga {
        if let Some(n) = pool.get_mut(g.as_str()).filter(|n| **n > 0) {
            *n -= 1;
            shared += 1;
        }
    }
    2.0 * shared as f64 / (ga.len() + gb.len()) as f64
}

/// A line counts as the moderator reading a guide question at or above this.
pub const ASKED: f64 = 0.6;

fn is_question(text: &str) -> bool {
    let t = text.trim_end();
    t.ends_with('？') || t.ends_with('?') || t.ends_with("吗。") || t.ends_with('吗')
}

#[derive(Debug, Clone, Serialize)]
pub struct QuestionState {
    pub qid: String,
    pub section: String,
    pub text: String,
    /// unasked, asked, thin (1 to 2 answers), answered (3 or more),
    /// skipped (its section closed unasked), not_recorded, instruction.
    pub status: String,
    pub asked_at: Option<String>,
    pub answers: usize,
    pub quotes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SectionTime {
    pub id: String,
    pub budget_min: Option<i64>,
    pub ran_min: f64,
    pub over: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Tally {
    pub qid: Option<String>,
    pub at: String,
    pub votes: Vec<(String, u32)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub elapsed: String,
    pub current: Option<String>,
    pub current_text: Option<String>,
    pub questions: Vec<QuestionState>,
    pub sections: Vec<SectionTime>,
    pub go_back_to: Vec<String>,
    pub tallies: Vec<Tally>,
    pub frequent_terms: Vec<(String, usize)>,
}

fn chinese_number(s: &str) -> Option<u32> {
    if let Ok(n) = s.parse() {
        return Some(n);
    }
    let digit = |c: char| "零一二三四五六七八九".find(c).map(|i| (i / 3) as u32).or(if c == '两' { Some(2) } else { None });
    let chars: Vec<char> = s.chars().collect();
    match chars.as_slice() {
        [c] if *c == '十' => Some(10),
        [c] => digit(*c),
        ['十', b] => Some(10 + digit(*b)?),
        [a, '十'] => Some(digit(*a)? * 10),
        [a, '十', b] => Some(digit(*a)? * 10 + digit(*b)?),
        _ => None,
    }
}

/// Spoken counts: 选B的举手，一二三四五，五位。选A的呢？一位。
fn tallies_in(text: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i + 2 < chars.len() {
        if chars[i] == '选' && chars[i + 1].is_ascii_alphanumeric() && chars[i + 2] == '的' {
            let option = chars[i + 1].to_string();
            // The count is the first "<number>位" before the next 选.
            let mut j = i + 3;
            let mut found = None;
            while j < chars.len() && chars[j] != '选' {
                if chars[j] == '位' {
                    let mut k = j;
                    while k > i + 3 && (chars[k - 1].is_ascii_digit() || "零一二两三四五六七八九十".contains(chars[k - 1])) {
                        k -= 1;
                    }
                    let num: String = chars[k..j].iter().collect();
                    found = chinese_number(&num);
                    if found.is_some() {
                        break;
                    }
                }
                j += 1;
            }
            if let Some(n) = found {
                out.push((option, n));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

const TERM_STOP: &str = "的了吗呢吧啊么是在有个这那们什怎哪为几说就都也还和与对我你他她它就会要不没很太挺真把被给让得着过一二三四五六七八九十嗯哦哈对好吧";

/// Tracks the guide over the transcript up to `until_ms` (all of it when None).
pub fn progress(guide: &Guide, lines: &[Utterance], until_ms: Option<i64>) -> Progress {
    let lines: Vec<&Utterance> = lines.iter().filter(|u| until_ms.is_none_or(|t| u.start_ms <= t)).collect();
    let order: Vec<&Question> = guide.questions.iter().collect();
    let mut states: Vec<QuestionState> = order
        .iter()
        .map(|q| QuestionState {
            qid: q.qid.clone(),
            section: q.section.clone(),
            text: q.text.clone(),
            status: if q.instruction { "instruction".into() } else { "unasked".into() },
            asked_at: None,
            answers: 0,
            quotes: Vec::new(),
        })
        .collect();

    let mut current: Option<usize> = None;
    let mut first_in_section: HashMap<String, i64> = HashMap::new();
    let mut tallies = Vec::new();
    let mut term_counts: HashMap<String, usize> = HashMap::new();
    let guide_norm: String = guide.questions.iter().map(|q| norm(&q.text)).collect::<Vec<_>>().join(" ");

    for u in &lines {
        if u.label == "Me" {
            continue; // the observer's mic: notes and backroom talk, never answers
        }
        // Does this line read a guide question? Prefer the nearest copy at
        // or after the current position, then the best match anywhere.
        let start = current.unwrap_or(0);
        let mut best: Option<(usize, f64)> = None;
        for (i, q) in order.iter().enumerate() {
            if q.instruction {
                continue;
            }
            let s = similarity(&u.text, &q.text);
            if s < ASKED {
                continue;
            }
            let ahead = i >= start;
            let better = match best {
                None => true,
                Some((bi, bs)) => {
                    let b_ahead = bi >= start;
                    (ahead && !b_ahead) || (ahead == b_ahead && (s > bs + 0.05 || ((s - bs).abs() <= 0.05 && i.abs_diff(start) < bi.abs_diff(start))))
                }
            };
            if better {
                best = Some((i, s));
            }
        }
        if let Some((i, _)) = best {
            current = Some(i);
            if states[i].asked_at.is_none() {
                states[i].asked_at = Some(clock(u.start_ms));
                if states[i].status == "unasked" {
                    states[i].status = "asked".into();
                }
            }
            first_in_section.entry(order[i].section.clone()).or_insert(u.start_ms);
            continue;
        }
        let votes = tallies_in(&u.text);
        if !votes.is_empty() {
            tallies.push(Tally { qid: current.map(|i| order[i].qid.clone()), at: clock(u.start_ms), votes });
            continue;
        }
        if is_question(&u.text) {
            continue; // a probe or follow-up: moderator talk, not an answer
        }
        let Some(i) = current else { continue };
        let chars = u.text.chars().filter(|c| is_cjk(*c) || c.is_alphanumeric()).count();
        if chars < 4 {
            continue; // 对对对, 嗯: a backchannel is not an answer
        }
        states[i].answers += 1;
        if states[i].quotes.len() < 3 {
            states[i].quotes.push(clock(u.start_ms));
        }
        // Runs of content characters, counted as 2- to 4-character terms.
        for run in u.text.split(|c: char| !is_cjk(c) || TERM_STOP.contains(c)) {
            let chars: Vec<char> = run.chars().collect();
            for n in 2..=4 {
                for w in chars.windows(n) {
                    let term: String = w.iter().collect();
                    if !guide_norm.contains(&norm(&term)) {
                        *term_counts.entry(term).or_default() += 1;
                    }
                }
            }
        }
    }

    // Statuses, skips and the sections' time.
    let current_section_pos = current.map(|i| guide.sections.iter().position(|s| s.id == order[i].section).unwrap_or(0));
    let first_asked_section = states.iter().filter(|s| s.asked_at.is_some())
        .filter_map(|s| guide.sections.iter().position(|x| x.id == s.section)).min();
    let mut go_back_to = Vec::new();
    for s in states.iter_mut() {
        if s.status == "instruction" {
            continue;
        }
        let pos = guide.sections.iter().position(|x| x.id == s.section).unwrap_or(0);
        if s.asked_at.is_some() {
            s.status = match s.answers {
                0 => "asked",
                1 | 2 => "thin",
                _ => "answered",
            }
            .into();
        } else if first_asked_section.is_some_and(|f| pos < f) {
            s.status = "not_recorded".into();
        } else if current_section_pos.is_some_and(|c| pos < c) {
            s.status = "skipped".into();
            go_back_to.push(s.qid.clone());
        }
    }
    let end_ms = lines.last().map(|u| u.start_ms).unwrap_or(0);
    let mut sections = Vec::new();
    let mut started: Vec<(&Section, i64)> = guide.sections.iter().filter_map(|s| first_in_section.get(&s.id).map(|t| (s, *t))).collect();
    started.sort_by_key(|(_, t)| *t);
    for (k, (s, t)) in started.iter().enumerate() {
        let next = started.get(k + 1).map(|(_, n)| *n).unwrap_or(end_ms);
        let ran = (next - t) as f64 / 60_000.0;
        sections.push(SectionTime {
            id: s.id.clone(),
            budget_min: s.minutes,
            ran_min: (ran * 10.0).round() / 10.0,
            over: s.minutes.is_some_and(|m| ran > m as f64 * 1.2),
        });
    }
    // Prefer the longest term that keeps most of its count (配料表 over 配料
    // and 料表), and drop any term inside one already kept.
    let mut ranked: Vec<(String, usize)> = term_counts.into_iter().filter(|(_, n)| *n >= 3).collect();
    ranked.sort_by(|a, b| (b.1 * b.0.chars().count()).cmp(&(a.1 * a.0.chars().count())).then(a.0.cmp(&b.0)));
    let mut frequent_terms: Vec<(String, usize)> = Vec::new();
    for (t, n) in ranked {
        if frequent_terms.iter().any(|(k, _)| k.contains(&t) || t.contains(k.as_str())) {
            continue;
        }
        frequent_terms.push((t, n));
        if frequent_terms.len() == 8 {
            break;
        }
    }
    Progress {
        elapsed: clock(end_ms),
        current: current.map(|i| order[i].qid.clone()),
        current_text: current.map(|i| order[i].text.clone()),
        questions: states,
        sections,
        go_back_to,
        tallies,
        frequent_terms,
    }
}

/// A plain-text view for the terminal and for agents.
pub fn render(p: &Progress) -> String {
    let mut out = format!("Elapsed {}  Now: {} {}\n", p.elapsed, p.current.as_deref().unwrap_or("-"), p.current_text.as_deref().unwrap_or(""));
    for s in &p.sections {
        out += &format!("  {} ran {} min of {}{}\n", s.id, s.ran_min, s.budget_min.map(|m| m.to_string()).unwrap_or("?".into()), if s.over { "  OVER" } else { "" });
    }
    for q in &p.questions {
        out += &format!("  [{:<12}] {} {} ({} answers{})\n", q.status, q.qid, q.text, q.answers,
            if q.quotes.is_empty() { String::new() } else { format!("; {}", q.quotes.join(", ")) });
    }
    if !p.go_back_to.is_empty() {
        out += &format!("Go back to: {}\n", p.go_back_to.join(", "));
    }
    for t in &p.tallies {
        let v: Vec<String> = t.votes.iter().map(|(o, n)| format!("{n} chose {o}")).collect();
        out += &format!("Show of hands at {} ({}): {}\n", t.at, t.qid.as_deref().unwrap_or("-"), v.join("; "));
    }
    if !p.frequent_terms.is_empty() {
        let v: Vec<String> = p.frequent_terms.iter().map(|(t, n)| format!("{t} ({n})")).collect();
        out += &format!("Said most: {}\n", v.join(", "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_tallies() {
        assert_eq!(chinese_number("五"), Some(5));
        assert_eq!(chinese_number("十二"), Some(12));
        assert_eq!(tallies_in("选B的举手，一二三四五，五位。选A的呢？一位。"), vec![("B".into(), 5), ("A".into(), 1)]);
    }

    #[test]
    fn reads_guide() {
        let g = parse_guide("## S1 Intro (10 min)\n- S1Q1: 你好？ | Hi?\n- S1Q2 [instruction]: 说明。 | Explain.\n");
        assert_eq!(g.sections[0].minutes, Some(10));
        assert_eq!(g.questions.len(), 2);
        assert!(g.questions[1].instruction);
        assert_eq!(g.questions[0].en, "Hi?");
    }

    #[test]
    fn paraphrase_matches() {
        assert!(similarity("能说说你们平常工作日早上是怎么过的吗？", "能说说你平常工作日早上是怎么过的吗？") > 0.8);
        assert!(similarity("我一般七点起床。", "能说说你平常工作日早上是怎么过的吗？") < 0.2);
    }
}
