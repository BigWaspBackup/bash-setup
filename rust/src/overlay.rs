//! Status panel drawn on top of the RuneLite window a script is running on.
//!
//! The panel is a normal BASH window. It is owned by the client so it stays
//! above that window and hides when the client is minimized. It is not a child
//! of the client, so it is not parented in and the game still receives clicks
//! everywhere the panel does not cover.

use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{
    text::LayoutJob, Align, Align2, Button, Color32, CursorIcon, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, TextFormat, Vec2,
};

use crate::ui::{self, Theme};

pub const DEFAULT_X: i32 = 16;
pub const DEFAULT_Y: i32 = 48;
pub const DEMO_SCRIPT: &str = "AIO Mining";
pub const DEMO_STATUS: &str = "Mining";
/// 1h 12m 05s, so the preview clock is already in the hours form and still ticks.
pub const DEMO_BASE_SECS: u64 = 3600 + 12 * 60 + 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Card,
    Bar,
    /// One line along the top of the client.
    Slim,
}

impl Style {
    pub fn from_saved(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "slim" => Self::Slim,
            "bar" => Self::Bar,
            _ => Self::Card,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Bar => "bar",
            Self::Slim => "slim",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Card => "Card",
            Self::Bar => "Bar",
            Self::Slim => "Slim Bar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Running,
    Paused,
    Stopping,
    Stopped,
    Activity,
}

impl Tone {
    fn color(self) -> Color32 {
        match self {
            Self::Running => Color32::from_rgb(126, 196, 132),
            Self::Paused => Color32::from_rgb(230, 176, 72),
            Self::Stopping | Self::Stopped => Color32::from_rgb(168, 168, 176),
            Self::Activity => Color32::from_rgb(232, 196, 96),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayCommand {
    None,
    Pause,
    Start,
    Stop,
    ToggleInput,
    Hide,
    Show,
    Close,
    Settings,
    Style(Style),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feedback {
    pub command: OverlayCommand,
    pub drag: (f32, f32),
    pub drag_done: bool,
    /// The pointer is held on a drag handle this frame.
    pub dragging: bool,
    /// Screen position the overlay was moved to while dragging, in physical pixels.
    pub screen: Option<(i32, i32)>,
    /// The pointer is held on the resize corner this frame.
    pub resizing: bool,
    /// Panel size while the corner is held, in points. Already limited to the content and the screen.
    pub size: Option<[f32; 2]>,
    pub resize_done: bool,
}

impl Default for Feedback {
    fn default() -> Self {
        Self {
            command: OverlayCommand::None,
            drag: (0.0, 0.0),
            drag_done: false,
            dragging: false,
            screen: None,
            resizing: false,
            size: None,
            resize_done: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Model {
    pub account: String,
    pub script: String,
    pub status: String,
    pub tone: Tone,
    pub runtime: String,
    pub stats: Vec<(String, String)>,
    pub start_enabled: bool,
    pub pause_enabled: bool,
    pub stop_enabled: bool,
    pub stop_label: &'static str,
    /// Show the live block-input button. Off when remote input itself is off.
    pub input_toggle: bool,
    /// The player's choice. Pause and stop still allow real input until the script runs again.
    pub input_blocked: bool,
    pub collapsed: bool,
    pub demo: bool,
    pub style: Style,
    /// 0 is solid. Capped at 80 so the panel stays readable.
    pub transparency: u8,
    /// Panel size in points. The launcher picks the saved size, or the automatic one.
    pub size: [f32; 2],
    /// Row keys the player turned off in Overlay settings. Empty shows everything.
    pub hidden: Vec<String>,
}

pub enum ClientPlace {
    Missing,
    Minimized,
    Open(ClientRect),
}

#[derive(Clone, Copy)]
pub struct ClientRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// A script line the launcher should keep out of the output log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BashLine {
    /// Ordinary script output.
    Keep,
    /// A BASH directive with nothing to show.
    Drop,
    Status(String),
    Stat { label: String, value: String },
    /// Drop one reported row. `*` drops every row.
    Clear(String),
}

pub const MAX_TRANSPARENCY: u8 = 80;
pub const MIN_W: f32 = 320.0;
pub const MIN_H: f32 = 72.0;
pub const MAX_W: f32 = 1400.0;
pub const MAX_H: f32 = 900.0;
/// Where the collapsed Bar leaves its Show button, under the client title bar.
pub const SHOW_X: i32 = 16;
pub const SHOW_Y: i32 = 40;
pub const SETTINGS_W: f32 = 360.0;
pub const SETTINGS_H: f32 = 360.0;
/// Slim Bar height in points. About 40 pixels on a 1.5x display.
pub const SLIM_H: f32 = 28.0;
/// Normal Bar is the same top strip, twice as tall.
pub const BAR_H: f32 = SLIM_H * 2.0;

pub fn demo_stats() -> Vec<(String, String)> {
    let level = 74;
    let start = xp_for_level(level);
    let end = xp_for_level(level + 1);
    let xp = start + ((end - start) as f64 * 0.42) as u64;
    vec![
        ("Revision".to_string(), "35".to_string()),
        ("XP/H".to_string(), "48.2k".to_string()),
        ("XP".to_string(), format_commas(xp)),
        ("Level".to_string(), level.to_string()),
        ("Break".to_string(), "18m".to_string()),
        ("Sleep".to_string(), "2h 04m".to_string()),
        ("Farm".to_string(), "1h 06m".to_string()),
        ("Birdhouse".to_string(), "42m".to_string()),
        ("Marks of grace".to_string(), "14".to_string()),
        ("Marks/H".to_string(), "22".to_string()),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelView {
    pub level: u32,
    pub next: u32,
    pub fraction: f32,
    pub ttl: String,
}

/// Total XP required to reach `level`. Level 1 is 0. Level 99 is 13,034,431.
pub fn xp_for_level(level: u32) -> u64 {
    if level <= 1 {
        return 0;
    }
    let mut points = 0.0_f64;
    for step in 1..level {
        points += (step as f64 + 300.0 * 2.0_f64.powf(step as f64 / 7.0)).floor();
    }
    (points / 4.0).floor() as u64
}

pub fn parse_amount(text: &str) -> Option<f64> {
    let cleaned: String = text.chars().filter(|ch| *ch != ',' && !ch.is_whitespace()).collect();
    let (number, multiplier) = if cleaned.ends_with(['k', 'K']) {
        (&cleaned[..cleaned.len() - 1], 1_000.0)
    } else if cleaned.ends_with(['m', 'M']) {
        (&cleaned[..cleaned.len() - 1], 1_000_000.0)
    } else {
        (cleaned.as_str(), 1.0)
    };
    let value: f64 = number.parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some(value * multiplier)
}

pub fn level_view(stats: &[(String, String)]) -> LevelView {
    let xp = stat_value(stats, "XP").and_then(|value| parse_amount(value));
    let reported = stat_value(stats, "Level").and_then(|value| value.parse::<u32>().ok());
    let level = reported
        .filter(|level| (1..=99).contains(level))
        .or_else(|| xp.map(|xp| level_for_xp(xp as u64)))
        .unwrap_or(0);
    if level == 0 {
        return LevelView {
            level: 0,
            next: 0,
            fraction: 0.0,
            ttl: "Time to level —".to_string(),
        };
    }
    if level >= 99 {
        return LevelView {
            level: 99,
            next: 99,
            fraction: 1.0,
            ttl: "Max level".to_string(),
        };
    }
    let start = xp_for_level(level);
    let end = xp_for_level(level + 1);
    let span = end.saturating_sub(start).max(1);
    let into = xp.map(|xp| (xp as u64).saturating_sub(start).min(span)).unwrap_or(0);
    let fraction = into as f32 / span as f32;
    let rate = stat_value(stats, "XP/H").and_then(|value| parse_amount(value)).unwrap_or(0.0);
    let ttl = if rate > 0.0 {
        let remaining = span.saturating_sub(into) as f64;
        let secs = (remaining / rate * 3600.0).round() as u64;
        format_ttl(secs, level + 1)
    } else {
        format!("Time to level {} —", level + 1)
    };
    LevelView {
        level,
        next: level + 1,
        fraction,
        ttl,
    }
}

fn stat_value<'a>(stats: &'a [(String, String)], label: &str) -> Option<&'a str> {
    stats
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(label))
        .map(|(_, value)| value.as_str())
}

fn level_for_xp(xp: u64) -> u32 {
    let mut level = 1;
    while level < 99 && xp_for_level(level + 1) <= xp {
        level += 1;
    }
    level
}

fn format_commas(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn format_ttl(secs: u64, next: u32) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours}h {minutes:02}m to level {next}")
    } else if minutes > 0 {
        format!("{minutes}m to level {next}")
    } else {
        format!("{secs}s to level {next}")
    }
}

pub fn format_runtime(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}

/// Read one script line. `#BASH status` and `#BASH stat` never go into the log.
pub fn read_bash_line(line: &str) -> BashLine {
    let trimmed = line.trim();
    if let Some(body) = directive_body(trimmed, "status") {
        return if body.is_empty() {
            BashLine::Drop
        } else {
            BashLine::Status(body.to_string())
        };
    }
    if let Some(body) = directive_body(trimmed, "stat") {
        let Some((label, value)) = body.split_once(char::is_whitespace) else {
            return BashLine::Drop;
        };
        let label = label.trim();
        let value = value.trim();
        if label.is_empty() || value.is_empty() {
            return BashLine::Drop;
        }
        return BashLine::Stat {
            label: label.to_string(),
            value: value.to_string(),
        };
    }
    if let Some(body) = directive_body(trimmed, "clear") {
        let label = body.trim();
        return if label.is_empty() {
            BashLine::Drop
        } else {
            BashLine::Clear(label.to_string())
        };
    }
    BashLine::Keep
}

pub fn upsert_stat(stats: &mut Vec<(String, String)>, label: &str, value: &str) {
    let label: String = label.chars().take(32).collect();
    let value: String = value.chars().take(48).collect();
    if label.is_empty() || value.is_empty() {
        return;
    }
    if let Some(slot) = stats.iter_mut().find(|(name, _)| name.eq_ignore_ascii_case(&label)) {
        slot.1 = value;
        return;
    }
    if stats.len() >= 24 {
        stats.remove(0);
    }
    stats.push((label, value));
}

pub fn remove_stat(stats: &mut Vec<(String, String)>, label: &str) {
    if label == "*" {
        stats.clear();
        return;
    }
    stats.retain(|(name, _)| !name.eq_ignore_ascii_case(label));
}

/// Rows the overlay draws itself. Everything else is a script row.
pub fn reserved_stat(label: &str) -> bool {
    matches!(label.to_ascii_lowercase().as_str(), "xp/h" | "xp" | "level" | "revision")
}

/// True when the player turned this row off in Overlay settings.
pub fn row_hidden(hidden: &[String], key: &str) -> bool {
    hidden.iter().any(|item| item.eq_ignore_ascii_case(key))
}

fn shown(model: &Model, key: &str) -> bool {
    !row_hidden(&model.hidden, key)
}

/// Script rows that get their own checkbox. Built-in rows are listed separately.
pub fn extra_setting_rows(stats: &[(String, String)]) -> Vec<(String, String)> {
    stats
        .iter()
        .filter(|(label, _)| !builtin_stat(label))
        .map(|(label, _)| (label.clone(), row_label(label)))
        .collect()
}

fn builtin_stat(label: &str) -> bool {
    matches!(
        label.to_ascii_lowercase().as_str(),
        "xp/h" | "xp" | "level" | "revision" | "break" | "sleep" | "farm" | "birdhouse"
    )
}

pub fn panel_size(style: Style, collapsed: bool, stats: &[(String, String)]) -> [f32; 2] {
    if collapsed {
        return if matches!(style, Style::Bar | Style::Slim) {
            [84.0, 36.0]
        } else {
            [280.0, 36.0]
        };
    }
    match style {
        Style::Card => [340.0, content_height(style, stats, 340.0)],
        Style::Bar => [820.0, content_height(style, stats, 820.0)],
        Style::Slim => [820.0, SLIM_H],
    }
}

fn content_height(style: Style, stats: &[(String, String)], width: f32) -> f32 {
    if style == Style::Slim {
        return SLIM_H;
    }
    let _ = width;
    let extras = stats.iter().filter(|(label, _)| !reserved_stat(label)).count().min(24) as f32;
    let has_level = level_view(stats).level > 0;
    match style {
        Style::Card => 168.0 + if has_level { 26.0 } else { 0.0 } + extras * 22.0,
        Style::Bar => BAR_H,
        Style::Slim => SLIM_H,
    }
}

/// Fixed height of a top strip. Card is sized by its rows instead.
pub fn banner_height(style: Style) -> Option<f32> {
    match style {
        Style::Slim => Some(SLIM_H),
        Style::Bar => Some(BAR_H),
        Style::Card => None,
    }
}

/// Width of the bar header. The name and the buttons do not wrap, so anything narrower clips them.
fn bar_min_width() -> f32 {
    let button = 26.0;
    let hide = button * 1.7;
    let overlay = button * 2.6;
    let stop = button * 2.3;
    let pause = button * 2.4;
    let name = 110.0;
    let gaps = 8.0 * 4.0;
    let margin = 20.0;
    hide + overlay + stop + pause + name + gaps + margin
}

/// Smallest size that still shows the rows, the side buttons, and the resize corner.
pub fn min_size(style: Style, stats: &[(String, String)], width: f32) -> [f32; 2] {
    let auto = panel_size(style, false, stats);
    let min_w = match style {
        Style::Card => auto[0].max(MIN_W),
        Style::Bar => bar_min_width().max(MIN_W),
        Style::Slim => slim_min_width(),
    };
    let min_h = banner_height(style).unwrap_or_else(|| content_height(style, stats, width).max(MIN_H));
    [min_w, min_h]
}

fn slim_min_width() -> f32 {
    360.0
}

/// Largest size that keeps the resize corner on the client, or on the screen when the overlay is free.
pub fn size_ceiling(client: Option<ClientRect>, pixels_per_point: f32) -> [f32; 2] {
    let scale = pixels_per_point.max(1.0);
    let (w_px, h_px) = if let Some(client) = client {
        (
            client.right.saturating_sub(client.left).max(1) as f32,
            client.bottom.saturating_sub(client.top).max(1) as f32,
        )
    } else if let Some((_, _, width, height)) = virtual_screen() {
        (width.max(1) as f32, height.max(1) as f32)
    } else {
        return [MAX_W, MAX_H];
    };
    [(w_px / scale).clamp(1.0, MAX_W), (h_px / scale).clamp(1.0, MAX_H)]
}

pub fn clamp_panel_size(size: [f32; 2], floor: [f32; 2], ceiling: [f32; 2]) -> [f32; 2] {
    let max_w = ceiling[0].max(1.0);
    let max_h = ceiling[1].max(1.0);
    let min_w = floor[0].min(max_w);
    let min_h = floor[1].min(max_h);
    [size[0].clamp(min_w, max_w), size[1].clamp(min_h, max_h)]
}

/// Keep `size` between the content floor and the client or screen.
/// The height floor follows the width that is actually kept, so a rejected narrow width does not add rows.
pub fn fit_size(size: [f32; 2], style: Style, stats: &[(String, String)], ceiling: [f32; 2]) -> [f32; 2] {
    let min_w = min_size(style, stats, size[0])[0];
    let max_w = ceiling[0].max(1.0);
    let width = size[0].clamp(min_w.min(max_w), max_w.max(min_w.min(max_w)));
    if let Some(height) = banner_height(style) {
        return [width, height.min(ceiling[1].max(1.0)).max(1.0)];
    }
    let floor = min_size(style, stats, width);
    clamp_panel_size([width, size[1]], floor, ceiling)
}

fn virtual_screen() -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if width <= 0 || height <= 0 {
        None
    } else {
        Some((left, top, width, height))
    }
}

/// Keep a free-floating panel on the virtual screen, with a little of it still grabbable.
pub fn clamp_to_screen(offset: (i32, i32), panel: (i32, i32)) -> (i32, i32) {
    let Some((left, top, width, height)) = virtual_screen() else {
        return offset;
    };
    let margin = 48;
    let min_x = left + margin - panel.0;
    let max_x = left + width - margin;
    let min_y = top;
    let max_y = top + height - margin;
    (
        offset.0.clamp(min_x, max_x.max(min_x)),
        offset.1.clamp(min_y, max_y.max(min_y)),
    )
}

/// Keep the whole panel, including the resize corner, on the virtual screen.
pub fn clamp_fully_on_screen(offset: (i32, i32), panel: (i32, i32)) -> (i32, i32) {
    let Some((left, top, width, height)) = virtual_screen() else {
        return offset;
    };
    let max_x = left + width - panel.0.max(1);
    let max_y = top + height - panel.1.max(1);
    (
        offset.0.clamp(left, max_x.max(left)),
        offset.1.clamp(top, max_y.max(top)),
    )
}

/// `saved` is the player's size in points. Zero means use the automatic size.
/// A size the player dragged to is kept. `fit_size` is what stops it at the rows.
pub fn chosen_size(saved: [f32; 2], auto: [f32; 2], collapsed: bool) -> [f32; 2] {
    if collapsed || saved[0] < MIN_W || saved[1] < 1.0 {
        return auto;
    }
    [saved[0].clamp(MIN_W, MAX_W), saved[1].clamp(MIN_H, MAX_H)]
}

/// Visible window, without the invisible resize border GetWindowRect includes.
fn visible_frame(hwnd: isize) -> Option<ClientRect> {
    use windows::Win32::Foundation::RECT;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: *mut std::ffi::c_void,
            dwAttribute: u32,
            pvAttribute: *mut std::ffi::c_void,
            cbAttribute: u32,
        ) -> i32;
    }
    let mut rect = RECT::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd as *mut std::ffi::c_void,
            9,
            &mut rect as *mut RECT as *mut std::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if hr != 0 || rect.right <= rect.left {
        return None;
    }
    Some(ClientRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

/// A top strip along the visible client. The offset is relative to `outer`.
/// Two pixels are kept inside each side so the stroke cannot sit on the window edge.
pub fn top_dock(hwnd: isize, outer: &ClientRect, pixels_per_point: f32, height: f32) -> ((i32, i32), [f32; 2]) {
    let frame = visible_frame(hwnd).unwrap_or(*outer);
    let scale = pixels_per_point.max(1.0);
    let inset = 2;
    let px = frame.right.saturating_sub(frame.left).saturating_sub(inset * 2).max(1);
    let width = (px as f32 / scale).floor().clamp(1.0, MAX_W);
    ((frame.left - outer.left + inset, slim_caption()), [width, height])
}

/// How far below the window top the Slim Bar sits, so the caption buttons stay visible.
pub fn slim_caption() -> i32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CYCAPTION};
    unsafe { GetSystemMetrics(SM_CYCAPTION) }.max(0)
}

pub fn window_px(size: [f32; 2], pixels_per_point: f32) -> (i32, i32) {
    let scale = pixels_per_point.max(1.0);
    ((size[0] * scale).round() as i32, (size[1] * scale).round() as i32)
}

pub fn clamp_offset(offset: (i32, i32), client: &ClientRect, panel: (i32, i32)) -> (i32, i32) {
    let width = client.right.saturating_sub(client.left);
    let height = client.bottom.saturating_sub(client.top);
    let max_x = width.saturating_sub(panel.0).max(0);
    let max_y = height.saturating_sub(panel.1).max(0);
    (offset.0.clamp(0, max_x), offset.1.clamp(0, max_y))
}

/// Top-right corner, used when a live panel already occupies the saved spot.
pub fn alternate_offset(client: &ClientRect, panel: (i32, i32)) -> (i32, i32) {
    let width = client.right.saturating_sub(client.left);
    let x = width.saturating_sub(panel.0).saturating_sub(16);
    clamp_offset((x, DEFAULT_Y), client, panel)
}

pub fn place_client(hwnd: isize) -> ClientPlace {
    use windows::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsWindow},
    };
    let hwnd = HWND(hwnd as *mut std::ffi::c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return ClientPlace::Missing;
        }
        if IsIconic(hwnd).as_bool() {
            return ClientPlace::Minimized;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return ClientPlace::Missing;
        }
        ClientPlace::Open(ClientRect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        })
    }
}

