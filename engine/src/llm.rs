//! The one model step: an OpenAI-compatible chat call, made with the system
//! `curl` so the engine carries no TLS stack. Used for two things only:
//! writing one sentence from passage sources (`ask --llm`) and pulling cited
//! facts from a finished meeting (`extract`). Every fact it returns must cite
//! a transcript line that exists, or it is dropped.

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
    key: String,
}

/// A key from `env`, else from RTI's saved credentials
/// (`~/Library/Application Support/RTI/credentials.json` unless `file`).
pub fn saved_key(env: &str, file: Option<&str>, name: &str) -> Option<String> {
    std::env::var(env).ok().filter(|k| !k.trim().is_empty()).or_else(|| {
        let home = std::env::var_os("HOME")?;
        let default = std::path::Path::new(&home).join("Library/Application Support/RTI/credentials.json");
        let file = file.map(std::path::PathBuf::from).unwrap_or(default);
        let creds: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
        creds[name].as_str().map(String::from).filter(|k| !k.trim().is_empty())
    })
}

impl LlmConfig {
    /// `rti.json` `llm: {base_url, model}`; the key comes from `RTI_LLM_KEY`
    /// and is never written to disk or passed on a command line.
    ///
    /// Without `RTI_LLM_KEY`, the key RTI's Settings already saved is used:
    /// `~/Library/Application Support/RTI/credentials.json`, entry
    /// `deepseek` (override with `llm.key_file` and `llm.key_name`).
    pub fn from(cfg: &Value) -> Option<LlmConfig> {
        let llm = &cfg["llm"];
        let key = saved_key("RTI_LLM_KEY", llm["key_file"].as_str(), llm["key_name"].as_str().unwrap_or("deepseek"))?;
        Some(LlmConfig {
            base_url: llm["base_url"].as_str().unwrap_or("https://api.deepseek.com/v1").trim_end_matches('/').to_string(),
            model: llm["model"].as_str().unwrap_or("deepseek-chat").to_string(),
            key,
        })
    }
}

/// Sends one chat request and returns the reply text. `RTI_LLM_REPLY` (a
/// file path) stands in for the network in tests.
pub fn chat(cfg: &LlmConfig, system: &str, user: &str, max_tokens: u32) -> Result<String, String> {
    if let Ok(path) = std::env::var("RTI_LLM_REPLY") {
        return std::fs::read_to_string(path).map_err(|e| e.to_string());
    }
    let body = json!({
        "model": cfg.model,
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        "temperature": 0,
        "max_tokens": max_tokens,
    });
    // Headers go through a private temp file so the key never shows in `ps`.
    let header_path = std::env::temp_dir().join(format!("rti-llm-{}.h", std::process::id()));
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&header_path).map_err(|e| e.to_string())?;
        writeln!(f, "Authorization: Bearer {}\nContent-Type: application/json", cfg.key).map_err(|e| e.to_string())?;
    }
    let child = Command::new("curl")
        .args(["-sS", "--max-time", "20", "-H"])
        .arg(format!("@{}", header_path.display()))
        .args(["--data-binary", "@-"])
        .arg(format!("{}/chat/completions", cfg.base_url))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let result = (|| {
        let mut child = child.map_err(|e| format!("curl: {e}"))?;
        child.stdin.take().unwrap().write_all(body.to_string().as_bytes()).map_err(|e| e.to_string())?;
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("curl failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("bad reply: {e}"))?;
        v["choices"][0]["message"]["content"].as_str().map(String::from)
            .ok_or_else(|| format!("no answer in reply: {}", v["error"]["message"].as_str().unwrap_or("unknown")))
    })();
    let _ = std::fs::remove_file(&header_path);
    result
}

pub const ANSWER_SYSTEM: &str = "You answer a question about the user's meetings from the transcript lines given. \
Answer in one or two short sentences, in the language of the question. Cite every claim with its line id in square brackets, \
for example [m1@04:10]. Use only the lines given. If they do not answer the question, reply exactly: Not in the record.";

/// The prompt for a passage answer: the question and the numbered sources.
pub fn answer_prompt(question: &str, sources: &[(String, String, String)]) -> String {
    let mut p = format!("Question: {question}\n\nTranscript lines (id, speaker, text):\n");
    for (id, label, text) in sources {
        p += &format!("[{id}] {label}: {text}\n");
    }
    p
}

pub const EXTRACT_SYSTEM: &str = "You read a meeting transcript and list the durable project facts stated in it: \
numbers, dates, scope, budget, deliverables, decisions, names of concepts or markets. Not opinions, not small talk. \
Reply with JSON only: {\"facts\": [{\"key\": \"short noun phrase, e.g. cities\", \"value\": \"as stated, e.g. 2 (Shanghai, Chengdu)\", \"src\": \"the id of the one line that states it\"}]}. \
Every fact must cite exactly one line id from the transcript. If a line is unclear or garbled, leave that fact out.";

pub fn extract_prompt(lines: &[(String, String, String)]) -> String {
    let mut p = String::from("Transcript (id, speaker, text):\n");
    for (id, label, text) in lines {
        p += &format!("[{id}] {label}: {text}\n");
    }
    p
}

/// Facts from a model reply, keeping only those that cite a known line.
/// Returns (key, value, src) and the count dropped.
pub fn parse_facts(reply: &str, known_ids: &[String]) -> (Vec<(String, String, String)>, usize) {
    let start = reply.find('{').unwrap_or(0);
    let end = reply.rfind('}').map(|i| i + 1).unwrap_or(reply.len());
    let v: Value = serde_json::from_str(&reply[start.min(end)..end]).unwrap_or(Value::Null);
    let mut kept = Vec::new();
    let mut dropped = 0;
    for f in v["facts"].as_array().cloned().unwrap_or_default() {
        let (Some(k), Some(val), Some(src)) = (f["key"].as_str(), f["value"].as_str(), f["src"].as_str()) else {
            dropped += 1;
            continue;
        };
        let clean = |s: &str| s.replace(['\n', '|', '[', ']'], " ").replace(':', " -").trim().to_string();
        if known_ids.iter().any(|id| id == src) && !k.trim().is_empty() && !val.trim().is_empty() {
            kept.push((clean(k), clean(val), src.to_string()));
        } else {
            dropped += 1;
        }
    }
    (kept, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_cited_facts() {
        let reply = "Here you go:\n{\"facts\": [{\"key\": \"cities\", \"value\": \"2: Shanghai, Chengdu\", \"src\": \"m@02:30\"},\
            {\"key\": \"budget\", \"value\": \"380k\", \"src\": \"m@99:00\"}, {\"key\": \"x\"}]}";
        let (kept, dropped) = parse_facts(reply, &["m@02:30".to_string()]);
        assert_eq!(kept, vec![("cities".into(), "2 - Shanghai, Chengdu".into(), "m@02:30".into())]);
        assert_eq!(dropped, 2);
    }

    #[test]
    fn prompt_lists_ids() {
        let p = answer_prompt("q?", &[("m@00:01".into(), "Them".into(), "hi".into())]);
        assert!(p.contains("[m@00:01] Them: hi"));
    }
}
