//! `rti upgrade MEETING`: re-transcribes a meeting's audio with Soniox's
//! file API, through the script RTI already uses (`transcribe-soniox.py`).
//!
//! The live transcript is kept as `transcript.live.md`; the upgraded one
//! becomes `transcript.md`. Facts cite times, so a fact whose line moved
//! reads Unverified until it is checked again: never silently wrong.
//! Once upgraded, `rti sync` writes source changes to `transcript.live.md`
//! and leaves the upgrade alone.

use crate::import::{read_hex, read_rti_session};
use crate::text::{clock, parse_clock};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leg {
    Mic,
    System,
    /// One file with everyone on it: labels stay Soniox's own.
    Mixed,
}

const AUDIO: [&str; 8] = ["wav", "m4a", "mp3", "flac", "ogg", "opus", "caf", "aac"];

/// Audio files in a source folder, each with its leg, read from the name.
pub fn find_audio(dir: &Path) -> Vec<(PathBuf, Leg)> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO.contains(&e.to_lowercase().as_str())))
        // Hex writes `system.importing.wav` while an import is still running.
        .filter(|p| !p.to_string_lossy().contains(".importing."))
        .collect();
    files.sort();
    let leg = |p: &Path| {
        let n = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ["system", "remote", "them", "output"].iter().any(|w| n.contains(w)) {
            Leg::System
        } else if ["mic", "input"].iter().any(|w| n.contains(w)) {
            Leg::Mic
        } else {
            Leg::Mixed
        }
    };
    let mut out: Vec<(PathBuf, Leg)> = files.into_iter().map(|p| { let l = leg(&p); (p, l) }).collect();
    // A lone unnamed file next to a named leg is the other leg.
    if out.len() == 2 {
        match (out[0].1, out[1].1) {
            (Leg::Mixed, Leg::System) => out[0].1 = Leg::Mic,
            (Leg::Mixed, Leg::Mic) => out[0].1 = Leg::System,
            (Leg::System, Leg::Mixed) => out[1].1 = Leg::Mic,
            (Leg::Mic, Leg::Mixed) => out[1].1 = Leg::System,
            _ => {}
        }
    }
    out
}

/// The script's txt output: `[00:01:05] Speaker 2: text` (the label and the
/// brackets are optional). Mic lines are Me (clusters on one mic split
/// people, so they are never trusted); system lines are Them, or Them N when
/// Soniox heard more than one voice there.
pub fn parse_txt(text: &str, leg: Leg) -> Vec<(i64, String, String)> {
    let mut raw = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (stamp, rest) = if let Some(r) = line.strip_prefix('[') {
            match r.split_once(']') { Some(x) => x, None => continue }
        } else {
            match line.split_once(' ') { Some(x) => x, None => continue }
        };
        let Some(ms) = parse_clock(stamp.trim()) else { continue };
        let rest = rest.trim().trim_start_matches(['-', ' ']);
        let (speaker, said) = match rest.split_once(':') {
            Some((s, t)) if s.trim().len() <= 20 && s.trim().starts_with("Speaker") => (Some(s.trim().trim_start_matches("Speaker").trim().to_string()), t.trim()),
            _ => (None, rest),
        };
        if !said.is_empty() {
            raw.push((ms, speaker, said.to_string()));
        }
    }
    let mut voices: Vec<String> = raw.iter().filter_map(|r| r.1.clone()).collect();
    voices.sort();
    voices.dedup();
    raw.into_iter().map(|(ms, sp, said)| {
        let label = match leg {
            Leg::Mic => "Me".to_string(),
            Leg::System if voices.len() > 1 => format!("Them {}", sp.unwrap_or_default()).trim().to_string(),
            Leg::System => "Them".to_string(),
            Leg::Mixed => sp.map(|n| format!("Speaker {n}")).unwrap_or_else(|| "Speaker".into()),
        };
        (ms, label, said)
    }).collect()
}

/// The meeting folder for an id, anywhere under the meetings folder.
pub fn meeting_dir(meetings_dir: &Path, id: &str) -> Option<PathBuf> {
    let mut stack = vec![meetings_dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n == id) && p.join("meeting.md").exists() {
                    return Some(p);
                }
                stack.push(p);
            }
        }
    }
    None
}