/// Show the panel and report clicks. `origin_px` is the panel's physical top-left.
/// Returns whether this process window is now owned by `owner`.
pub fn present(
    ctx: &egui::Context,
    id: egui::ViewportId,
    title: &str,
    owner: isize,
    theme: Theme,
    origin_px: (i32, i32),
    model: Model,
    already_owned: bool,
    anchored: bool,
    client: Option<ClientRect>,
    panel_px: (i32, i32),
    grab: &mut Option<(i32, i32)>,
    resize_grab: &mut Option<(i32, i32, i32, i32)>,
) -> (Feedback, bool) {
    let slot = Arc::new(Mutex::new(Feedback::default()));
    let report = Arc::clone(&slot);
    let grab_slot = Arc::new(Mutex::new(*grab));
    let grab_for_ui = Arc::clone(&grab_slot);
    let resize_slot = Arc::new(Mutex::new(*resize_grab));
    let resize_for_ui = Arc::clone(&resize_slot);
    let transparency = model.transparency;
    let size = if model.size[0] < 1.0 || model.size[1] < 1.0 {
        panel_size(model.style, model.collapsed, &model.stats)
    } else {
        model.size
    };
    let builder = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size)
        .with_position(physical_to_points(ctx, origin_px))
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_active(false);
    ctx.show_viewport_immediate(id, builder, move |ctx, _class| {
        let mut feedback = paint(ctx, theme, &model);
        if ctx.input(|input| input.viewport().close_requested()) {
            feedback.command = if model.demo { OverlayCommand::Close } else { OverlayCommand::Hide };
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let mut size = Vec2::new(size[0], size[1]);
        let scale = ctx.pixels_per_point();
        if !model.collapsed {
            let ceiling = size_ceiling(client, scale);
            let fitted = resize_from_cursor(
                [size.x, size.y],
                feedback.resizing,
                &resize_for_ui,
                model.style,
                &model.stats,
                ceiling,
                scale,
            );
            size = Vec2::new(fitted[0], fitted[1]);
            if feedback.resizing {
                feedback.size = Some(fitted);
            }
        }
        let floor = min_size(model.style, &model.stats, size.x);
        let min = if model.collapsed { size } else { Vec2::new(floor[0], floor[1]) };
        let max = if model.collapsed {
            size
        } else {
            let ceiling = size_ceiling(client, scale);
            Vec2::new(ceiling[0].max(floor[0]), ceiling[1].max(floor[1]))
        };
        if !feedback.dragging {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min));
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(max));
        }
        let panel_now = if model.collapsed {
            panel_px
        } else {
            window_px([size.x, size.y], scale)
        };
        let screen_px = follow_pointer(origin_px, feedback.dragging, &grab_for_ui, client, panel_now, true);
        if feedback.dragging {
            feedback.screen = Some(screen_px);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(physical_to_points(ctx, screen_px)));
        if let Ok(mut slot) = report.lock() {
            *slot = feedback;
        }
    });
    let feedback = slot.lock().map(|slot| *slot).unwrap_or_default();
    if let Ok(held) = grab_slot.lock() {
        *grab = *held;
    }
    if let Ok(held) = resize_slot.lock() {
        *resize_grab = *held;
    }
    let owned = already_owned || hwnd_with_title(title).is_some_and(|hwnd| bind_window(hwnd, owner, true, anchored));
    if let Some(hwnd) = hwnd_with_title(title) {
        set_window_alpha(hwnd, transparency);
    }
    (feedback, owned)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsFeedback {
    pub style: Style,
    pub transparency: u8,
    pub close: bool,
    pub close_preview: bool,
    /// Apply the new style, transparency, and hidden rows on the overlay this frame.
    pub changed: bool,
    /// Write the settings to disk.
    pub save: bool,
    /// False lets the overlay sit anywhere on the screen.
    pub anchored: bool,
    pub hidden: Vec<String>,
    pub dragging: bool,
    pub drag_done: bool,
    /// Screen position while the settings window is being dragged.
    pub screen: Option<(i32, i32)>,
}

