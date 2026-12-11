//! Hex's look, so RTI's window reads as Hex's: the same kit and tokens
//! (`rune-theme-opencode`), measurements, sidebar, pane header, list and
//! detail, status pill, buttons and transcript turns.
//!
//! Adapted from Hex 3.7.0 (`src/rune_ui/controls.rs`, `lists.rs`,
//! `list_detail.rs`, `sidebar.rs`, `meetings/detail.rs`),
//! https://github.com/anomalyco/hex, MIT License, Copyright (c) 2026
//! Christopher Langton. See THIRD_PARTY_NOTICES.md.

use rune::{Align, Color, El, Icon, LoopSpec, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, ScrollBar};

use crate::Rti;

/// Row descriptions and secondary copy.
pub const DESCRIPTION: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
/// A document's title where it leads its own column: a meeting's name.
pub const HEADLINE: TextStyle = TextStyle::new(22.0, 600.0).lh(28.0).tracking(-0.3);

/// Hex's measurements (`controls::METRICS`).
pub const GUTTER: f32 = 32.0;
pub const ROW_PX: f32 = 16.0;
pub const EDGE: f32 = GUTTER - ROW_PX;
pub const SECTION_GAP: f32 = 24.0;
pub const LABEL_GAP: f32 = 8.0;
pub const HEADER_H: f32 = 52.0;
pub const NAV_ROW_H: f32 = 28.0;
pub const NAV_ROW_GAP: f32 = 4.0;
pub const ITEM_H: f32 = 52.0;
pub const ICON: f32 = 16.0;
pub const ICON_LEAD: f32 = 28.0;
pub const LIST_W: f32 = 320.0;
pub const COPY_W: f32 = 280.0;
pub const SIDEBAR_W: f32 = 220.0;
pub const SIDEBAR_TOP: f32 = 20.0;
/// From the rule under the header to the search field and the detail's title.
pub const BODY_TOP: f32 = 16.0;
const ROW_X: f32 = 10.0;
const LIST_FADE: (f32, f32) = (18.0, 28.0);
pub const PILL_H: f32 = 20.0;
const PILL_DOT: f32 = 5.5;
pub const FOOTER_LINE: f32 = 20.0;

pub static MEETINGS_ICON: Icon = Icon { name: "rti-meetings", view: 24.0, body: include_str!("../assets/icons/meetings.svg") };
pub static HISTORY_ICON: Icon = Icon { name: "rti-history", view: 24.0, body: include_str!("../assets/icons/history.svg") };
pub static CALL_ICON: Icon = Icon { name: "rti-call", view: 16.0, body: include_str!("../assets/icons/call.svg") };
pub static SEARCH_ICON: &Icon = &rune_theme_opencode::icons::MAGNIFYING_GLASS;
pub static COPY_ICON: &Icon = &rune_theme_opencode::icons::OUTLINE_COPY;
pub static GUIDE_ICON: &Icon = &rune_theme_opencode::icons::CHECKLIST;
pub static ASK_ICON: &Icon = &rune_theme_opencode::icons::COMMENT;
pub static FOLDER_ICON: &Icon = &rune_theme_opencode::icons::FOLDER;

/// Everything a control needs to paint itself.
#[derive(Clone, Copy)]
pub struct Paint {
    pub k: &'static Kit,
    pub hair: f32,
}