/// The folder a meeting was imported from, by its `source:` line.
pub fn source_dir(meeting: &Path, hex_dirs: &[PathBuf], rti_dirs: &[PathBuf]) -> Result<PathBuf, String> {
    let md = crate::paths::read_text(meeting.join("meeting.md")).map_err(|e| e.to_string())?;
    let source = md.lines().find_map(|l| l.strip_prefix("source:")).map(str::trim).ok_or("meeting.md has no source")?;
    let found = if let Some(id) = source.strip_prefix("hex:") {
        hex_dirs.iter().map(|d| d.join(id)).find(|p| p.is_dir())
            .or_else(|| hex_dirs.iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
                .map(|e| e.path()).find(|p| read_hex(p).is_ok_and(|m| m.source == source)))
    } else if let Some(name) = source.strip_prefix("rti:") {
        rti_dirs.iter().map(|d| d.join(name)).find(|p| p.is_dir() && read_rti_session(p).is_ok())
    } else {
        None
    };
    found.ok_or_else(|| format!("source {source} not found"))
}

pub struct Upgrade {
    pub script: PathBuf,
    pub python: String,
    pub key: String,
}

impl Upgrade {
    /// The script path is `soniox_file_script` in `rti.json`, else RTI's own
    /// default. The key is `SONIOX_API_KEY`, else RTI's saved `soniox` key.
    pub fn from(cfg: &serde_json::Value) -> Result<Upgrade, String> {
        let home = crate::paths::home();
        let script = match cfg["soniox_file_script"].as_str() {
            Some(s) => s.strip_prefix("~/").map(|r| home.join(r)).unwrap_or_else(|| PathBuf::from(s)),
            None => home.join("skills/file-transcriber/scripts/transcribe-soniox.py"),
        };
        let key = crate::llm::saved_key("SONIOX_API_KEY", cfg["soniox_key_file"].as_str(), "soniox")
            .ok_or("no Soniox key: set SONIOX_API_KEY or save one in RTI's settings")?;
        let python = cfg["python"].as_str().unwrap_or(if cfg!(windows) { "python" } else { "python3" }).to_string();
        Ok(Upgrade { script, python, key })
    }

    fn transcribe(&self, audio: &Path, out: &Path) -> Result<String, String> {
        if !self.script.exists() {
            return Err(format!("no Soniox script at {}", self.script.display()));
        }
        // The key goes through the environment, never the command line.
        let status = Command::new(&self.python).arg(&self.script)
            .args(["-f".as_ref(), audio.as_os_str(), "-l".as_ref(), "en".as_ref(), "zh".as_ref(),
                "--format".as_ref(), "txt".as_ref(), "-o".as_ref(), out.as_os_str()])
            .env("SONIOX_API_KEY", &self.key).status().map_err(|e| format!("{}: {e}", self.python))?;
        if !status.success() {
            return Err(format!("Soniox script failed on {}", audio.display()));
        }
        fs::read_to_string(out).map_err(|e| e.to_string())
    }