/// Settings window for the overlay. It stays solid so the slider stays readable.
pub fn present_settings(
    ctx: &egui::Context,
    theme: Theme,
    _owner: isize,
    origin_px: (i32, i32),
    style: Style,
    transparency: u8,
    preview_open: bool,
    already_owned: bool,
    anchored: bool,
    hidden: Vec<String>,
    stats: Vec<(String, String)>,
    grab: &mut Option<(i32, i32)>,
) -> (SettingsFeedback, bool) {
    let slot = Arc::new(Mutex::new(SettingsFeedback {
        style,
        transparency,
        close: false,
        close_preview: false,
        changed: false,
        save: false,
        anchored,
        hidden: hidden.clone(),
        dragging: false,
        drag_done: false,
        screen: None,
    }));
    let report = Arc::clone(&slot);
    let grab_slot = Arc::new(Mutex::new(*grab));
    let grab_for_ui = Arc::clone(&grab_slot);
    let title = "BASH Overlay settings";
    let size = Vec2::new(SETTINGS_W, SETTINGS_H);
    let builder = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size)
        .with_position(physical_to_points(ctx, origin_px))
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_active(true);
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("bash-overlay-settings"),
        builder,
        move |ctx, _class| {
            let feedback = paint_settings(
                ctx,
                theme,
                style,
                transparency,
                preview_open,
                anchored,
                hidden.clone(),
                stats.clone(),
            );
            if ctx.input(|input| input.viewport().close_requested()) {
                let mut feedback = feedback;
                feedback.close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if let Ok(mut slot) = report.lock() {
                    *slot = feedback;
                }
                return;
            }
            if !feedback.dragging {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
            let settings_px = window_px([SETTINGS_W, SETTINGS_H], ctx.pixels_per_point());
            let screen_px = follow_pointer(origin_px, feedback.dragging, &grab_for_ui, None, settings_px, false);
            let mut feedback = feedback;
            if feedback.dragging {
                feedback.screen = Some(screen_px);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(physical_to_points(ctx, screen_px)));
            if let Ok(mut slot) = report.lock() {
                *slot = feedback;
            }
        },
    );
    let feedback = slot.lock().map(|slot| slot.clone()).unwrap_or(SettingsFeedback {
        style,
        transparency,
        close: false,
        close_preview: false,
        changed: false,
        save: false,
        anchored,
        hidden: Vec::new(),
        dragging: false,
        drag_done: false,
        screen: None,
    });
    if let Ok(held) = grab_slot.lock() {
        *grab = *held;
    }
    // The settings window is never owned by the client, so it can sit anywhere on the screen.
    let owned = already_owned || hwnd_with_title(title).is_some_and(|hwnd| bind_window(hwnd, 0, false, false));
    (feedback, owned)
}

