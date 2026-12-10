//! The window: Hex's sidebar on the left, a bordered panel on the right with
//! the pane's header, and the pane: Ask, Meetings (list and detail, live
//! transcript) or Research (the guide, or a project picker).

use std::sync::Arc;

use rune::{Cx, El, Tx, col, el, row, text};
use rune_kit::TextInput;

use crate::style::*;
use crate::{Live, Pane, Rti, Selected};

pub fn view(s: &Rti, cx: &mut Cx<Rti>) -> El {
    let dark = cx.system_dark();
    let p = Paint::new(dark, cx.env().scale);
    crate::match_title_bar(p.k.c.bg_deep, dark);
    let (title, actions, body) = match s.pane {
        Pane::Ask => ("Ask", Vec::new(), ask_pane(s, p)),
        Pane::Meetings => ("Meetings", recording_action(s, p), meetings_pane(s, p)),
        Pane::Research => ("Research", research_actions(s, p), research_pane(s, p)),
    };
    let mut panel = col()
        .key("panel")
        .role("main")
        .grow(1.0)
        .shrink()
        .mt(8.0)
        .mr(8.0)
        .mb(8.0)
        .radius(p.k.radius.lg)
        .fill(p.k.c.bg_base)
        .border(p.hair, p.k.c.border_weak)
        .padding(p.hair)
        .clip_soft(0.0)
        .child(pane_header(p, title, actions))
        .child(pane_header_rule(p));
    if let Some(e) = &s.error {
        panel = panel.child(col().key("notices").px(EDGE).pt(12.0).child(notice_panel(p, "engine-error", "RTI couldn't read its folder.", e, Tone::Danger)));
    }
    let panel = panel.child(body);
    let window = row().key("window").role("none").fill(p.k.c.bg_deep).child(sidebar(s, p)).child(panel);
    rune_kit::root(window, Vec::new())
}

// --- Sidebar ---------------------------------------------------------------------

fn sidebar(s: &Rti, p: Paint) -> El {
    let nav = col()
        .key("nav")
        .role("list")
        .focus_group()
        .focus_follows()
        .child(nav_item(p, "nav-ask", "Ask", ASK_ICON, s.pane == Pane::Ask, |s, tx| crate::go(s, Pane::Ask, tx)))
        .child(nav_item(p, "nav-meetings", "Meetings", &MEETINGS_ICON, s.pane == Pane::Meetings, |s, tx| crate::go(s, Pane::Meetings, tx)))
        .child(nav_item(p, "nav-research", "Research", GUIDE_ICON, s.pane == Pane::Research, |s, tx| crate::go(s, Pane::Research, tx)));
    let c = &p.k.c;
    let version = row()
        .key("version-and-quit")
        .center_y()
        .w_full()
        .justify_between()
        .child(footer_line(p, "version", &format!("Version {}", crate::VERSION), p.faint()))
        .child(footer_link(p, "quit", "Quit RTI", |_, tx| tx.quit()));
    let sync_words = if s.sync_line.is_empty() { "Sync meetings now".to_string() } else { sync_summary(&s.sync_line) };
    let footer = col()
        .key("footer")
        .mt(12.0)
        .gap(2.0)
        .child(footer_link(p, "open-folder", "Open RTI folder", |_, tx| crate::open_path(crate::root(), tx)))
        .child(version)
        .child(footer_link(p, "sync", &sync_words, |s, _| crate::sync(s)).help("Sync meetings now"));
    let _ = c;
    col()
        .key("sidebar")
        .role("navigation")
        .w(SIDEBAR_W)
        .h_full()
        .pt(SIDEBAR_TOP - NAV_ROW_GAP / 2.0)
        .pb(12.0)
        .px(8.0)
        .child(nav.grow(1.0))
        .child(footer)
}

/// `rti sync`'s line, short enough for the sidebar.
fn sync_summary(line: &str) -> String {
    if line.starts_with("Sync") {
        return line.to_string();
    }
    let n = |word: &str| line.split(", ").find(|p| p.contains(word)).and_then(|p| p.split(' ').next()).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
    let new = n("created") + n("updated");
    let mut out = if new > 0 { format!("Synced · {new} new") } else { "Synced · up to date".to_string() };
    if n("still recording") > 0 {
        out += " · 1 recording";
    }
    out
}