impl Paint {
    pub fn new(dark: bool, scale: f32) -> Self {
        Self { k: rune_theme_opencode::kit(dark), hair: 1.0 / scale }
    }
    pub fn title(self) -> TextStyle {
        self.k.ty.body_medium
    }
    pub fn label(self) -> TextStyle {
        self.k.ty.ui_medium.lh(16.0)
    }
    pub fn meta(self) -> TextStyle {
        self.k.ty.small
    }
    pub fn clock(self) -> TextStyle {
        self.tabular(self.k.ty.ui_medium)
    }
    pub fn tabular(self, style: TextStyle) -> TextStyle {
        style.features("'tnum' 1")
    }
    pub fn text(self) -> Color {
        self.k.c.text_base
    }
    pub fn muted(self) -> Color {
        self.k.c.text_muted
    }
    pub fn faint(self) -> Color {
        self.k.c.text_faint
    }
    pub fn danger(self) -> Color {
        self.k.c.danger.fg
    }
    pub fn section_label(self, title: &str) -> El {
        text(title).key("header").role("heading").level(2).font(self.label()).color(self.k.c.text_muted)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

impl Tone {
    fn colors(self, p: Paint) -> (Color, Color, Color) {
        let c = &p.k.c;
        let state = match self {
            Self::Neutral => return (c.layer_02, c.border_base, c.text_muted),
            Self::Accent => &c.info,
            Self::Success => &c.success,
            Self::Warning => &c.warning,
            Self::Danger => &c.danger,
        };
        (state.bg, state.border, state.fg)
    }
}

/// A soft status pill: a capsule washed in the tone's ink, a dot, the label.
pub fn status_pill(p: Paint, key: &str, label: &str, tone: Tone) -> El {
    let (_, _, ink) = tone.colors(p);
    let wash = if p.k.dark { 0.16 } else { 0.12 };
    let mut font = p.k.ty.small_medium.lh(12.0);
    font.size = 11.5;
    row()
        .key(key)
        .role("status")
        .label(label)
        .h(PILL_H)
        .px(8.0)
        .gap(5.0)
        .center_y()
        .radius(999.0)
        .fill(ink.alpha(wash))
        .child(el().key("dot").size(PILL_DOT, PILL_DOT).radius(PILL_DOT / 2.0).fill(ink).a11y_hidden())
        .child(text(label).key("label").font(font).color(ink))
}

/// A small tinted label naming a kind (a question's state), never pressable.
pub fn tone_tag(p: Paint, key: &str, label: &str, tone: Tone) -> El {
    let (fill, border, ink) = tone.colors(p);
    row()
        .key(key)
        .role("status")
        .label(label)
        .h(18.0)
        .px(6.0)
        .center()
        .radius(p.k.radius.xs)
        .fill(fill)
        .border(0.5, border)
        .child(text(label).key("label").font(p.k.ty.small_medium.lh(12.0)).color(ink))
}

/// An error or warning title and its detail, as a tinted panel.
pub fn notice_panel(p: Paint, key: &str, title: &str, detail: &str, tone: Tone) -> El {
    let (fill, border, ink) = tone.colors(p);
    col()
        .key(key)
        .px(12.0)
        .py(8.0)
        .gap(2.0)
        .radius(p.k.radius.md)
        .fill(fill)
        .border(0.5, border)
        .child(text(title).key("title").font(p.k.ty.ui_medium).color(ink).wrap())
        .child(text(detail).key("detail").font(DESCRIPTION).color(p.muted()).wrap())
}

pub fn status_dot(color: Color) -> El {
    el().key("dot").size(8.0, 8.0).radius(4.0).fill(color).a11y_hidden()
}

const PULSE: LoopSpec = LoopSpec::opacity(2.0, 0.0, 1.0, 0.45);

/// A dot for something live: recording.
pub fn pulsing_dot(color: Color) -> El {
    status_dot(color).looping(PULSE)
}

#[derive(Clone, Copy)]
pub enum ButtonKind {
    Primary,
    Secondary,
}

/// A push button at Hex's size: 28 pt, tight padding.
pub fn button(p: Paint, key: &str, label: &str, kind: ButtonKind, enabled: bool, press: impl Fn(&mut Rti, &mut Tx) + 'static) -> El {
    let variant = match kind {
        ButtonKind::Primary => ButtonVariant::Contrast,
        ButtonKind::Secondary => ButtonVariant::Neutral,
    };
    Button::new(label)
        .variant(variant)
        .disabled(!enabled)
        .on_press_tx(press)
        .control_size(ControlSize::Large)
        .build(p.k)
        .px(11.0)
        .radius(p.k.radius.md)
        .key(key)
}

/// A quiet icon action: a ghost button, muted at rest.
pub fn quiet_action(p: Paint, key: &str, glyph: &'static Icon, label: Option<&str>, name: &str, press: impl Fn(&mut Rti, &mut Tx) + 'static) -> El {
    const QUIET_H: f32 = 24.0;
    let hovered = p.text();
    let glyph_ink = p.k.c.icon_muted;
    let glyph_size = if label.is_some() { 14.0 } else { ICON };
    let shown = label.map(str::to_owned);
    let mut b = Button::new(name)
        .variant(ButtonVariant::GhostMuted)
        .label_with(move |font, ink| {
            row()
                .gap(6.0)
                .center_y()
                .child(icon(glyph, glyph_size).key("icon").color(glyph_ink).group_color(hovered))
                .children(shown.map(|label| text(label).key("label").font(font).color(ink).group_color(hovered)))
        })
        .on_press_tx(press);
    if label != Some(name) {
        b = b.help(name);
    }
    let b = b.build(p.k).h(QUIET_H).radius(p.k.radius.sm).description("").hover_group().key(key);
    if label.is_some() { b.px(8.0) } else { b.px(0.0).w(QUIET_H) }
}


/// A raised card of rows with hairline separators between them.
pub fn card(p: Paint, key: &str, rows: Vec<El>) -> El {
    let mut surface = col().key(key).fill(p.k.c.bg_base).radius(p.k.radius.lg);
    for shadow in &p.k.elevation.raised {
        surface = surface.box_shadow(*shadow);
    }
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            surface = surface.child(el().key(format!("sep{i}")).h(p.hair).ml(ROW_PX).mr(ROW_PX).fill(p.k.c.border_muted).a11y_hidden());
        }
        surface = surface.child(r);
    }
    surface
}