fn physical_to_points(ctx: &egui::Context, px: (i32, i32)) -> Pos2 {
    let scale = ctx.pixels_per_point().max(1.0);
    Pos2::new(px.0 as f32 / scale, px.1 as f32 / scale)
}

fn cursor_px() -> (i32, i32) {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

/// Keep the grabbed point under the cursor. Deltas fight the window move and make the panel shake.
fn follow_pointer(
    origin: (i32, i32),
    dragging: bool,
    grab: &Mutex<Option<(i32, i32)>>,
    client: Option<ClientRect>,
    panel: (i32, i32),
    keep_inside: bool,
) -> (i32, i32) {
    let raw = if let Ok(mut held) = grab.lock() {
        if !dragging {
            *held = None;
            origin
        } else {
            let cursor = cursor_px();
            let offset = *held.get_or_insert((cursor.0 - origin.0, cursor.1 - origin.1));
            (cursor.0 - offset.0, cursor.1 - offset.1)
        }
    } else {
        origin
    };
    place_panel(raw, client, panel, keep_inside)
}

fn place_panel(offset: (i32, i32), client: Option<ClientRect>, panel: (i32, i32), keep_inside: bool) -> (i32, i32) {
    if let Some(client) = client {
        let local = clamp_offset((offset.0 - client.left, offset.1 - client.top), &client, panel);
        (client.left + local.0, client.top + local.1)
    } else if keep_inside {
        clamp_fully_on_screen(offset, panel)
    } else {
        clamp_to_screen(offset, panel)
    }
}

/// Size follows the cursor, then stops at the content floor and the client or screen edge.
fn resize_from_cursor(
    current: [f32; 2],
    resizing: bool,
    grab: &Mutex<Option<(i32, i32, i32, i32)>>,
    style: Style,
    stats: &[(String, String)],
    ceiling: [f32; 2],
    scale: f32,
) -> [f32; 2] {
    let scale = scale.max(1.0);
    let Ok(mut held) = grab.lock() else {
        return fit_size(current, style, stats, ceiling);
    };
    if !resizing {
        *held = None;
        return fit_size(current, style, stats, ceiling);
    }
    let cursor = cursor_px();
    let current_px = window_px(current, scale);
    let (start_cursor, start_size) = match *held {
        Some((x, y, w, h)) => ((x, y), (w, h)),
        None => {
            *held = Some((cursor.0, cursor.1, current_px.0, current_px.1));
            (cursor, current_px)
        }
    };
    let wanted = [
        (start_size.0 + cursor.0 - start_cursor.0) as f32 / scale,
        (start_size.1 + cursor.1 - start_cursor.1) as f32 / scale,
    ];
    fit_size(wanted, style, stats, ceiling)
}

fn paint(ctx: &egui::Context, theme: Theme, model: &Model) -> Feedback {
    let mut visuals = theme.visuals();
    let fill = ui::panel_fill(&visuals);
    visuals.panel_fill = fill;
    visuals.window_fill = fill;
    ctx.set_visuals(visuals);
    let mut feedback = Feedback::default();
    let margin = match model.style {
        Style::Slim => Margin::symmetric(8, 2),
        Style::Bar => Margin::symmetric(8, 3),
        Style::Card => Margin::symmetric(10, 8),
    };
    let frame = Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(232, 196, 96)))
        .inner_margin(margin);
    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if model.collapsed {
            feedback = if matches!(model.style, Style::Bar | Style::Slim) {
                paint_show_button(ui)
            } else {
                paint_tab(ui, model)
            };
            return;
        }
        feedback = match model.style {
            Style::Card => paint_card(ui, model),
            Style::Bar => paint_bar(ui, model),
            Style::Slim => paint_slim(ui, model),
        };
        if !model.collapsed && model.style == Style::Card {
            paint_revision(ui, model);
            resize_grip(ui, &mut feedback);
        }
    });
    feedback
}

fn paint_show_button(ui: &mut egui::Ui) -> Feedback {
    let mut feedback = Feedback::default();
    if ui
        .add_sized([ui.available_width(), ui.available_height()], Button::new("Show"))
        .on_hover_text("Show the overlay.")
        .clicked()
    {
        feedback.command = OverlayCommand::Show;
    }
    feedback
}

fn paint_tab(ui: &mut egui::Ui, model: &Model) -> Feedback {
    let mut feedback = Feedback::default();
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    ui.painter().text(
        rect.left_center() + Vec2::new(2.0, 0.0),
        Align2::LEFT_CENTER,
        tab_label(model),
        FontId::proportional(13.0),
        ui.visuals().text_color(),
    );
    let response = response.on_hover_cursor(CursorIcon::Grab).on_hover_text("Drag to move. Click to show the panel.");
    note_drag(&mut feedback, &response);
    if response.clicked() {
        feedback.command = OverlayCommand::Show;
    }
    feedback
}

fn paint_card(ui: &mut egui::Ui, model: &Model) -> Feedback {
    let mut feedback = header(ui, &model.account, true);
    let font = text_px(ui);
    let button_h = (font + 10.0).clamp(26.0, 38.0);
    let foot = button_h + 14.0 + if revision_shown(model) { font.max(14.0) } else { 0.0 };
    let body_h = (ui.available_height() - foot).max(24.0);
    egui::ScrollArea::vertical()
        .max_height(body_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
        ui.label(RichText::new(&model.script).size(font + 1.0).color(VALUE_INK));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(font * 1.15, 3.0);
            if shown(model, "status") {
                fact_chip(ui, "", &model.status, font, model.tone.color());
            }
            if shown(model, "runtime") {
                fact_chip(ui, "Runtime", &model.runtime, font, VALUE_INK);
            }
            if shown(model, "xp/h") {
                if let Some(value) = stat_value(&model.stats, "XP/H") {
                    fact_chip(ui, "XP/H", value, font, VALUE_INK);
                }
            }
        });
        if shown(model, "level") {
            let view = level_view(&model.stats);
            if view.level > 0 {
                level_row(ui, &view, font);
            }
        }
        paint_extra_rows(ui, model, font);
    });
    ui.add_space(4.0);
    merge(&mut feedback, control_buttons(ui, model, button_h));
    if model.input_toggle {
        ui.add_space(4.0);
        merge(&mut feedback, input_toggle_button(ui, model, ui.available_width(), button_h));
    }
    feedback
}