// --- Ask -------------------------------------------------------------------------

fn ask_pane(s: &Rti, p: Paint) -> El {
    let field = TextInput::new(&s.question)
        .placeholder("Ask about a project: how many cities in this study?")
        .leading_icon(SEARCH_ICON)
        .width(None)
        .height(36.0)
        .on_edit(|s: &mut Rti| &mut s.question)
        .on_submit(|s: &mut Rti, _| crate::ask(s))
        .build(p.k)
        .key("ask-field");
    let mut content = page("ask").pt(BODY_TOP).child(field);
    if s.asking {
        content = content.child(text("Looking…").key("asking").font(DESCRIPTION).color(p.faint()));
    } else if let Some(e) = &s.answer_error {
        content = content.child(notice_panel(p, "ask-error", "No answer.", e, Tone::Warning));
    } else if let Some(a) = &s.answer {
        let mut meta = vec![a.kind.replace('_', " "), format!("{} ms", s.answer_ms)];
        meta.extend(a.project.clone());
        let answer = a.answer.clone();
        let copied = s.copied.as_deref() == Some("answer");
        let body = col()
            .key("answer-row")
            .px(ROW_PX)
            .py(14.0)
            .gap(10.0)
            .child(text(s.asked.clone()).key("asked").font(DESCRIPTION).color(p.faint()).wrap())
            .child(text(a.answer.clone()).key("answer").font(p.k.ty.body).color(p.text()).wrap().selectable(true))
            .child(
                row()
                    .key("answer-meta")
                    .gap(8.0)
                    .center_y()
                    .child(meta_text(p, &meta.join(" · ")).grow(1.0).shrink())
                    .child(quiet_action(p, "copy-answer", COPY_ICON, Some(if copied { "Copied" } else { "Copy" }), "Copy answer", move |s, tx| {
                        tx.copy(answer.clone());
                        s.copied = Some("answer".into());
                    })),
            );
        let mut rows = vec![body];
        for (i, src) in a.sources.iter().enumerate() {
            rows.push(row().key(format!("source{i}")).px(ROW_PX).py(10.0).gap(8.0).center_y().child(rune::icon(FOLDER_ICON, 14.0).color(p.k.c.icon_faint)).child(meta_text(p, src)));
        }
        content = content.child(section(p, "answer", "Answer", rows));
    } else {
        content = content.child(
            col()
                .key("ask-hint")
                .gap(4.0)
                .px(4.0)
                .child(text("Answers come from your project files and meeting transcripts, with their sources.").font(DESCRIPTION).color(p.muted()).wrap())
                .child(text("Ctrl+Alt+Space opens this from anywhere.").font(DESCRIPTION).color(p.faint())),
        );
    }
    scroll_body(p.k, "ask-scroll", content)
}

// --- Meetings ----------------------------------------------------------------------

fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

/// Start recording, or the elapsed time and Stop & transcribe.
fn recording_action(s: &Rti, p: Paint) -> Vec<El> {
    if let Some(busy) = s.hex_busy {
        return vec![text(busy).key("meeting-busy").font(DESCRIPTION).color(p.muted())];
    }
    match &s.status.recording {
        Some(live) => vec![
            row()
                .key("stop-meeting-control")
                .gap(12.0)
                .center_y()
                .child(row().key("elapsed-group").gap(6.0).center_y().child(pulsing_dot(p.danger())).child(text(clock(live.elapsed_ms)).key("elapsed").font(p.clock()).color(p.muted())))
                .child(button(p, "stop-meeting", "Stop & transcribe", ButtonKind::Secondary, true, |s, _| crate::stop_recording(s))),
        ],
        None if s.selected == Some(Selected::New) => Vec::new(),
        None => vec![button(p, "start-meeting", "Start recording", ButtonKind::Primary, true, |s, tx| {
            s.selected = Some(Selected::New);
            s.hex_note = None;
            tx.focus_when_shown("new-title", false);
        })],
    }
}

