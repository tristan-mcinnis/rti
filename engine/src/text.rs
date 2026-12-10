//! Text normalisation shared by the index and the questions, so both sides of
//! a match are spelled the same way: English words lowercased and lightly
//! stemmed, Chinese split into single characters.

pub fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF)
}

/// Plural and simple suffix folding: cities -> city, groups -> group.
pub fn stem(word: &str) -> String {
    let w = word.to_lowercase();
    let n = w.chars().count();
    if n > 4 && w.ends_with("ies") {
        return format!("{}y", &w[..w.len() - 3]);
    }
    if n > 4 && (w.ends_with("ches") || w.ends_with("shes") || w.ends_with("sses") || w.ends_with("xes")) {
        return w[..w.len() - 2].to_string();
    }
    if n > 3 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
        return w[..w.len() - 1].to_string();
    }
    w
}

/// A run of text as tokens: stemmed English words (digits kept) and single
/// Chinese characters, in order.
pub fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut Vec<String>| {
        if !word.is_empty() {
            out.push(stem(word));
            word.clear();
        }
    };
    for c in text.chars() {
        if is_cjk(c) {
            flush(&mut word, &mut out);
            out.push(c.to_string());
        } else if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// The form stored in FTS columns: tokens joined by spaces.
pub fn norm(text: &str) -> String {
    tokens(text).join(" ")
}

const STOP: &[&str] = &[
    "a", "an", "the", "is", "are", "was", "were", "be", "do", "did", "does", "what", "whats", "which",
    "how", "many", "much", "in", "on", "of", "for", "to", "this", "that", "these", "those", "we", "our",
    "us", "i", "me", "my", "you", "your", "they", "them", "their", "it", "its", "s", "and", "or", "about",
    "say", "said", "with", "at", "by", "from", "any", "there", "here", "study", "project", "when", "who",
    "where", "why", "again", "last", "time", "can", "could", "would", "should", "will", "have", "has",
    "had", "re", "ve", "ll", "d", "t", "m", "tell", "give", "please", "anyone", "someone", "raise",
    "concern", "mention", "think", "thought",
];

pub const CJK_STOP: &str = "的了吗呢吧啊么是在有个这那们什怎哪为几说就都也还和与对";

pub fn is_stop(token: &str) -> bool {
    STOP.contains(&token)
}

/// Search terms for a question: content English stems, and Chinese bigrams
/// built from runs with stop characters removed.
pub fn query_terms(question: &str) -> Vec<Term> {
    let mut terms = Vec::new();
    let mut run: Vec<char> = Vec::new();
    let flush_run = |run: &mut Vec<char>, terms: &mut Vec<Term>| {
        if run.len() == 1 {
            terms.push(Term::Cjk(run[0].to_string()));
        }
        for pair in run.windows(2) {
            terms.push(Term::Cjk(format!("{} {}", pair[0], pair[1])));
        }
        run.clear();
    };
    for t in tokens(question) {
        let c = t.chars().next().unwrap_or(' ');
        if is_cjk(c) {
            if CJK_STOP.contains(c) {
                flush_run(&mut run, &mut terms);
            } else {
                run.push(c);
            }
        } else {
            flush_run(&mut run, &mut terms);
            if !is_stop(&t) && !t.is_empty() {
                terms.push(Term::Word(t));
            }
        }
    }
    flush_run(&mut run, &mut terms);
    terms.dedup();
    terms
}

#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Word(String),
    Cjk(String),
}

impl Term {
    /// The term as one FTS5 query atom.
    pub fn fts(&self) -> String {
        match self {
            Term::Word(w) => format!("\"{}\"", w.replace('"', "")),
            Term::Cjk(p) => format!("\"{}\"", p),
        }
    }

    /// Whether the normalised text holds this term.
    pub fn in_norm(&self, norm: &str) -> bool {
        let padded = format!(" {} ", norm);
        match self {
            Term::Word(w) | Term::Cjk(w) => padded.contains(&format!(" {} ", w)),
        }
    }
}

/// An FTS5 query matching any of the terms.
pub fn fts_any(terms: &[Term]) -> Option<String> {
    if terms.is_empty() {
        return None;
    }
    Some(terms.iter().map(Term::fts).collect::<Vec<_>>().join(" OR "))
}

/// "04:10" or "1:02:03" to milliseconds.
pub fn parse_clock(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    let nums: Option<Vec<i64>> = parts.iter().map(|p| p.parse::<i64>().ok()).collect();
    let nums = nums?;
    let secs = match nums.as_slice() {
        [m, s] => m * 60 + s,
        [h, m, s] => h * 3600 + m * 60 + s,
        _ => return None,
    };
    Some(secs * 1000)
}

pub fn clock(ms: i64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_plurals() {
        assert_eq!(stem("Cities"), "city");
        assert_eq!(stem("groups"), "group");
        assert_eq!(stem("class"), "class");
        assert_eq!(stem("status"), "status");
    }

    #[test]
    fn splits_chinese() {
        assert_eq!(norm("燕麦奶 Oat drinks"), "燕 麦 奶 oat drink");
    }

    #[test]
    fn question_terms() {
        let t = query_terms("这个项目有几个城市？");
        assert!(t.contains(&Term::Cjk("城 市".into())));
        assert!(!t.iter().any(|x| x == &Term::Cjk("几 个".into())));
        let t = query_terms("How many cities in this study?");
        assert_eq!(t, vec![Term::Word("city".into())]);
    }

    #[test]
    fn clocks() {
        assert_eq!(parse_clock("04:10"), Some(250_000));
        assert_eq!(parse_clock("1:00:01"), Some(3_601_000));
        assert_eq!(clock(250_000), "04:10");
    }
}