fn paint_slim(ui: &mut egui::Ui, model: &Model) -> Feedback {
    let mut feedback = Feedback::default();
    let font = 12.0;
    let button_h = ui.available_height().clamp(16.0, 22.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_sized([button_h * 1.8, button_h], Button::new(RichText::new("Hide").size(font)))
                .clicked()
            {
                feedback.command = OverlayCommand::Hide;
            }
            if ui
                .add_sized([button_h * 2.6, button_h], Button::new(RichText::new("Overlay").size(font)))
                .clicked()
            {
                feedback.command = OverlayCommand::Settings;
            }
            if bar_button(ui, model.stop_label, model.stop_enabled, Color32::from_rgb(148, 56, 52), font, button_h) {
                feedback.command = OverlayCommand::Stop;
            }
            merge(&mut feedback, run_button_sized(ui, model, button_h * 2.2, button_h, font));
            if model.input_toggle {
                merge(&mut feedback, input_toggle_button(ui, model, button_h * 4.6, button_h));
            }
            let rest = ui.available_width().max(40.0);
            ui.allocate_ui_with_layout(
                Vec2::new(rest, button_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_clip_rect(ui.max_rect());
                    note_drag(
                        &mut feedback,
                        &ui.interact(ui.max_rect(), ui.id().with("slim-drag"), Sense::drag()),
                    );
                    let mut bits: Vec<(String, String, Color32)> = Vec::new();
                    if shown(model, "status") {
                        bits.push((String::new(), model.status.clone(), model.tone.color()));
                    }
                    if shown(model, "runtime") {
                        bits.push((String::new(), model.runtime.clone(), VALUE_INK));
                    }
                    if shown(model, "xp/h") {
                        if let Some(value) = stat_value(&model.stats, "XP/H") {
                            bits.push((String::new(), format!("{value} XP/H"), VALUE_INK));
                        }
                    }
                    for (label, value, color) in &bits {
                        if !chip_fits(ui, label, value, font, *color) {
                            break;
                        }
                        fact_chip(ui, label, value, font, *color);
                    }
                    if shown(model, "level") {
                        let view = level_view(&model.stats);
                        if view.level > 0 {
                            for bar_w in [110.0_f32, 64.0] {
                                if ui.available_width() >= xp_bar_width(ui, &view, font, bar_w) + 8.0 {
                                    paint_xp_bar(ui, &view, font, bar_w);
                                    break;
                                }
                            }
                        }
                    }
                    for (label, value) in &model.stats {
                        if reserved_stat(label) || side_run(label) || !stat_visible(model, label) {
                            continue;
                        }
                        if !chip_fits(ui, &row_label(label), value, font, VALUE_INK) {
                            break;
                        }
                        fact_chip(ui, &row_label(label), value, font, VALUE_INK);
                    }
                },
            );
        });
    });
    feedback
}

fn paint_bar(ui: &mut egui::Ui, model: &Model) -> Feedback {
    let mut feedback = Feedback::default();
    let font = 13.0;
    ui.spacing_mut().item_spacing.y = 2.0;
    let button_h = ((ui.available_height() - 2.0) * 0.48).clamp(16.0, 24.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_sized([button_h * 1.7, button_h], Button::new(RichText::new("Hide").size(font)))
                .on_hover_text("Hide this panel. A Show button stays at the top left.")
                .clicked()
            {
                feedback.command = OverlayCommand::Hide;
            }
            if ui
                .add_sized([button_h * 2.6, button_h], Button::new(RichText::new("Overlay").size(font)))
                .on_hover_text("Overlay settings.")
                .clicked()
            {
                feedback.command = OverlayCommand::Settings;
            }
            if bar_button(ui, model.stop_label, model.stop_enabled, Color32::from_rgb(148, 56, 52), font, button_h)
            {
                feedback.command = OverlayCommand::Stop;
            }
            merge(&mut feedback, run_button_sized(ui, model, button_h * 2.2, button_h, font));
            if model.input_toggle {
                merge(&mut feedback, input_toggle_button(ui, model, button_h * 4.6, button_h));
            }
            if let Some(revision) = stat_value(&model.stats, "Revision") {
                if !revision.is_empty() {
                    ui.label(RichText::new(format!("rev {revision}")).size(11.0).color(LABEL_INK));
                }
            }
            let rest = ui.available_width().max(40.0);
            ui.allocate_ui_with_layout(Vec2::new(rest, button_h), Layout::left_to_right(Align::Center), |ui| {
                ui.set_clip_rect(ui.max_rect());
                let name_w = 120.0_f32.min(rest * 0.22).max(72.0);
                merge(&mut feedback, drag_text(ui, &model.script, true, name_w, font));
                if shown(model, "status") && chip_fits(ui, "", &model.status, font, model.tone.color()) {
                    fact_chip(ui, "", &model.status, font, model.tone.color());
                }
                if shown(model, "runtime") && chip_fits(ui, "", &model.runtime, font, VALUE_INK) {
                    fact_chip(ui, "", &model.runtime, font, VALUE_INK);
                }
                if shown(model, "xp/h") {
                    if let Some(value) = stat_value(&model.stats, "XP/H") {
                        let text = format!("{value} XP/H");
                        if chip_fits(ui, "", &text, font, VALUE_INK) {
                            fact_chip(ui, "", &text, font, VALUE_INK);
                        }
                    }
                }
            });
        });
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.set_min_height(button_h);
        let mut extras: Vec<(String, String)> = Vec::new();
        let mut side: Vec<(String, String)> = Vec::new();
        let mut side_w = 0.0;
        let mut others: Vec<(String, String, f32)> = Vec::new();
        for (label, value) in &model.stats {
            if reserved_stat(label) || !stat_visible(model, label) {
                continue;
            }
            let caption = row_label(label);
            let width = chip_width(ui, &caption, value, font) + 8.0;
            if side_run(label) {
                side_w += width;
                side.push((caption, value.clone()));
            } else {
                others.push((caption, value.clone(), width));
            }
        }
        let mut extra_w = side_w;
        for (caption, value, width) in others {
            if extra_w + width > ui.available_width() * 0.62 {
                break;
            }
            extra_w += width;
            extras.push((caption, value));
        }
        extras.extend(side);
        if shown(model, "level") {
            let view = level_view(&model.stats);
            if view.level > 0 {
                let spare = (ui.available_width() - xp_bar_width(ui, &view, font, 0.0) - extra_w - 8.0).max(0.0);
                if spare >= 64.0 {
                    paint_xp_bar(ui, &view, font, spare.min(360.0));
                }
            }
        }
        for (caption, value) in &extras {
            if !chip_fits(ui, caption, value, font, VALUE_INK) {
                break;
            }
            fact_chip(ui, caption, value, font, VALUE_INK);
        }
    });
    feedback
}

fn chip_width(ui: &egui::Ui, label: &str, value: &str, font: f32) -> f32 {
    let text = if label.is_empty() { value.to_string() } else { format!("{label} {value}") };
    ui.painter().layout_no_wrap(text, FontId::proportional(font), VALUE_INK).size().x
}

fn chip_fits(ui: &egui::Ui, label: &str, value: &str, font: f32, color: Color32) -> bool {
    let text = if label.is_empty() { value.to_string() } else { format!("{label} {value}") };
    let width = ui.painter().layout_no_wrap(text, FontId::proportional(font), color).size().x;
    ui.available_width() >= width + 8.0
}

fn side_run(label: &str) -> bool {
    matches!(label.to_ascii_lowercase().as_str(), "farm" | "birdhouse")
}

fn xp_bar_width(ui: &egui::Ui, view: &LevelView, font: f32, bar_w: f32) -> f32 {
    let percent = (view.fraction.clamp(0.0, 1.0) * 100.0).round() as i32;
    let mut text = format!("{percent}%");
    if !view.ttl.is_empty() {
        text.push_str("  ");
        text.push_str(&view.ttl);
    }
    let words = ui.painter().layout_no_wrap(text, FontId::proportional(font), VALUE_INK).size().x;
    words + bar_w + font * 1.2
}

fn paint_xp_bar(ui: &mut egui::Ui, view: &LevelView, font: f32, bar_w: f32) {
    let percent = (view.fraction.clamp(0.0, 1.0) * 100.0).round() as i32;
    ui.spacing_mut().item_spacing.x = (font * 0.45).max(4.0);
    let bar_h = (font * 0.62).clamp(6.0, 12.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w.max(8.0), bar_h), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(58, 64, 74));
    if view.fraction > 0.0 {
        let mut done = rect;
        done.set_width((rect.width() * view.fraction.clamp(0.0, 1.0)).max(2.0));
        ui.painter().rect_filled(done, 3.0, Color32::from_rgb(232, 196, 96));
    }
    ui.label(
        RichText::new(format!("{percent}%"))
            .strong()
            .size(font)
            .color(Color32::from_rgb(232, 196, 96)),
    );
    if !view.ttl.is_empty() {
        ui.label(RichText::new(&view.ttl).size(font).color(VALUE_INK));
    }
}

fn level_row(ui: &mut egui::Ui, view: &LevelView, font: f32) {
    let percent = (view.fraction.clamp(0.0, 1.0) * 100.0).round() as i32;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(font * 0.55, 4.0);
        let bar_w = (ui.available_width() - font * 16.0).clamp(font * 6.0, ui.available_width().max(font * 6.0));
        let bar_h = (font * 0.72).clamp(8.0, 14.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::hover());
        ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(58, 64, 74));
        if view.fraction > 0.0 {
            let mut done = rect;
            done.set_width((rect.width() * view.fraction.clamp(0.0, 1.0)).max(2.0));
            ui.painter().rect_filled(done, 3.0, Color32::from_rgb(232, 196, 96));
        }
        ui.label(RichText::new(format!("{percent}%")).strong().size(font).color(Color32::from_rgb(232, 196, 96)));
        ui.label(RichText::new(&view.ttl).size(font).color(VALUE_INK));
    });
}