fn day_label(started: &str) -> String {
    // started is ISO: 2026-11-12T19:00:00+08:00
    let today = today();
    let day = started.get(..10).unwrap_or("");
    if day == today {
        return "Today".into();
    }
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let m: usize = started.get(5..7).and_then(|x| x.parse().ok()).unwrap_or(1);
    let d: u32 = started.get(8..10).and_then(|x| x.parse().ok()).unwrap_or(1);
    let y = started.get(..4).unwrap_or("");
    if y == today.get(..4).unwrap_or("") { format!("{} {d}", months[m.clamp(1, 12) - 1]) } else { format!("{} {d}, {y}", months[m.clamp(1, 12) - 1]) }
}

fn today() -> String {
    // Civil date from the Unix day count (UTC; close enough to group days).
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let z = secs / 86_400 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn hhmm(started: &str) -> String {
    let h: u32 = started.get(11..13).and_then(|x| x.parse().ok()).unwrap_or(0);
    let m = started.get(14..16).unwrap_or("00");
    let (h12, ap) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{h12}:{m} {ap}")
}

fn meetings_pane(s: &Rti, p: Paint) -> El {
    let search = TextInput::new(&s.search)
        .placeholder("Search meetings")
        .width(None)
        .leading_icon(SEARCH_ICON)
        .on_edit(|s: &mut Rti| &mut s.search)
        .build(p.k)
        .key("meetings-search");
    let needle = s.search.text.trim().to_lowercase();
    let mut list = col().key("meetings-list").label("Meetings");
    let mut first = true;
    if let Some(live) = &s.status.recording {
        list = list.child(group(p, "day-live", "Today", true));
        first = false;
        list = list.child(item(
            p,
            Item {
                key: "meeting-live".into(),
                title: live.title.clone(),
                meta: if live.status == "transcribing" { "Transcribing".into() } else { "Recording".into() },
                meta_ink: Some(if live.status == "transcribing" { p.k.c.text_accent } else { p.danger() }),
                time: clock(live.elapsed_ms),
                selected: s.selected == Some(Selected::Live),
            },
            Some(&CALL_ICON),
            |s| s.selected = Some(Selected::Live),
        ));
    }
    let mut day = String::new();
    let mut count = 0;
    for m in &s.status.meetings {
        let project = m.project.as_ref().map(|p| p.name.clone());
        if !needle.is_empty() && !m.title.to_lowercase().contains(&needle) && !project.as_deref().unwrap_or("").to_lowercase().contains(&needle) {
            continue;
        }
        let label = day_label(&m.started);
        if label != day {
            list = list.child(group(p, &format!("day{count}"), &label, first));
            first = false;
            day = label;
        }
        count += 1;
        let id = m.id.clone();
        list = list.child(item(
            p,
            Item {
                key: format!("meeting-{}", m.id),
                title: m.title.clone(),
                meta: project.unwrap_or_else(|| kind_label(&m.kind).into()),
                meta_ink: None,
                time: hhmm(&m.started),
                selected: s.selected == Some(Selected::Meeting(m.id.clone())),
            },
            Some(&CALL_ICON),
            move |s| crate::show(s, id.clone()),
        ));
    }
    let detail = match &s.selected {
        Some(Selected::New) => new_meeting(s, p),
        Some(Selected::Live) => match &s.status.recording {
            Some(live) => live_detail(s, p, live),
            None => empty_state(p, "starting", &CALL_ICON, s.hex_busy.unwrap_or("Waiting for Hex…"), Some("The live transcript shows here once Hex starts recording.")),
        },
        Some(Selected::Meeting(id)) => match s.shown.as_ref().filter(|m| &m.id == id) {
            Some(m) => past_detail(s, p, m),
            None => empty_state(p, "loading", &HISTORY_ICON, "Opening…", None),
        },
        None if s.status.meetings.is_empty() && s.status.recording.is_none() => {
            empty_state(p, "no-meetings", &CALL_ICON, "No meetings yet", Some("Start recording here or in Hex. Finished Hex meetings sync in every ten minutes."))
        }
        None => empty_state(p, "meeting-detail", &HISTORY_ICON, "Select a meeting", None),
    };
    let body = if s.status.meetings.is_empty() && s.status.recording.is_none() && s.selected.is_none() {
        detail
    } else {
        split(p, "meetings-body", list_column(p, search, "meetings-scroll", list), detail)
    };
    col().key("meetings-pane").grow(1.0).shrink().min_h(0.0).child(body)
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "research" => "Research",
        "client" => "Client call",
        "internal" => "Internal",
        "personal" => "Personal",
        _ => "Meeting",
    }
}

