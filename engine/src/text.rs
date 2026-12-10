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

const CJK_STOP: &str = "的了吗呢吧啊么是在有个这那们什怎哪为几说就都也还和与对";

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
/// words (English up to ninety-nine, Chinese up to 九十九) count too, so a
/// fact's "4" matches a line that says "four" or "四".
pub fn numbers(text: &str) -> Vec<String> {
    const EN: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    const ZH: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    let mut out = Vec::new();
    let mut digits = String::new();
    let chars: Vec<char> = text.chars().collect();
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
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
    let mut i = 0;
    while i < words.len() {
        if let Some(t) = TENS.iter().position(|w| *w == words[i]) {
            let unit = words.get(i + 1).and_then(|w| EN[1..10].iter().position(|x| x == w)).map(|u| u + 1);
            out.push(((t + 2) * 10 + unit.unwrap_or(0)).to_string());
            i += 1 + unit.is_some() as usize;
            continue;
        }
        if let Some(n) = EN.iter().position(|w| *w == words[i]) {
            out.push(n.to_string());
        }
        i += 1;
    }
    // 两 is two; 十 alone is ten, 二十 twenty, 十五 fifteen, 二十五 twenty-five.
    let zh: Vec<Option<usize>> = chars.iter().map(|c| if *c == '两' { Some(2) } else { ZH.iter().position(|z| z == c) }).collect();
    let mut i = 0;
    while i < chars.len() {
        let tens_at = |j: usize| chars.get(j) == Some(&'十');
        if let Some(d) = zh[i] {
            if tens_at(i + 1) {
                let unit = zh.get(i + 2).copied().flatten();
                out.push((d * 10 + unit.unwrap_or(0)).to_string());
                i += 2 + unit.is_some() as usize;
                continue;
            }
            out.push(d.to_string());
        } else if chars[i] == '十' {
            let unit = zh.get(i + 1).copied().flatten();
            out.push((10 + unit.unwrap_or(0)).to_string());
            i += 1 + unit.is_some() as usize;
            continue;
        }
        i += 1;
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
    }
}
