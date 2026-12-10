//! A small front matter reader: the subset of YAML that RTI's own files use.
//!
//! ```text
//! ---
//! name: Oat drink U&A
//! aliases: [oat drink, 燕麦饮]
//! attendees:
//!   - mei.lin@lumo-foods.example
//! speakers:
//!   Them: mei-lin
//! ---
//! ```

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    List(Vec<String>),
    Map(Vec<(String, String)>),
}

#[derive(Debug, Default, Clone)]
pub struct FrontMatter {
    pub fields: BTreeMap<String, Value>,
}

impl FrontMatter {
    pub fn str(&self, key: &str) -> Option<String> {
        match self.fields.get(key)? {
            Value::Str(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        }
    }

    pub fn list(&self, key: &str) -> Vec<String> {
        match self.fields.get(key) {
            Some(Value::List(v)) => v.clone(),
            Some(Value::Str(s)) if !s.is_empty() => vec![s.clone()],
            _ => Vec::new(),
        }
    }

    pub fn map(&self, key: &str) -> Vec<(String, String)> {
        match self.fields.get(key) {
            Some(Value::Map(v)) => v.clone(),
            _ => Vec::new(),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        matches!(self.str(key).as_deref(), Some("true") | Some("yes"))
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2 && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\''))) {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn inline_list(s: &str) -> Option<Vec<String>> {
    let s = s.trim();
    if !(s.starts_with('[') && s.ends_with(']')) {
        return None;
    }
    Some(s[1..s.len() - 1].split(',').map(unquote).filter(|x| !x.is_empty()).collect())
}

/// Splits a file into its front matter and body. A file without front matter
/// has empty fields and the whole text as body.
pub fn parse(text: &str) -> (FrontMatter, String) {
    let mut fm = FrontMatter::default();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---\n") else {
        return (fm, text.to_string());
    };
    let Some(end) = rest.find("\n---") else {
        return (fm, text.to_string());
    };
    let head = &rest[..end];
    let body = rest[end + 4..].trim_start_matches(['-']).trim_start_matches('\n').to_string();

    let mut current: Option<String> = None;
    for line in head.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        let trimmed = line.trim();
        if indented {
            let Some(key) = current.clone() else { continue };
            if let Some(item) = trimmed.strip_prefix("- ") {
                match fm.fields.entry(key).or_insert(Value::List(Vec::new())) {
                    Value::List(v) => v.push(unquote(item)),
                    other => *other = Value::List(vec![unquote(item)]),
                }
            } else if let Some((k, v)) = trimmed.split_once(':') {
                match fm.fields.entry(key).or_insert(Value::Map(Vec::new())) {
                    Value::Map(m) => m.push((unquote(k), unquote(v))),
                    other => *other = Value::Map(vec![(unquote(k), unquote(v))]),
                }
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_string();
            let v = v.trim();
            let value = match inline_list(v) {
                Some(list) => Value::List(list),
                None => Value::Str(unquote(v)),
            };
            fm.fields.insert(key.clone(), value);
            current = Some(key);
        }
    }
    (fm, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fields_lists_and_maps() {
        let text = "---\nname: Oat drink\naliases: [oat drink, 燕麦饮]\nattendees:\n  - a@x.example\n  - b@x.example\nspeakers:\n  Them: mei-lin\nself: true\n---\n# Body\n";
        let (fm, body) = parse(text);
        assert_eq!(fm.str("name").as_deref(), Some("Oat drink"));
        assert_eq!(fm.list("aliases"), vec!["oat drink", "燕麦饮"]);
        assert_eq!(fm.list("attendees").len(), 2);
        assert_eq!(fm.map("speakers"), vec![("Them".to_string(), "mei-lin".to_string())]);
        assert!(fm.flag("self"));
        assert_eq!(body, "# Body\n");
    }

    #[test]
    fn no_front_matter() {
        let (fm, body) = parse("# Just text\n");
        assert!(fm.fields.is_empty());
        assert_eq!(body, "# Just text\n");
    }
}