fn speaker(label: &str) -> &str {
    match label {
        "Me" | "self" => "You",
        other => other,
    }
}

fn transcript_text(lines: &[(i64, String, String)]) -> String {
    lines.iter().map(|(ms, l, t)| format!("[{}] {}: {}", clock(*ms), speaker(l), t)).collect::<Vec<_>>().join("\n")
}

/// Consecutive lines from one speaker read as one turn, as in Hex.
fn turns(lines: &[(i64, String, String)]) -> Vec<(i64, String, String)> {
    let mut out: Vec<(i64, String, String)> = Vec::new();
    for (ms, l, t) in lines {
        match out.last_mut() {
            Some(last) if last.1 == *l && ms - last.0 < 120_000 => {
                last.2.push(' ');
                last.2.push_str(t);
            }
            _ => out.push((*ms, l.clone(), t.clone())),
        }
    }
    out
}

fn transcript_rows(p: Paint, key: &str, lines: &[(i64, String, String)], listening: bool) -> El {
    let turns = Arc::new(turns(lines));
    let n = turns.len();
    let count = n + usize::from(listening);
    let keys = turns.clone();
    col()
        .key(key.to_string())
        .gap(16.0)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            count,
            56.0,
            move |_: &Rti, i| if i == n { "listening".into() } else { format!("turn{i}-{}", keys[i].0).into() },
            move |_: &Rti, i| {
                if i == n {
                    return text("Listening…").key("listening").font(p.k.ty.small).color(p.faint());
                }
                let (ms, l, t) = &turns[i];
                turn(p, i, speaker(l), &clock(*ms), t)
            },
        )
        .virtual_rows_version((lines.len(), listening))
}

fn project_line(p: Paint, project: Option<&crate::ProjectRef>, how: &str) -> El {
    let words = match project {
        Some(pr) if how == "guessed" => format!("Project: {} (matched from the title)", pr.name),
        Some(pr) => format!("Project: {}", pr.name),
        None => "No project linked".to_string(),
    };
    row()
        .key("project-line")
        .gap(8.0)
        .center_y()
        .child(text(words).key("project").font(DESCRIPTION).color(p.muted()))
        .child(quiet_action(p, "change-project", FOLDER_ICON, Some(if project.is_some() { "Change" } else { "Pick project" }), "Pick the project for this meeting", |s, tx| {
            s.picking = true;
            crate::go(s, Pane::Research, tx);
        }))
}

fn live_detail(s: &Rti, p: Paint, live: &Live) -> El {
    let transcribing = live.status == "transcribing" || s.hex_busy == Some("Finalizing…");
    let pill = if transcribing { status_pill(p, "status", "Transcribing", Tone::Accent) } else { status_pill(p, "status", "Recording", Tone::Danger) };
    let meta = vec![
        pill,
        row().key("meta-source").gap(6.0).center_y().shrink().min_w(0.0).child(rune::icon(&CALL_ICON, 14.0).key("source-icon").color(p.k.c.icon_muted).a11y_hidden()).child(meta_text(p, &format!("Today · {} so far", clock(live.elapsed_ms)))),
    ];
    let text_all = transcript_text(&live.lines);
    let copied = s.copied.as_deref() == Some("live");
    let actions = vec![quiet_action(p, "copy-transcript", COPY_ICON, None, if copied { "Copied" } else { "Copy transcript" }, move |s, tx| {
        tx.copy(text_all.clone());
        s.copied = Some("live".into());
    })];
    let mut body = col().key("detail-body").gap(24.0).pt(4.0).pb(16.0).child(col().key("heading").gap(8.0).child(card_heading(p, &live.title)).child(project_line(p, live.project.as_ref(), &live.project_how)));
    let label = if transcribing { "Draft transcript" } else { "Live transcript" };
    let transcript = if live.lines.is_empty() {
        text("Listening for speech…").key("transcript-empty").font(DESCRIPTION).color(p.faint()).into()
    } else {
        transcript_rows(p, "turns", &live.lines, !transcribing)
    };
    body = body.child(col().key("transcript-block").gap(12.0).child(body_heading(p, "transcript-label", label)).child(transcript));
    col().key("meeting-detail").grow(1.0).shrink().child(utility_bar(meta, actions)).child(card_scroll(p, "meeting-transcript", body, !transcribing))
}