/// A titled card of rows.
pub fn section(p: Paint, key: &str, title: &str, rows: Vec<El>) -> El {
    col().key(key).gap(LABEL_GAP).child(p.section_label(title)).child(card(p, "card", rows))
}

/// A settings page's column of sections, on the page's edge.
pub fn page(key: &str) -> El {
    col().key(key).px(EDGE).gap(SECTION_GAP)
}

// --- Sidebar and pane header -------------------------------------------------

/// The title bar of the content panel: title, a switch beside it, actions
/// on the right.
pub fn pane_header(p: Paint, title: &str, actions: Vec<El>) -> El {
    row()
        .key("pane-header")
        .h(HEADER_H)
        .px(EDGE)
        .gap(8.0)
        .center_y()
        .child(text(title).key("pane-title").role("heading").level(1).font(p.title()).color(p.text()).shrink().truncate())
        .child(el().key("header-spacer").grow(1.0))
        .children(actions)
}

pub fn pane_header_rule(p: Paint) -> El {
    el().key("header-rule").h(p.hair).fill(p.k.c.border_weak).a11y_hidden()
}

/// One sidebar row: icon and label, the selected one on a layer fill.
pub fn nav_item(p: Paint, key: &str, label: &str, glyph: &'static Icon, on: bool, select: impl Fn(&mut Rti, &mut Tx) + 'static) -> El {
    let c = &p.k.c;
    let select = std::rc::Rc::new(select);
    let on_down = select.clone();
    let mut item = row()
        .key(key)
        .role("listitem")
        .label(label)
        .h(NAV_ROW_H)
        .px(6.0)
        .gap(8.0)
        .center_y()
        .radius(p.k.radius.sm)
        .press(c.pressed)
        .on_drag(move |s: &mut Rti, d: &mut rune::Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Down {
                on_down(s, tx);
            }
        })
        .on_press_tx(move |s: &mut Rti, tx: &mut Tx| select(s, tx))
        .child(el().key("hover").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(p.k.radius.sm).fill(c.hover).group_opacity(0.0, 1.0).a11y_hidden())
        .child(icon(glyph, 16.0).key("icon").color(if on { c.icon_base } else { c.icon_muted }).a11y_hidden())
        .child(text(label).key("label").font(p.k.ty.ui).color(if on { c.text_base } else { c.text_muted }).truncate().a11y_hidden());
    if on {
        item = item.fill(c.layer_02);
    }
    col()
        .key(format!("{key}-slot"))
        .role("none")
        .pt(NAV_ROW_GAP / 2.0)
        .pb(NAV_ROW_GAP / 2.0)
        .hover_group()
        .child(item.focusable(true).focus_selected(on))
}