fn bar_button(ui: &mut egui::Ui, label: &str, enabled: bool, fill: Color32, font: f32, height: f32) -> bool {
    let mut button = Button::new(RichText::new(label).size(font));
    if enabled && fill != Color32::TRANSPARENT {
        button = button.fill(fill);
    }
    ui.add_enabled_ui(enabled, |ui| ui.add_sized([height * 2.3, height], button).clicked())
        .inner
}

fn header(ui: &mut egui::Ui, title: &str, strong: bool) -> Feedback {
    let mut feedback = Feedback::default();
    ui.horizontal(|ui| {
        let font = text_px(ui);
        let button_h = (font + 8.0).clamp(22.0, 34.0);
        let overlay_w = button_h * 3.2;
        let hide_w = button_h * 2.3;
        let width = (ui.available_width() - overlay_w - hide_w - 16.0).max(40.0);
        merge(&mut feedback, drag_text(ui, title, strong, width, font + if strong { 2.0 } else { 0.0 }));
        if ui
            .add_sized([overlay_w, button_h], Button::new(RichText::new("Overlay").size(font)))
            .on_hover_text("Overlay settings.")
            .clicked()
        {
            feedback.command = OverlayCommand::Settings;
        }
        if ui
            .add_sized([hide_w, button_h], Button::new(RichText::new("Hide").size(font)))
            .on_hover_text("Hide this panel. Click the tab to show it again.")
            .clicked()
        {
            feedback.command = OverlayCommand::Hide;
        }
    });
    feedback
}

fn drag_text(ui: &mut egui::Ui, text: &str, strong: bool, width: f32, size: f32) -> Feedback {
    let mut feedback = Feedback::default();
    let color = if strong { VALUE_INK } else { LABEL_INK };
    let galley = ui.painter().layout(text.to_owned(), FontId::proportional(size), color, width.max(40.0));
    let height = galley.size().y.max(size + 4.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width.max(40.0), height), Sense::click_and_drag());
    ui.painter().galley(rect.left_center() - Vec2::new(0.0, galley.size().y * 0.5), galley, color);
    let response = response.on_hover_cursor(CursorIcon::Grab).on_hover_text("Drag to move");
    note_drag(&mut feedback, &response);
    feedback
}

fn stat_visible(model: &Model, label: &str) -> bool {
    let key = if label.eq_ignore_ascii_case("break") {
        "break"
    } else if label.eq_ignore_ascii_case("sleep") {
        "sleep"
    } else {
        label
    };
    shown(model, key)
}

fn paint_extra_rows(ui: &mut egui::Ui, model: &Model, font: f32) {
    let chips: Vec<(String, String)> = model
        .stats
        .iter()
        .filter(|(label, _)| !reserved_stat(label) && stat_visible(model, label))
        .map(|(label, value)| (row_label(label), value.clone()))
        .collect();
    if chips.is_empty() {
        return;
    }
    let row_h = font + 8.0;
    let room = ui.available_height();
    let room = if room.is_finite() { room.max(row_h) } else { row_h * chips.len() as f32 };
    let rows = ((room / row_h).floor() as usize).clamp(1, chips.len());
    let columns = chips.len().div_ceil(rows);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = font * 1.6;
        for column in 0..columns {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.set_min_width(0.0);
                for (label, value) in chips.iter().skip(column * rows).take(rows) {
                    fact_chip(ui, label, value, font, VALUE_INK);
                }
            });
        }
    });
}

fn input_toggle_button(ui: &mut egui::Ui, model: &Model, width: f32, height: f32) -> Feedback {
    let mut feedback = Feedback::default();
    let label = if model.input_blocked { "Allow input" } else { "Block input" };
    let hover = if model.input_blocked {
        "Your mouse and keyboard are blocked while the script is running. Click to allow them."
    } else {
        "Your mouse and keyboard can control the game. Click to block them while the script runs."
    };
    let button = if model.input_blocked {
        Button::new(label).fill(Color32::from_rgb(46, 118, 68))
    } else {
        Button::new(label)
    };
    if ui.add_sized([width.max(96.0), height], button).on_hover_text(hover).clicked() {
        feedback.command = OverlayCommand::ToggleInput;
    }
    feedback
}

fn control_buttons(ui: &mut egui::Ui, model: &Model, height: f32) -> Feedback {
    let mut feedback = Feedback::default();
    ui.horizontal(|ui| {
        let gaps = ui.spacing().item_spacing.x;
        let usable = (ui.available_width() - 22.0).max(150.0);
        ui.set_max_width(usable);
        let width = ((usable - gaps) / 2.0).clamp(72.0, 140.0);
        let font = text_px(ui);
        merge(&mut feedback, run_button_sized(ui, model, width, height, font));
        let stop = if model.stop_enabled {
            Button::new(model.stop_label).fill(Color32::from_rgb(148, 56, 52))
        } else {
            Button::new(model.stop_label)
        };
        if ui
            .add_enabled_ui(model.stop_enabled, |ui| ui.add_sized([width, height], stop).clicked())
            .inner
        {
            feedback.command = OverlayCommand::Stop;
        }
    });
    feedback
}

fn run_button_sized(ui: &mut egui::Ui, model: &Model, width: f32, height: f32, font: f32) -> Feedback {
    let mut feedback = Feedback::default();
    if model.pause_enabled {
        if ui
            .add_sized([width, height], Button::new(RichText::new("Pause").size(font)))
            .on_hover_text("Pause the script.")
            .clicked()
        {
            feedback.command = OverlayCommand::Pause;
        }
    } else {
        let start = if model.start_enabled {
            Button::new(RichText::new("Start").size(font)).fill(Color32::from_rgb(46, 118, 68))
        } else {
            Button::new(RichText::new("Start").size(font))
        };
        if ui
            .add_enabled_ui(model.start_enabled, |ui| {
                ui.add_sized([width, height], start)
                    .on_hover_text("Resume the script.")
                    .clicked()
            })
            .inner
        {
            feedback.command = OverlayCommand::Start;
        }
    }
    feedback
}

const LABEL_INK: Color32 = Color32::from_rgb(232, 214, 156);
const VALUE_INK: Color32 = Color32::from_rgb(255, 252, 245);

/// Type size follows the overlay. A wider, taller panel gets larger text, and a small one stays compact.
fn text_px(ui: &egui::Ui) -> f32 {
    let rect = ui.max_rect();
    let from_w = rect.width() / 44.0;
    let from_h = rect.height() / 9.0;
    from_w.min(from_h).clamp(13.0, 22.0)
}

fn fact_chip(ui: &mut egui::Ui, label: &str, value: &str, size: f32, value_color: Color32) {
    let mut job = LayoutJob::default();
    if !label.is_empty() {
        job.append(
            label,
            0.0,
            TextFormat {
                font_id: FontId::proportional(size),
                color: LABEL_INK,
                valign: Align::Center,
                ..Default::default()
            },
        );
    }
    job.append(
        value,
        if label.is_empty() { 0.0 } else { size * 0.45 },
        TextFormat {
            font_id: FontId::proportional(size),
            color: value_color,
            valign: Align::Center,
            ..Default::default()
        },
    );
    ui.add(egui::Label::new(job));
}

fn row_label(label: &str) -> String {
    if label.eq_ignore_ascii_case("break") {
        "Next break".to_string()
    } else if label.eq_ignore_ascii_case("sleep") {
        "Sleep".to_string()
    } else if label.eq_ignore_ascii_case("farm") {
        "Next farm".to_string()
    } else if label.eq_ignore_ascii_case("birdhouse") {
        "Next birdhouse".to_string()
    } else {
        label.to_string()
    }
}

fn revision_shown(model: &Model) -> bool {
    stat_value(&model.stats, "Revision").is_some_and(|value| !value.is_empty())
}

fn paint_revision(ui: &egui::Ui, model: &Model) {
    let Some(revision) = stat_value(&model.stats, "Revision") else {
        return;
    };
    if revision.is_empty() {
        return;
    }
    let font = (text_px(ui) * 0.82).clamp(11.0, 15.0);
    let color = LABEL_INK;
    let galley = ui.painter().layout(
        format!("rev {revision}"),
        FontId::proportional(font),
        color,
        f32::INFINITY,
    );
    let pos = ui.max_rect().right_bottom() - Vec2::new(20.0 + galley.size().x, galley.size().y + 1.0);
    ui.painter().galley(pos, galley, color);
}