fn past_detail(s: &Rti, p: Paint, m: &crate::Shown) -> El {
    let mut when = vec![day_label(&m.started), hhmm(&m.started)];
    if let Some(d) = m.duration_min {
        when.push(format!("{d} min"));
    }
    let meta = vec![row().key("meta-source").gap(6.0).center_y().shrink().min_w(0.0).child(rune::icon(&CALL_ICON, 14.0).key("source-icon").color(p.k.c.icon_muted).a11y_hidden()).child(meta_text(p, &format!("{} · {}", kind_label(&m.kind), when.join(" · "))))];
    let text_all = transcript_text(&m.lines);
    let copied = s.copied.as_deref() == Some(m.id.as_str());
    let id = m.id.clone();
    let actions = vec![quiet_action(p, "copy-transcript", COPY_ICON, None, if copied { "Copied" } else { "Copy transcript" }, move |s, tx| {
        tx.copy(text_all.clone());
        s.copied = Some(id.clone());
    })];
    let project = match &m.project {
        Some(pr) => format!("Project: {}", pr.name),
        None => "No project linked".into(),
    };
    let body = col()
        .key("detail-body")
        .gap(24.0)
        .pt(4.0)
        .pb(16.0)
        .child(col().key("heading").gap(8.0).child(card_heading(p, &m.title)).child(text(project).key("project").font(DESCRIPTION).color(p.muted())))
        .child(col().key("transcript-block").gap(12.0).child(body_heading(p, "transcript-label", "Transcript")).child(if m.lines.is_empty() {
            text("No speech was transcribed.").font(DESCRIPTION).color(p.faint())
        } else {
            transcript_rows(p, "turns", &m.lines, false)
        }));
    col().key("meeting-detail").grow(1.0).shrink().child(utility_bar(meta, actions)).child(card_scroll(p, "meeting-transcript", body, false))
}

/// Start recording: a title (with the project's name, it links itself) and
/// the project, then Hex records.
fn new_meeting(s: &Rti, p: Paint) -> El {
    let title = TextInput::new(&s.new_title)
        .placeholder("Meeting title (optional)")
        .width(None)
        .on_edit(|s: &mut Rti| &mut s.new_title)
        .on_submit(|s: &mut Rti, _| crate::start_recording(s))
        .build(p.k)
        .key("new-title");
    let mut rows = vec![project_row(p, "new-none", "No project", "Link it later from Research", s.new_project.is_none(), |s, _| s.new_project = None)];
    for pr in &s.status.projects {
        let id = pr.id.clone();
        let hint = format!("{} · {}", pr.client, if pr.guide { "has a discussion guide" } else { "no guide" });
        rows.push(project_row(p, &format!("new-{}", pr.id), &pr.name, &hint, s.new_project.as_deref() == Some(pr.id.as_str()), move |s, _| s.new_project = Some(id.clone())));
    }
    let content = col()
        .key("new-meeting")
        .gap(SECTION_GAP)
        .pb(24.0)
        .child(col().key("heading").gap(4.0).child(card_heading(p, "New recording")).child(text("Hex records both sides of the call on this PC. RTI follows along.").font(DESCRIPTION).color(p.muted()).wrap()))
        .children(s.hex_note.as_ref().map(|e| notice_panel(p, "hex-error", "Hex didn't start recording.", e, Tone::Danger)))
        .child(col().key("title-section").gap(LABEL_GAP).child(p.section_label("Title")).child(title))
        .child(section(p, "project-section", "Project", rows))
        .child(
            row()
                .key("new-actions")
                .gap(8.0)
                .child(button(p, "start-now", "Start recording", ButtonKind::Primary, s.hex_busy.is_none(), |s, _| crate::start_recording(s)))
                .child(button(p, "cancel-new", "Cancel", ButtonKind::Secondary, true, |s, _| s.selected = None)),
        );
    card_scroll(p, "new-scroll", content, false)
}