/// The numbers a text states, as digit strings: "2,400" is 2400, and number
/// words count too (English and Chinese, cardinals and English ordinals), so
/// a fact's "800" matches a line that says "eight hundred" or "八百", and
/// "12 March" matches "the twelfth of March".
pub fn numbers(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut digits = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let joins = c == ',' && !digits.is_empty() && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit());
        if c.is_ascii_digit() {
            digits.push(c);
        } else if !joins && !digits.is_empty() {
            out.push(std::mem::take(&mut digits));
        }
    }
    if !digits.is_empty() {
        out.push(digits);
    }
    out.extend(english_numbers(text));
    out.extend(chinese_numbers(&chars));
    out
}

fn english_word(w: &str) -> Option<(u64, bool)> {
    const UNITS: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const ORDINALS: [&str; 20] = ["zeroth", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth", "eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth", "sixteenth", "seventeenth", "eighteenth", "nineteenth"];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    const TENTHS: [&str; 8] = ["twentieth", "thirtieth", "fortieth", "fiftieth", "sixtieth", "seventieth", "eightieth", "ninetieth"];
    // (value, is a unit or teen)
    if let Some(n) = UNITS.iter().position(|x| *x == w).or_else(|| ORDINALS.iter().position(|x| *x == w)) {
        return Some((n as u64, true));
    }
    TENS.iter().position(|x| *x == w).or_else(|| TENTHS.iter().position(|x| *x == w)).map(|t| ((t as u64 + 2) * 10, false))
}

fn english_numbers(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
    let mut out = Vec::new();
    let (mut total, mut current, mut open, mut last_unit) = (0u64, 0u64, false, false);
    let mut flush = |total: &mut u64, current: &mut u64, open: &mut bool| {
        if *open {
            out.push((*total + *current).to_string());
        }
        (*total, *current, *open) = (0, 0, false);
    };
    for w in words {
        if let Some((n, unit)) = english_word(w) {
            // "one two" is two numbers; "twenty five" is one.
            if open && (last_unit || (unit && current % 10 != 0) || (!unit && current % 100 != 0)) {
                flush(&mut total, &mut current, &mut open);
            }
            current += n;
            open = true;
            last_unit = unit;
        } else if open && w == "hundred" {
            current = current.max(1) * 100;
            last_unit = false;
        } else if open && (w == "thousand" || w == "million") {
            total += current.max(1) * if w == "thousand" { 1000 } else { 1_000_000 };
            current = 0;
            last_unit = false;
        } else if !(open && w == "and") {
            flush(&mut total, &mut current, &mut open);
        }
    }
    flush(&mut total, &mut current, &mut open);
    out
}

fn chinese_numbers(chars: &[char]) -> Vec<String> {
    const ZH: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    let digit = |c: char| if c == '两' { Some(2) } else { ZH.iter().position(|z| *z == c).map(|d| d as u64) };
    let scale = |c: char| match c {
        '十' => Some(10),
        '百' => Some(100),
        '千' => Some(1000),
        '万' => Some(10_000),
        _ => None,
    };
    let mut out = Vec::new();
    let (mut total, mut section, mut pending, mut open) = (0u64, 0u64, None::<u64>, false);
    for &c in chars.iter().chain(std::iter::once(&' ')) {
        if let Some(d) = digit(c) {
            if let Some(p) = pending {
                // 一二 is two numbers.
                out.push((total + section + p).to_string());
                (total, section) = (0, 0);
            }
            pending = Some(d);
            open = true;
        } else if let Some(m) = scale(c) {
            let n = pending.take().unwrap_or(1);
            if m == 10_000 {
                total = (total + section + n) * m;
                section = 0;
            } else {
                section += n * m;
            }
            open = true;
        } else {
            if open {
                out.push((total + section + pending.unwrap_or(0)).to_string());
            }
            (total, section, pending, open) = (0, 0, None, false);
        }
    }
    out
}

#[cfg(test)]
mod number_tests {
    use super::numbers;

    #[test]
    fn numbers_in_digits_and_words() {
        assert_eq!(numbers("2,400 people in 4 cities"), vec!["2400", "4"]);
        assert!(numbers("four cities, forty-two groups").contains(&"42".to_string()));
        assert!(numbers("four cities").contains(&"4".to_string()));
        assert!(numbers("两个城市，每组八个人").contains(&"8".to_string()));
        assert!(numbers("二十五位").contains(&"25".to_string()));
        assert!(numbers("十五").contains(&"15".to_string()));
        assert!(numbers("someone said nothing").is_empty());
        assert!(numbers("we raised it to eight hundred respondents").contains(&"800".to_string()));
        assert!(numbers("two thousand four hundred").contains(&"2400".to_string()));
        assert!(numbers("on the twelfth of March").contains(&"12".to_string()));
        assert!(numbers("twenty five pounds").contains(&"25".to_string()));
        assert!(numbers("八百人，两千五百块，一万二千").contains(&"800".to_string()));
        assert!(numbers("两千五百块").contains(&"2500".to_string()));
        assert!(numbers("一万二千").contains(&"12000".to_string()));
        assert!(numbers("五块钱一瓶").contains(&"5".to_string()));
    }
}