/// A faint footer line of the sidebar, optionally pressable.
pub fn footer_line(p: Paint, key: &str, words: &str, color: Color) -> El {
    row()
        .key(key)
        .h(FOOTER_LINE)
        .px(6.0)
        .center_y()
        .self_start()
        .radius(p.k.radius.sm)
        .child(text(words).key("label").font(p.k.ty.small).color(color).truncate())
}

pub fn footer_link(p: Paint, key: &str, words: &str, press: impl Fn(&mut Rti, &mut Tx) + 'static) -> El {
    let c = &p.k.c;
    footer_line(p, key, words, c.text_muted)
        .role("button")
        .label(words)
        .hover(c.hover)
        .press(c.pressed)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.border_focus)
        .on_press_tx(press)
}

// --- List and detail -----------------------------------------------------------

/// The pane's body under the header rule: list, hairline, detail.
pub fn split(p: Paint, key: &str, list: El, detail: El) -> El {
    col().key(key).grow(1.0).shrink().min_h(0.0).child(
        row()
            .key("split")
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .child(list)
            .child(el().key("split-rule").fill(p.k.c.border_weak).w(p.hair).h_full().a11y_hidden())
            .child(col().key("detail-card").grow(1.0).shrink().min_w(0.0).pl(GUTTER).pr(EDGE).pt(BODY_TOP).clip_soft(0.0).child(detail)),
    )
}

/// The search field over the scrolling list.
pub fn list_column(p: Paint, search: El, scroll_key: &str, list: El) -> El {
    col()
        .key("list-column")
        .w(LIST_W + EDGE)
        .h_full()
        .child(col().key("search-row").px(EDGE).pt(BODY_TOP).child(search))
        .child(faded_body(p.k, scroll_key, list.role("list").focus_group().focus_follows().px(EDGE), LIST_FADE, false))
}

/// A group heading inside a list (a day).
pub fn group(p: Paint, key: &str, label: &str, first: bool) -> El {
    text(label)
        .key(key)
        .role("heading")
        .level(3)
        .font(p.k.ty.small_medium)
        .color(p.faint())
        .px(ROW_X)
        .pt(if first { 0.0 } else { 16.0 })
        .pb(6.0)
}

pub struct Item {
    pub key: String,
    pub title: String,
    pub meta: String,
    pub meta_ink: Option<Color>,
    pub time: String,
    pub selected: bool,
}

/// One selectable list row: an icon, the title over its meta line, the time.
pub fn item(p: Paint, item: Item, leading: Option<&'static Icon>, select: impl Fn(&mut Rti) + 'static) -> El {
    let c = &p.k.c;
    let time = text(item.time).key("time").font(p.tabular(p.meta())).color(p.faint()).align(Align::End).a11y_hidden();
    let words = col()
        .key("words")
        .gap(2.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            row()
                .key("top")
                .gap(12.0)
                .center_y()
                .child(text(item.title.clone()).key("title").font(p.k.ty.ui_medium).color(p.text()).grow(1.0).shrink().truncate().a11y_hidden())
                .child(time),
        )
        .children((!item.meta.is_empty()).then(|| text(item.meta).key("meta").font(p.k.ty.small).color(item.meta_ink.unwrap_or(p.muted())).truncate().a11y_hidden()));
    let mut r = row()
        .key(item.key)
        .role("listitem")
        .label(item.title)
        .min_h(ITEM_H)
        .px(ROW_X)
        .py(8.0)
        .gap(ICON_LEAD - ICON)
        .items_start()
        .radius(p.k.radius.md)
        .hover(c.hover)
        .hover_group()
        .children(leading.map(|glyph| {
            el().key("leading").w(ICON).h(p.k.ty.ui_medium.line_px()).center().child(icon(glyph, ICON).key("leading-icon").color(c.icon_faint)).a11y_hidden()
        }))
        .child(words);
    if item.selected {
        r = r.fill(c.layer_02);
    }
    let selected = item.selected;
    let select = std::rc::Rc::new(select);
    let on_down = select.clone();
    r.on_drag(move |s: &mut Rti, d: &mut rune::Drag, tx: &mut Tx| {
        if d.phase == rune::Phase::Down {
            tx.instant();
            on_down(s);
        }
    })
    .on_press_tx(move |s: &mut Rti, tx: &mut Tx| {
        if !selected {
            tx.instant();
            select(s);
        }
    })
    .focusable(true)
    .focus_selected(selected)
}