/// One choosable project row: a check when chosen.
fn project_row(p: Paint, key: &str, name: &str, hint: &str, on: bool, press: impl Fn(&mut Rti, &mut Tx) + 'static) -> El {
    let c = &p.k.c;
    row()
        .key(key.to_string())
        .role("radio")
        .label(name)
        .checked(on)
        .px(ROW_PX)
        .py(10.0)
        .gap(12.0)
        .center_y()
        .hover(c.hover)
        .focusable(true)
        .on_press_tx(press)
        .child(col().key("words").gap(2.0).grow(1.0).shrink().min_w(0.0).child(text(name.to_string()).key("name").font(p.k.ty.ui_medium).color(p.text()).truncate()).child(text(hint.to_string()).key("hint").font(p.k.ty.small).color(p.muted()).truncate()))
        .child(el().key("check").size(16.0, 16.0).center().children(on.then(|| rune::icon(&rune_theme_opencode::icons::CHECK, 16.0).color(c.icon_base))))
}

// --- Research ------------------------------------------------------------------------

fn research_actions(s: &Rti, p: Paint) -> Vec<El> {
    match &s.status.recording {
        Some(live) => vec![row().key("elapsed-group").gap(6.0).center_y().child(pulsing_dot(p.danger())).child(text(clock(live.elapsed_ms)).key("elapsed").font(p.clock()).color(p.muted()))],
        None => Vec::new(),
    }
}

fn research_pane(s: &Rti, p: Paint) -> El {
    let Some(live) = &s.status.recording else {
        return col().key("research-empty").grow(1.0).child(empty_state(
            p,
            "no-recording",
            GUIDE_ICON,
            "No meeting is recording",
            Some("Start one from Meetings. The discussion guide fills in here as people talk."),
        ));
    };
    if s.picking || live.project.is_none() || !live.guide {
        return picker(s, p, live);
    }
    match &live.progress {
        Some(progress) => guide(p, live, progress),
        None => picker(s, p, live),
    }
}

/// Which project the call is for: projects with a guide first.
fn picker(s: &Rti, p: Paint, live: &Live) -> El {
    let (headline, hint) = match &live.project {
        Some(pr) if !live.guide && !s.picking => (
            format!("{} has no discussion guide", pr.name),
            "Add a guide.md to its project folder, or pick the project this call belongs to.".to_string(),
        ),
        _ => ("Which project is this call for?".to_string(), "RTI follows that project's discussion guide while people talk. Projects with a guide are listed first.".to_string()),
    };
    let mut rows = Vec::new();
    for pr in &s.status.projects {
        let id = pr.id.clone();
        let source = live.source_id.clone();
        let current = live.project.as_ref().is_some_and(|x| x.id == pr.id);
        let hint = if s.linking.as_deref() == Some(pr.id.as_str()) {
            "Linking…".to_string()
        } else {
            format!("{} · {}", pr.client, if pr.guide { "has a discussion guide" } else { "no guide.md" })
        };
        rows.push(project_row(p, &format!("pick-{}", pr.id), &pr.name, &hint, current, move |s, _| crate::link(s, source.clone(), id.clone())));
    }
    let projects = if rows.is_empty() {
        notice_panel(p, "no-projects", "No projects found", &format!("RTI reads projects from the work folders named in {}\\rti.json.", crate::root().display()), Tone::Neutral)
    } else {
        section(p, "projects", "Projects", rows)
    };
    let content = page("picker")
        .pb(24.0)
        .child(
            col()
                .key("heading")
                .gap(4.0)
                .child(text(headline).key("picker-title").font(p.title()).color(p.text()).wrap())
                .child(text(hint).font(DESCRIPTION).color(p.muted()).wrap())
                .child(text(format!("Recording now: {}", live.title)).key("meeting-line").font(DESCRIPTION).color(p.faint()).wrap().pt(4.0)),
        )
        .child(projects)
        .children(s.picking.then(|| row().key("picker-actions").child(button(p, "picker-cancel", "Done", ButtonKind::Secondary, true, |s, _| s.picking = false))));
    scroll_body(p.k, "picker-scroll", content)
}