fn resize_grip(ui: &mut egui::Ui, feedback: &mut Feedback) {
    let grip = Vec2::splat(16.0);
    let rect = Rect::from_min_size(ui.max_rect().right_bottom() - grip, grip);
    let response = ui
        .interact(rect, ui.id().with("bash-resize"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeNwSe)
        .on_hover_text("Drag to resize");
    let color = Color32::from_rgb(232, 196, 96);
    let corner = rect.right_bottom() - Vec2::splat(4.0);
    ui.painter().line_segment([corner - Vec2::new(9.0, 0.0), corner], Stroke::new(1.5_f32, color));
    ui.painter().line_segment([corner - Vec2::new(0.0, 9.0), corner], Stroke::new(1.5_f32, color));
    ui.painter().line_segment(
        [corner - Vec2::new(5.0, 0.0), corner - Vec2::new(0.0, 5.0)],
        Stroke::new(1.5_f32, color),
    );
    if response.dragged() || response.drag_started() {
        feedback.resizing = true;
    }
    if response.drag_stopped() {
        feedback.resize_done = true;
    }
}

fn paint_settings(
    ctx: &egui::Context,
    theme: Theme,
    style: Style,
    transparency: u8,
    preview_open: bool,
    anchored: bool,
    hidden: Vec<String>,
    stats: Vec<(String, String)>,
) -> SettingsFeedback {
    let mut visuals = theme.visuals();
    let fill = ui::panel_fill(&visuals);
    visuals.panel_fill = fill;
    visuals.window_fill = fill;
    ctx.set_visuals(visuals);
    let mut feedback = SettingsFeedback {
        style,
        transparency,
        close: false,
        close_preview: false,
        changed: false,
        save: false,
        anchored,
        hidden,
        dragging: false,
        drag_done: false,
        screen: None,
    };
    let frame = Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(232, 196, 96)))
        .inner_margin(Margin::symmetric(12, 10));
    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let close_w = 64.0;
            let width = (ui.available_width() - close_w - 8.0).max(80.0);
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click_and_drag());
            ui.painter().text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                "Overlay settings",
                FontId::proportional(16.0),
                ui.visuals().strong_text_color(),
            );
            let response = response.on_hover_cursor(CursorIcon::Grab).on_hover_text("Drag to move");
            if response.dragged() || response.drag_started() {
                feedback.dragging = true;
            }
            if response.drag_stopped() {
                feedback.drag_done = true;
            }
            if ui.add_sized([close_w, 22.0], Button::new("Close")).clicked() {
                feedback.close = true;
            }
        });
        ui.add_space(6.0);
        ui.label("Layout");
        ui.horizontal_wrapped(|ui| {
            for choice in [Style::Slim, Style::Bar, Style::Card] {
                if ui.selectable_label(feedback.style == choice, choice.label()).clicked() {
                    feedback.style = choice;
                    feedback.changed = true;
                    feedback.save = true;
                }
            }
        });
        ui.add_space(8.0);
        ui.label("Transparency");
        let mut value = feedback.transparency as i32;
        let slider = ui.add(egui::Slider::new(&mut value, 0..=MAX_TRANSPARENCY as i32).suffix("%"));
        if slider.changed() {
            feedback.transparency = value.clamp(0, MAX_TRANSPARENCY as i32) as u8;
            feedback.changed = true;
        }
        if slider.drag_stopped() {
            feedback.save = true;
        }
        ui.label(RichText::new("0% is solid. Higher values show more of the game.").weak().size(12.0));
        ui.add_space(8.0);
        ui.label("Show");
        let rows = setting_rows(&stats);
        let mid = rows.len().div_ceil(2);
        ui.columns(2, |columns| {
            for (key, label) in rows.iter().take(mid) {
                row_checkbox(&mut columns[0], &mut feedback, key, label);
            }
            for (key, label) in rows.iter().skip(mid) {
                row_checkbox(&mut columns[1], &mut feedback, key, label);
            }
        });
        ui.add_space(8.0);
        let mut locked = feedback.anchored;
        if ui
            .checkbox(&mut locked, "Lock to client window")
            .on_hover_text("Keep the overlay on this client. Turn it off to drag the overlay anywhere on the screen.")
            .changed()
        {
            feedback.anchored = locked;
            feedback.save = true;
        }
        if preview_open {
            ui.add_space(6.0);
            if ui.button("Close preview").clicked() {
                feedback.close_preview = true;
            }
        }
    });
    feedback
}

const BUILTIN_ROWS: &[(&str, &str)] = &[
    ("status", "Status"),
    ("runtime", "Runtime"),
    ("xp/h", "XP/H"),
    ("level", "Time to level"),
    ("break", "Next break"),
    ("sleep", "Sleep"),
];

/// Show rows for this run. Farm and birdhouse appear only while that run is reporting them.
fn setting_rows(stats: &[(String, String)]) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = BUILTIN_ROWS
        .iter()
        .map(|(key, label)| ((*key).to_string(), (*label).to_string()))
        .collect();
    if stat_value(stats, "Farm").is_some() {
        rows.push(("farm".to_string(), "Next farm".to_string()));
    }
    if stat_value(stats, "Birdhouse").is_some() {
        rows.push(("birdhouse".to_string(), "Next birdhouse".to_string()));
    }
    rows.extend(extra_setting_rows(stats));
    rows
}

fn row_checkbox(ui: &mut egui::Ui, feedback: &mut SettingsFeedback, key: &str, label: &str) {
    let mut on = !row_hidden(&feedback.hidden, key);
    if ui.checkbox(&mut on, label).changed() {
        feedback.hidden.retain(|item| !item.eq_ignore_ascii_case(key));
        if !on {
            feedback.hidden.push(key.to_string());
        }
        feedback.changed = true;
        feedback.save = true;
    }
}

fn tab_label(model: &Model) -> String {
    format!("BASH    {}    {}", model.script, model.runtime)
}

fn note_drag(feedback: &mut Feedback, response: &egui::Response) {
    if response.dragged() || response.drag_started() {
        feedback.dragging = true;
    }
    if response.drag_stopped() {
        feedback.drag_done = true;
    }
}

fn merge(into: &mut Feedback, from: Feedback) {
    if from.command != OverlayCommand::None {
        into.command = from.command;
    }
    into.drag.0 += from.drag.0;
    into.drag.1 += from.drag.1;
    into.drag_done |= from.drag_done;
    into.dragging |= from.dragging;
    if from.screen.is_some() {
        into.screen = from.screen;
    }
    into.resizing |= from.resizing;
    if from.size.is_some() {
        into.size = from.size;
    }
    into.resize_done |= from.resize_done;
}

fn directive_body<'a>(trimmed: &'a str, name: &str) -> Option<&'a str> {
    let rest = trimmed.strip_prefix("#BASH ")?.trim_start();
    let rest = rest.strip_prefix(name)?;
    if rest.is_empty() {
        return Some("");
    }
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim())
}

struct TitleSearch {
    title: String,
    pid: u32,
    found: isize,
}

unsafe extern "system" fn find_titled_window(
    hwnd: windows::Win32::Foundation::HWND,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::core::BOOL {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, GetWindowThreadProcessId};
    if lparam.0 == 0 {
        return windows::core::BOOL(1);
    }
    let search = &mut *(lparam.0 as *mut TitleSearch);
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == search.pid {
        let mut buf = [0u16; 256];
        let count = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if count > 0 {
            let text = String::from_utf16_lossy(&buf[..count as usize]);
            if text == search.title {
                search.found = hwnd.0 as isize;
                return windows::core::BOOL(0);
            }
        }
    }
    windows::core::BOOL(1)
}

fn hwnd_with_title(title: &str) -> Option<isize> {
    use windows::{
        Win32::{
            Foundation::LPARAM,
            System::Threading::GetCurrentProcessId,
            UI::WindowsAndMessaging::EnumWindows,
        },
    };
    let mut search = TitleSearch {
        title: title.to_string(),
        pid: unsafe { GetCurrentProcessId() },
        found: 0,
    };
    let param = LPARAM(&mut search as *mut TitleSearch as isize);
    let _ = unsafe { EnumWindows(Some(find_titled_window), param) };
    if search.found == 0 {
        None
    } else {
        Some(search.found)
    }
}

/// Drop the system shadow so the strip cannot paint past the client edge.
fn quiet_frame(hwnd: *mut std::ffi::c_void) {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut std::ffi::c_void,
            dwAttribute: u32,
            pvAttribute: *const std::ffi::c_void,
            cbAttribute: u32,
        ) -> i32;
    }
    let policy: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, 2, &policy as *const i32 as *const std::ffi::c_void, 4);
    }
}