/// A detail's bar: what the item is on the left, quiet actions on the right.
pub fn utility_bar(meta: Vec<El>, actions: Vec<El>) -> El {
    row()
        .key("detail-bar")
        .min_h(28.0)
        .gap(12.0)
        .center_y()
        .child(row().key("meta").min_h(PILL_H).gap(8.0).center_y().children(meta).grow(1.0).shrink().min_w(0.0))
        .child(row().key("actions").gap(2.0).mr(-4.0).center_y().children(actions))
}

pub fn meta_text(p: Paint, meta: &str) -> El {
    text(meta).key("meta-line").font(DESCRIPTION).color(p.muted()).truncate()
}

pub fn card_heading(p: Paint, title: &str) -> El {
    text(title).key("detail-title").role("heading").level(2).font(HEADLINE).color(p.text()).wrap()
}

/// A section of a detail's body (Transcript): a muted label.
pub fn body_heading(p: Paint, key: &str, label: &str) -> El {
    text(label).key(key).role("heading").level(3).font(p.label()).color(p.muted())
}

/// The detail's scrolling body, the bar down the panel's right edge.
pub fn card_scroll(p: Paint, key: &str, content: El, stick_bottom: bool) -> El {
    faded_body(p.k, key, content.pl(GUTTER).pr(EDGE), LIST_FADE, stick_bottom).ml(-GUTTER).mr(-EDGE)
}

/// A scrolling body whose edges fade out.
pub fn faded_body(k: &Kit, key: &str, content: El, (top, bottom): (f32, f32), stick_bottom: bool) -> El {
    let viewport = col()
        .key(key)
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .clip_fade(0.0, top, 0.0, bottom)
        .scroll(ScrollSpec { stick_bottom })
        .child(col().key("inset").pt(top).pb(bottom).child(content));
    let style = rune_kit::ScrollBarStyle::scroll_view(k).thumb(k.c.text_faint).thumb_hover(k.c.text_muted).width(4.0).hover_width(6.0).track_offset(top, 0.0);
    viewport.scroll_bar_styled(style).grow(1.0).shrink().min_h(0.0)
}

/// A page's scroll body under the pane header.
pub fn scroll_body(k: &Kit, key: &str, content: El) -> El {
    faded_body(k, key, content, (BODY_TOP, 24.0), false)
}

/// A quiet empty state: an icon, a short title, at most one line.
pub fn empty_state(p: Paint, key: &str, glyph: &'static Icon, title: &str, hint: Option<&str>) -> El {
    col()
        .key(key)
        .grow(1.0)
        .shrink()
        .center()
        .gap(6.0)
        .pb(40.0)
        .child(el().key("badge").size(40.0, 40.0).mb(6.0).radius(p.k.radius.lg).fill(p.k.c.layer_01).center().child(icon(glyph, 20.0).key("icon").color(p.k.c.icon_faint)).a11y_hidden())
        .child(text(title).key("title").font(p.k.ty.ui_medium).color(p.text()))
        .children(hint.map(|hint| text(hint).key("hint").font(DESCRIPTION).color(p.muted()).align(Align::Center).wrap().w(COPY_W)))
}

/// One transcript turn: speaker and time over the words.
pub fn turn(p: Paint, index: usize, speaker: &str, clock: &str, words: &str) -> El {
    col()
        .key(format!("turn{index}"))
        .gap(2.0)
        .child(
            row()
                .key("speaker")
                .gap(8.0)
                .child(text(speaker.to_string()).key("name").font(p.k.ty.small_medium).color(p.muted()))
                .child(text(clock.to_string()).key("clock").font(p.tabular(p.meta())).color(p.faint())),
        )
        .child(text(words.to_string()).key("text").font(p.k.ty.body).color(p.text()).wrap())
}