fn status_tone(status: &str) -> (Tone, &'static str) {
    match status {
        "answered" => (Tone::Success, "Answered"),
        "thin" => (Tone::Warning, "Thin"),
        "asked" => (Tone::Accent, "Asked"),
        "skipped" => (Tone::Danger, "Skipped"),
        "not_recorded" => (Tone::Neutral, "Before recording"),
        "instruction" => (Tone::Neutral, "Note"),
        _ => (Tone::Neutral, "Not yet"),
    }
}

fn guide(p: Paint, live: &Live, g: &crate::Progress) -> El {
    let project = live.project.as_ref().map(|x| x.name.clone()).unwrap_or_default();
    let head = row()
        .key("guide-head")
        .gap(8.0)
        .center_y()
        .child(meta_text(p, &format!("{project} · {} in", g.elapsed)).grow(1.0).shrink())
        .child(quiet_action(p, "change-project", FOLDER_ICON, Some("Change project"), "Change project", |s, _| s.picking = true));
    let mut content = page("guide").pb(24.0).child(head);
    if let Some(text_now) = &g.current_text {
        let qid = g.current.clone().unwrap_or_default();
        content = content.child(section(
            p,
            "now",
            "Now asking",
            vec![row().key("now-row").px(ROW_PX).py(14.0).gap(10.0).items_start().child(tone_tag(p, "qid", &qid, Tone::Accent)).child(text(text_now.clone()).key("now-text").font(p.k.ty.body).color(p.text()).wrap().grow(1.0).shrink())],
        ));
    }
    if !g.go_back_to.is_empty() {
        let rows = g
            .go_back_to
            .iter()
            .filter_map(|qid| g.questions.iter().find(|q| &q.qid == qid))
            .map(|q| row().key(format!("back-{}", q.qid)).px(ROW_PX).py(10.0).gap(10.0).items_start().child(tone_tag(p, "qid", &q.qid, Tone::Warning)).child(text(q.text.clone()).font(p.k.ty.ui).color(p.text()).wrap().grow(1.0).shrink()))
            .collect();
        content = content.child(section(p, "go-back", "Go back to", rows));
    }
    for sec in &g.sections {
        let budget = sec.budget_min.map(|b| format!(" of {b}")).unwrap_or_default();
        let title = format!("{} · {:.0}{budget} min", sec.id, sec.ran_min);
        let rows: Vec<El> = g
            .questions
            .iter()
            .filter(|q| q.section == sec.id)
            .map(|q| {
                let (tone, word) = status_tone(&q.status);
                let answers = if q.answers > 0 { format!("{} answers", q.answers) } else { String::new() };
                row()
                    .key(format!("q-{}", q.qid))
                    .px(ROW_PX)
                    .py(10.0)
                    .gap(12.0)
                    .items_start()
                    .child(text(q.qid.clone()).key("qid").font(p.tabular(p.k.ty.small_medium)).color(p.faint()).w(44.0))
                    .child(text(q.text.clone()).key("text").font(p.k.ty.ui).color(if q.status == "unasked" { p.muted() } else { p.text() }).wrap().grow(1.0).shrink())
                    .child(col().key("state").gap(4.0).items_end().child(tone_tag(p, "status", word, tone)).children((!answers.is_empty()).then(|| text(answers).font(p.k.ty.small).color(p.faint()))))
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        let label = row().key("section-label").gap(8.0).center_y().child(p.section_label(&title)).children(sec.over.then(|| tone_tag(p, "over", "Over time", Tone::Warning)));
        content = content.child(col().key(format!("sec-{}", sec.id)).gap(LABEL_GAP).child(label).child(card(p, "card", rows)));
    }
    if !g.tallies.is_empty() {
        let rows = g
            .tallies
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let votes: Vec<String> = t.votes.iter().map(|(o, n)| format!("{n} chose {o}")).collect();
                row().key(format!("tally{i}")).px(ROW_PX).py(10.0).gap(12.0).child(text(t.at.clone()).font(p.tabular(p.meta())).color(p.faint())).child(text(format!("{} · {}", t.qid.clone().unwrap_or_default(), votes.join(", "))).font(p.k.ty.ui).color(p.text()).wrap().grow(1.0).shrink())
            })
            .collect();
        content = content.child(section(p, "tallies", "Show of hands", rows));
    }
    if !g.frequent_terms.is_empty() {
        let tags = row().key("terms").gap(6.0).flex_wrap().children(g.frequent_terms.iter().enumerate().map(|(i, (t, n))| tone_tag(p, &format!("term{i}"), &format!("{t} {n}"), Tone::Neutral)));
        content = content.child(col().key("said-most").gap(LABEL_GAP).child(p.section_label("Said most")).child(tags));
    }
    scroll_body(p.k, "guide-scroll", content)
}