    /// Transcribes every leg and replaces the meeting's transcript.
    /// Returns the number of lines written.
    pub fn run(&self, meeting: &Path, source: &Path) -> Result<usize, String> {
        let audio = find_audio(source);
        if audio.is_empty() {
            return Err(format!("no audio in {}", source.display()));
        }
        let mut lines = Vec::new();
        for (i, (file, leg)) in audio.iter().enumerate() {
            let out = meeting.join(format!(".upgrade-{i}.txt"));
            let text = self.transcribe(file, &out);
            let _ = fs::remove_file(&out);
            lines.extend(parse_txt(&text?, *leg));
        }
        if lines.is_empty() {
            return Err("Soniox returned no words; the transcript is unchanged".into());
        }
        lines.sort_by_key(|l| l.0);
        let live = meeting.join("transcript.live.md");
        let current = meeting.join("transcript.md");
        if !live.exists() {
            fs::copy(&current, &live).map_err(|e| e.to_string())?;
        }
        let mut out = format!("# Transcript\n\nUpgraded with Soniox from {} audio file(s). The live transcript is transcript.live.md.\n\n", audio.len());
        for (ms, label, said) in &lines {
            out += &format!("[{}] {}: {}\n", clock(*ms), label, said.replace('\n', " "));
        }
        fs::write(&current, out).map_err(|e| e.to_string())?;
        Ok(lines.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rti-upgrade-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn legs_from_names() {
        let d = temp("legs");
        for f in ["audio-mic.wav", "audio-system.wav", "notes.md"] {
            fs::write(d.join(f), "").unwrap();
        }
        let legs: Vec<Leg> = find_audio(&d).into_iter().map(|a| a.1).collect();
        assert_eq!(legs, vec![Leg::Mic, Leg::System]);
        let d = temp("pair");
        fs::write(d.join("audio.wav"), "").unwrap();
        fs::write(d.join("system.wav"), "").unwrap();
        let legs: Vec<Leg> = find_audio(&d).into_iter().map(|a| a.1).collect();
        assert_eq!(legs, vec![Leg::Mic, Leg::System], "a plain file beside the system leg is the mic");
    }

    #[test]
    fn labels_by_leg() {
        let t = "[00:00:05] Speaker 1: Hello there\n[00:01:10] Speaker 2: 你好\nnot a line\n";
        assert_eq!(parse_txt(t, Leg::Mic)[0], (5000, "Me".into(), "Hello there".into()));
        assert_eq!(parse_txt(t, Leg::System)[1].1, "Them 2");
        assert_eq!(parse_txt("[00:05] Hi\n", Leg::System), vec![(5000, "Them".into(), "Hi".into())]);
        assert_eq!(parse_txt(t, Leg::Mixed)[1].1, "Speaker 2");
        assert_eq!(parse_txt("[00:05] Note: price is 3: up\n", Leg::Mic)[0].2, "Note: price is 3: up");
    }

    #[test]
    fn upgrade_keeps_live_transcript_and_survives_sync() {
        let root = temp("run");
        let hex = root.join("hex/77");
        fs::create_dir_all(&hex).unwrap();
        fs::write(hex.join("manifest.json"), r#"{"id":"77","status":"complete","created_at_ms":1794510000000}"#).unwrap();
        fs::write(hex.join("transcript.ndjson"), "{\"source\":\"system\",\"start_ms\":1000,\"text\":\"helo\"}\n").unwrap();
        fs::write(hex.join("mic.wav"), "x").unwrap();
        fs::write(hex.join("system.wav"), "x").unwrap();
        let meetings = root.join("meetings");
        crate::import::sync(&meetings, &[root.join("hex")], &[], false);
        let id = "2026-11-12-1900-hex-77";
        let dir = meeting_dir(&meetings, id).unwrap();
        assert_eq!(source_dir(&dir, &[root.join("hex")], &[]).unwrap(), hex);
        // A stand-in script: writes one line naming the leg it was given.
        let script = root.join("fake.py");
        fs::write(&script, "import sys,os\na=sys.argv\nassert os.environ['SONIOX_API_KEY']=='k'\nf=a[a.index('-f')+1]\nopen(a[a.index('-o')+1],'w').write('[00:00:0%s] Speaker 1: %s\\n' % ('1' if 'mic' in f else '2', os.path.basename(f)))\n").unwrap();
        let up = Upgrade { script, python: if cfg!(windows) { "python" } else { "python3" }.into(), key: "k".into() };
        assert_eq!(up.run(&dir, &hex).unwrap(), 2);
        let t = fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert!(t.contains("[00:01] Me: mic.wav") && t.contains("[00:02] Them: system.wav"), "{t}");
        assert!(fs::read_to_string(dir.join("transcript.live.md")).unwrap().contains("helo"));
        // A later source change lands in the live copy, not the upgrade.
        fs::write(hex.join("transcript.ndjson"), "{\"source\":\"system\",\"start_ms\":1000,\"text\":\"hello\"}\n").unwrap();
        assert_eq!(crate::import::sync(&meetings, &[root.join("hex")], &[], false).updated, 1);
        assert!(fs::read_to_string(dir.join("transcript.live.md")).unwrap().contains("hello"));
        assert_eq!(fs::read_to_string(dir.join("transcript.md")).unwrap(), t);
    }
}