/// Tie the overlay to a client, or let it float above every window.
fn bind_window(overlay: isize, owner: isize, no_activate: bool, anchored: bool) -> bool {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWLP_HWNDPARENT, HWND_NOTOPMOST,
            HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    };
    if overlay == 0 || (anchored && owner == 0) {
        return false;
    }
    let overlay = HWND(overlay as *mut std::ffi::c_void);
    unsafe {
        let style = GetWindowLongPtrW(overlay, GWL_EXSTYLE);
        let mut extra = WS_EX_TOOLWINDOW.0;
        if no_activate {
            extra |= WS_EX_NOACTIVATE.0;
        }
        SetWindowLongPtrW(overlay, GWL_EXSTYLE, style | extra as isize);
        SetWindowLongPtrW(overlay, GWLP_HWNDPARENT, if anchored { owner } else { 0 });
        quiet_frame(overlay.0);
        let insert = if anchored { HWND_NOTOPMOST } else { HWND_TOPMOST };
        let _ = SetWindowPos(
            overlay,
            Some(insert),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    true
}

/// Fade the whole overlay. 0 is solid. Layered mode is only used once the slider moves off solid,
/// so a normal preview keeps the usual window.
fn set_window_alpha(window: isize, transparency: u8) {
    use windows::Win32::{
        Foundation::{COLORREF, HWND},
        UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOP,
            LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_LAYERED,
        },
    };
    if window == 0 {
        return;
    }
    let transparency = transparency.min(MAX_TRANSPARENCY);
    let hwnd = HWND(window as *mut std::ffi::c_void);
    let layered = WS_EX_LAYERED.0 as isize;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if transparency == 0 {
            if style & layered != 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !layered);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            return;
        }
        if style & layered == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | layered);
        }
        let alpha = (255.0 * (1.0 - transparency as f32 / 100.0)).round() as u8;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        alternate_offset, chosen_size, clamp_offset, clamp_panel_size, demo_stats, fit_size, level_view, min_size,
        panel_size, parse_amount, read_bash_line, remove_stat, setting_rows, upsert_stat, xp_for_level, BashLine,
        ClientRect, Style, BAR_H, MAX_H, MIN_W,
    };

    fn client() -> ClientRect {
        ClientRect {
            left: 100,
            top: 50,
            right: 500,
            bottom: 400,
        }
    }

    #[test]
    fn status_and_stat_lines_stay_out_of_the_log() {
        assert_eq!(read_bash_line("#BASH status Mining"), BashLine::Status("Mining".into()));
        assert_eq!(
            read_bash_line("  #BASH status  On a break  "),
            BashLine::Status("On a break".into())
        );
        assert_eq!(read_bash_line("#BASH status"), BashLine::Drop);
        assert_eq!(
            read_bash_line("#BASH stat XP/H 48.2k"),
            BashLine::Stat {
                label: "XP/H".into(),
                value: "48.2k".into(),
            }
        );
        assert_eq!(
            read_bash_line("#BASH stat XP 62,410"),
            BashLine::Stat {
                label: "XP".into(),
                value: "62,410".into(),
            }
        );
        assert_eq!(
            read_bash_line("#BASH stat Level 74 extra"),
            BashLine::Stat {
                label: "Level".into(),
                value: "74 extra".into(),
            }
        );
        assert_eq!(read_bash_line("#BASH stat XP/H"), BashLine::Drop);
        assert_eq!(read_bash_line("hello"), BashLine::Keep);
        assert_eq!(read_bash_line("#BASH statue"), BashLine::Keep);
    }

    #[test]
    fn stats_replace_the_same_label_and_keep_six() {
        let mut stats = Vec::new();
        upsert_stat(&mut stats, "XP/H", "10k");
        upsert_stat(&mut stats, "xp/h", "48.2k");
        assert_eq!(stats, vec![("XP/H".to_string(), "48.2k".to_string())]);
        for index in 0..24 {
            upsert_stat(&mut stats, &format!("S{index}"), "1");
        }
        assert_eq!(stats.len(), 24);
        assert_eq!(stats[0].0, "S0");
        upsert_stat(&mut stats, "S24", "1");
        assert_eq!(stats.len(), 24);
        assert_eq!(stats[0].0, "S1");
    }

    #[test]
    fn farm_and_birdhouse_toggles_follow_the_run() {
        let keys = |stats: &[(String, String)]| -> Vec<String> {
            setting_rows(stats).into_iter().map(|(key, _)| key).collect()
        };
        let none = keys(&[]);
        assert!(!none.iter().any(|key| key == "farm" || key == "birdhouse"));
        assert!(none.iter().any(|key| key == "break"));
        let farm = keys(&[("Farm".into(), "12m".into())]);
        assert!(farm.iter().any(|key| key == "farm"));
        assert!(!farm.iter().any(|key| key == "birdhouse"));
        let both = keys(&demo_stats());
        assert!(both.iter().any(|key| key == "farm"));
        assert!(both.iter().any(|key| key == "birdhouse"));
    }

    #[test]
    fn a_clear_drops_one_row() {
        assert_eq!(read_bash_line("#BASH clear Level"), BashLine::Clear("Level".into()));
        assert_eq!(read_bash_line("#BASH clear *"), BashLine::Clear("*".into()));
        assert_eq!(read_bash_line("#BASH clear"), BashLine::Drop);
        let mut stats = vec![("Level".into(), "74".into()), ("XP/H".into(), "48.2k".into())];
        remove_stat(&mut stats, "Level");
        assert_eq!(stats, vec![("XP/H".to_string(), "48.2k".to_string())]);
        remove_stat(&mut stats, "*");
        assert!(stats.is_empty());
    }

    #[test]
    fn the_panel_stays_inside_the_client() {
        let client = client();
        assert_eq!(clamp_offset((16, 48), &client, (100, 80)), (16, 48));
        assert_eq!(clamp_offset((-10, -5), &client, (100, 80)), (0, 0));
        assert_eq!(clamp_offset((1000, 1000), &client, (100, 80)), (300, 270));
        assert_eq!(clamp_offset((10, 10), &client, (900, 900)), (0, 0));
    }

    #[test]
    fn resize_stops_at_the_content_and_the_client() {
        let stats = demo_stats();
        let auto = panel_size(Style::Bar, false, &stats);
        let kept = chosen_size([454.0, 200.0], auto, false);
        assert_eq!(kept, [454.0, 200.0]);
        assert_eq!(min_size(Style::Bar, &stats, 580.0)[1], BAR_H);
        let ceiling = [900.0, 500.0];
        let tiny = fit_size([100.0, 10.0], Style::Bar, &stats, ceiling);
        let floor = min_size(Style::Bar, &stats, tiny[0]);
        assert_eq!(tiny, [floor[0], floor[1]]);
        assert!(floor[0] > MIN_W);
        assert_eq!(floor[1], BAR_H);
        assert_eq!(fit_size([4000.0, 4000.0], Style::Bar, &stats, ceiling), [900.0, BAR_H]);
        assert_eq!(fit_size(auto, Style::Bar, &stats, [900.0, 80.0])[1], BAR_H);
        assert_eq!(clamp_panel_size([10.0, 10.0], [320.0, 180.0], [MAX_H, 90.0])[1], 90.0);
    }

    #[test]
    fn the_preview_uses_the_other_corner() {
        assert_eq!(alternate_offset(&client(), (100, 80)), (284, 48));
    }

    #[test]
    fn xp_table_matches_the_game() {
        assert_eq!(xp_for_level(1), 0);
        assert_eq!(xp_for_level(2), 83);
        assert_eq!(xp_for_level(99), 13_034_431);
    }

    #[test]
    fn amounts_accept_commas_and_suffixes() {
        assert_eq!(parse_amount("48.2k"), Some(48_200.0));
        assert_eq!(parse_amount("62,410"), Some(62_410.0));
        assert_eq!(parse_amount("1.5m"), Some(1_500_000.0));
        assert_eq!(parse_amount("nope"), None);
    }

    #[test]
    fn saved_stack_opens_as_a_card() {
        assert_eq!(super::Style::from_saved("stack"), super::Style::Card);
        assert_eq!(super::Style::from_saved(""), super::Style::Slim);
        assert_eq!(super::Style::from_saved("bar"), super::Style::Bar);
        assert_eq!(super::Style::from_saved("slim"), super::Style::Slim);
        assert!(super::row_hidden(&["Sleep".into(), "revision".into()], "Revision"));
        assert!(!super::row_hidden(&["Sleep".into()], "break"));
    }

    #[test]
    fn the_level_bar_uses_the_gap_to_the_next_level() {
        let view = level_view(&demo_stats());
        assert_eq!(view.level, 74);
        assert_eq!(view.next, 75);
        assert!((view.fraction - 0.42).abs() < 0.02);
        assert!(view.ttl.contains("to level 75"));

        let maxed = level_view(&[("Level".into(), "99".into()), ("XP".into(), "200,000,000".into())]);
        assert_eq!(maxed.fraction, 1.0);
        assert_eq!(maxed.ttl, "Max level");

        let empty = level_view(&[]);
        assert_eq!(empty.level, 0);
        assert_eq!(empty.ttl, "Time to level —");
    }
}