// --- Scenes (headless screenshots: `rti-app --snap out.png --scene NAME`) -----------

fn fixture(s: &mut Rti) {
    let json = include_str!("../fixtures/status.json");
    s.status = serde_json::from_str(json).expect("fixture status");
    s.sync_line = "0 created, 0 updated, 3 unchanged, 1 still recording (imports when Hex finishes it)".into();
}

fn scene_meetings(s: &mut Rti) {
    fixture(s);
    s.pane = Pane::Meetings;
    s.selected = Some(Selected::Live);
}

fn scene_past(s: &mut Rti) {
    fixture(s);
    s.pane = Pane::Meetings;
    let row = s.status.meetings[0].clone();
    s.selected = Some(Selected::Meeting(row.id.clone()));
    let lines = s.status.recording.as_ref().map(|l| l.lines.clone()).unwrap_or_default();
    s.shown = Some(crate::Shown { id: row.id, title: row.title, started: row.started, kind: row.kind, duration_min: row.duration_min, project: row.project, lines });
    s.status.recording = None;
}

fn scene_new(s: &mut Rti) {
    fixture(s);
    s.status.recording = None;
    s.pane = Pane::Meetings;
    s.selected = Some(Selected::New);
    s.new_project = Some("oat-drink-ua".into());
}

fn scene_research(s: &mut Rti) {
    fixture(s);
    s.pane = Pane::Research;
}

fn scene_no_guide(s: &mut Rti) {
    fixture(s);
    s.pane = Pane::Research;
    if let Some(live) = s.status.recording.as_mut() {
        live.project = None;
        live.project_how = "none".into();
        live.guide = false;
        live.progress = None;
        live.title = "Test Meeting".into();
    }
}

fn scene_ask(s: &mut Rti) {
    fixture(s);
    s.pane = Pane::Ask;
    s.question = rune::TextEdit::new("how many cities in the oat drink study");
    s.asked = "how many cities in the oat drink study".into();
    s.answer = Some(crate::Answer { answer: "2 (Shanghai, Chengdu)".into(), kind: "fact".into(), project: Some("oat-drink-ua".into()), sources: vec!["oat-drink-ua: 00-status.md".into()] });
    s.answer_ms = 41;
}

pub static SCENES: &[(&str, fn(&mut Rti))] = &[
    ("meetings", scene_meetings),
    ("past", scene_past),
    ("new", scene_new),
    ("research", scene_research),
    ("no-guide", scene_no_guide),
    ("ask", scene_ask),
];
