//! The window: the header (name, version, status, language), the pages on the left (Game,
//! Display, Quality, Controls, Advanced, Mods, Tools), the footer (close on play, PLAY), as
//! `launcher.ps1` drew them, and the work behind them (the update check, the downloads, the
//! update) on threads of their own so that the window is never held.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::paths::{self, Ask, GameExe, Kind, Root};
use crate::settings::Settings;
use crate::system::{self, Hardware, RES_SIZES};
use crate::texts::{Lang, fmt, text};
use crate::update::{self, Progress, Release};
use crate::{deps, mods, optiscaler, play, services};

mod ui_colors {
    use eframe::egui::Color32;
    pub const BASE: Color32 = Color32::from_rgb(14, 14, 14);
    pub const SIDE: Color32 = Color32::from_rgb(18, 18, 18);
    pub const PAGE: Color32 = Color32::from_rgb(22, 22, 22);
    pub const CARD: Color32 = Color32::from_rgb(30, 30, 30);
    pub const CARD_LINE: Color32 = Color32::from_rgb(44, 44, 44);
    pub const FIELD: Color32 = Color32::from_rgb(40, 40, 40);
    pub const FIELD_HOVER: Color32 = Color32::from_rgb(52, 52, 52);
    pub const FIELD_DOWN: Color32 = Color32::from_rgb(34, 34, 34);
    pub const FIELD_LINE: Color32 = Color32::from_rgb(70, 70, 70);
    pub const FIELD_OFF: Color32 = Color32::from_rgb(33, 33, 33);
    pub const TEXT: Color32 = Color32::from_rgb(237, 237, 237);
    pub const SUB: Color32 = Color32::from_rgb(154, 154, 154);
    pub const DIM: Color32 = Color32::from_rgb(122, 122, 122);
    pub const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
    pub const LINE: Color32 = Color32::from_rgb(40, 40, 40);
    pub const ACCENT: Color32 = Color32::from_rgb(200, 16, 46);
    pub const ACCENT_HOVER: Color32 = Color32::from_rgb(222, 36, 66);
    pub const ACCENT_DOWN: Color32 = Color32::from_rgb(160, 12, 36);
    pub const OFF: Color32 = Color32::from_rgb(58, 58, 58);
    pub const FOCUS: Color32 = Color32::from_rgb(240, 72, 96);
    pub const GOOD: Color32 = Color32::from_rgb(102, 187, 106);
    pub const WARN: Color32 = Color32::from_rgb(230, 184, 0);
    pub const BAD: Color32 = Color32::from_rgb(236, 76, 82);
    pub const NAV_HOVER: Color32 = Color32::from_rgb(25, 25, 25);
    pub const NAV_SEL: Color32 = Color32::from_rgb(32, 32, 32);
    pub const NAV_TEXT: Color32 = Color32::from_rgb(186, 186, 186);
    pub const NAV_HINT: Color32 = Color32::from_rgb(96, 96, 96);
    pub const BANNER_TEXT: Color32 = Color32::from_rgb(206, 206, 206);
    pub const KEYCAP: Color32 = Color32::from_rgb(80, 80, 80);
}
use ui_colors as c;

/// Point sizes of `launcher.ps1` as pixels at 96 DPI (egui scales by the screen's own).
fn pt(points: f32) -> f32 {
    points * 96.0 / 72.0
}
fn body() -> FontId {
    FontId::new(pt(9.75), FontFamily::Proportional)
}
fn title_font() -> FontId {
    FontId::new(pt(10.0), FontFamily::Proportional)
}
fn desc() -> FontId {
    FontId::new(pt(9.0), FontFamily::Proportional)
}
fn small() -> FontId {
    FontId::new(pt(8.25), FontFamily::Proportional)
}
fn strong() -> FontId {
    FontId::new(pt(9.0), FontFamily::Name("semibold".into()))
}
fn cond(points: f32) -> FontId {
    FontId::new(pt(points), FontFamily::Name("cond".into()))
}
fn head_font(points: f32) -> FontId {
    FontId::new(pt(points), FontFamily::Name("head".into()))
}
fn icon(points: f32) -> FontId {
    FontId::new(pt(points), FontFamily::Name("icons".into()))
}

/// The pages: id, text key, glyph.
const PAGES: [(&str, &str, char); 7] = [
    ("game", "tab_game", '\u{E7FC}'),
    ("display", "tab_display", '\u{E7F4}'),
    ("quality", "tab_quality", '\u{E91B}'),
    ("controls", "tab_controls", '\u{E962}'),
    ("advanced", "tab_advanced", '\u{E9E9}'),
    ("mods", "tab_mods", '\u{EA86}'),
    ("tools", "tab_tools", '\u{E90F}'),
];

/// The system fonts the launcher draws with (Segoe UI, Bahnschrift, Segoe's icons), egui's own
/// where one is missing; with `cjk`, Windows' Chinese fonts (Microsoft YaHei, JhengHei) behind
/// them, for the Chinese texts (Segoe UI has no Han characters). Loaded only then: 20 MB and more.
pub fn fonts(ctx: &egui::Context, cjk: bool) {
    let mut defs = egui::FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut load = |name: &str, files: &[&str]| -> bool {
        for f in files {
            if let Ok(bytes) = std::fs::read(dir.join(f)) {
                defs.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
                return true;
            }
        }
        false
    };
    let ui = load("segoe", &["segoeui.ttf"]);
    let semi = load("segoe-semibold", &["seguisb.ttf"]);
    let bahn = load("bahnschrift", &["bahnschrift.ttf"]);
    let icons = load("icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let mut fallback: Vec<String> = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if cjk {
        for (name, files) in [("jhenghei", ["msjh.ttc", "msjh.ttf"]), ("yahei", ["msyh.ttc", "msyh.ttf"])] {
            if load(name, &files) {
                fallback.insert(0, name.to_owned());
            }
        }
    }
    let with = |first: &[&str]| -> Vec<String> { first.iter().map(|s| (*s).to_owned()).chain(fallback.iter().cloned()).collect() };
    if ui {
        defs.families.insert(FontFamily::Proportional, with(&["segoe"]));
    }
    let semibold = if semi { with(&["segoe-semibold", "segoe"]) } else { with(&["segoe"]) };
    defs.families.insert(FontFamily::Name("semibold".into()), semibold.clone());
    defs.families.insert(FontFamily::Name("cond".into()), if bahn { with(&["bahnschrift"]) } else { semibold.clone() });
    defs.families.insert(FontFamily::Name("head".into()), if bahn { with(&["bahnschrift"]) } else { semibold });
    defs.families.insert(FontFamily::Name("icons".into()), if icons { with(&["icons"]) } else { fallback.clone() });
    ctx.set_fonts(defs);
}

/// The dark style: the window's colours on egui's widgets (text fields, lists, scroll bars).
pub fn style(ctx: &egui::Context) {
    ctx.global_style_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = c::PAGE;
        v.window_fill = c::CARD;
        v.extreme_bg_color = c::FIELD;
        v.override_text_color = Some(c::TEXT);
        v.selection.bg_fill = c::ACCENT;
        v.selection.stroke = Stroke::new(1.0, c::WHITE);
        v.widgets.inactive.weak_bg_fill = c::FIELD;
        v.widgets.inactive.bg_fill = c::FIELD;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, c::FIELD_LINE);
        v.widgets.inactive.corner_radius = CornerRadius::same(5);
        v.widgets.hovered.weak_bg_fill = c::FIELD_HOVER;
        v.widgets.hovered.bg_fill = c::FIELD_HOVER;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, c::FIELD_LINE);
        v.widgets.hovered.corner_radius = CornerRadius::same(5);
        v.widgets.active.weak_bg_fill = c::FIELD_DOWN;
        v.widgets.active.bg_fill = c::FIELD_DOWN;
        v.widgets.active.bg_stroke = Stroke::new(1.0, c::FOCUS);
        v.widgets.active.corner_radius = CornerRadius::same(5);
        v.widgets.open.weak_bg_fill = c::FIELD;
        v.widgets.open.bg_stroke = Stroke::new(1.0, c::FOCUS);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c::CARD_LINE);
        s.spacing.item_spacing = vec2(8.0, 4.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size = vec2(40.0, 32.0);
        s.text_styles.insert(egui::TextStyle::Body, body());
        s.text_styles.insert(egui::TextStyle::Button, body());
        s.text_styles.insert(egui::TextStyle::Small, small());
    });
}

/// The window's title bar dark, its caption the header's colour (Windows 10 20H1 and later).
fn dark_title_bar() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, IsWindowVisible};
    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: a window of this thread; attributes of four bytes.
        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                let on: u32 = 1;
                if DwmSetWindowAttribute(hwnd, 20, (&raw const on).cast(), 4) != 0 {
                    DwmSetWindowAttribute(hwnd, 19, (&raw const on).cast(), 4);
                }
                let caption: u32 = 0x000E_0E0E;
                DwmSetWindowAttribute(hwnd, 35, (&raw const caption).cast(), 4);
            }
        }
        1
    }
    // SAFETY: the windows of this thread, each given to `each`.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), 0) };
}

enum Check {
    Idle,
    Checking(Receiver<Result<Option<Release>, String>>),
    Latest,
    New(Release),
    Failed(String),
    Dev,
}

enum Work {
    Deps(Vec<deps::Set>),
    Update(Release),
    /// The shader cache's contents moved from the first folder into the second.
    MoveCache(PathBuf, PathBuf),
    /// OptiScaler (or MFG Unlocker) installed in `bin`; NVIDIA Streamline fetched first (`true`).
    OptiScaler(optiscaler::Part, bool),
}

struct Task {
    work: Work,
    progress: Progress,
    done: Receiver<Result<Vec<String>, String>>,
}

/// What an answer leads to.
enum Then {
    Nothing,
    /// The DLLs of a new folder.
    Deps(Vec<deps::Set>),
    /// The saves of a folder beside, copied in (`Some`) or declined.
    Saves(Option<PathBuf>),
    /// The last crash, reported (its crash and its time as shown).
    Report(services::Crash, String),
    /// The suggestion's changes, applied.
    Reco(Vec<(&'static str, String)>),
    /// PLAY again from its check number `n` (see [`App::play`]).
    Play(u8),
    /// This folder's game left running (`pids`), ended; then PLAY goes on.
    EndGame(Vec<u32>),
    /// NVIDIA's shader heap: its file shown (true) or declined; then PLAY goes on.
    NvHeap(bool),
    Update(Release),
    /// The shader cache's folder emptied.
    ClearCache(PathBuf),
    /// The shader cache's contents moved to the folder just chosen.
    MoveCache(PathBuf, PathBuf),
    Reset,
    /// The new launcher opened, this one closed (after an update).
    Relaunch,
    /// Windows' Performance Options opened (its Advanced tab has the page file).
    VirtualMemory,
    /// OptiScaler (or MFG Unlocker) downloaded and installed (the Mods page).
    OptiScaler(optiscaler::Part),
}

/// A question or a note, shown in the launcher's own window. Not Windows' message box:
/// called inside a frame, its box never showed (it waits for an idle queue the window's paint
/// never leaves) while it held the window, so that nothing took a click.
struct Dialog {
    text: String,
    kind: Kind,
    ask: Ask,
    yes: Then,
    no: Then,
}

pub struct App {
    root: Root,
    lang: Lang,
    s: Settings,
    saved: Settings,
    has_nvidia: bool,
    has_intel_mfg: bool,
    hw: Option<Hardware>,
    hw_rx: Option<Receiver<Hardware>>,
    page: usize,
    frames: u32,
    check: Check,
    task: Option<Task>,
    cache_mb: Option<u64>,
    reco_pending_first: bool,
    lang_arg: Option<String>,
    /// The questions and notes waiting, the first one shown.
    dialogs: VecDeque<Dialog>,
    /// The folder picker's answer, while it is open (on a thread of its own).
    /// A folder dialog's answer, and the setting it is for (`game_dir`, `cache_dir`).
    folder_rx: Option<(Receiver<Option<PathBuf>>, &'static str)>,
    /// The Mods page's list, read when the page is shown (again after a change or Refresh).
    mods_view: Option<ModsView>,
}

/// What the Mods page shows of the mods folders.
#[derive(Clone, Default)]
struct ModsView {
    dirs: Vec<PathBuf>,
    list: Vec<mods::Mod>,
    /// The mods the last game's `play.log` says did not load.
    failures: Vec<mods::Failure>,
    /// OptiScaler in `bin`, as the launcher installed it.
    opti: optiscaler::State,
}

impl App {
    pub fn new(root: Root, lang_arg: Option<String>, page_arg: Option<usize>) -> App {
        let first_open = !root.ini().is_file();
        let s = Settings::load(&root.ini());
        let lang = Self::lang_of(lang_arg.as_deref().unwrap_or(s.get("ui_language")));
        let page = page_arg.filter(|&p| p < PAGES.len()).unwrap_or_else(|| PAGES.iter().position(|p| p.0 == s.get("last_tab")).unwrap_or(0));
        let layer = root.layer.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(system::hardware(layer.as_ref()));
        });
        let check = if !root.packaged { Check::Dev } else { Check::Idle };
        App {
            saved: s.clone(),
            s,
            lang,
            has_nvidia: system::has_nvidia(),
            has_intel_mfg: system::has_intel_mfg(),
            hw: None,
            hw_rx: Some(rx),
            page,
            frames: 0,
            check,
            task: None,
            cache_mb: None,
            reco_pending_first: first_open,
            lang_arg,
            dialogs: VecDeque::new(),
            folder_rx: None,
            mods_view: None,
            root,
        }
    }

    /// Whether the launcher speaks Chinese, so that the fonts carry Han characters.
    pub fn chinese(&self) -> bool {
        matches!(self.lang, Lang::ZhCn | Lang::ZhTw)
    }

    fn lang_of(code: &str) -> Lang {
        Lang::from_code(code).unwrap_or_else(|| {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
            // SAFETY: a plain query.
            Lang::from_windows(unsafe { GetUserDefaultUILanguage() })
        })
    }

    fn t(&self, key: &str) -> &'static str {
        text(self.lang, key)
    }

    /// A note (OK) shown after the ones before it.
    fn say(&mut self, text: impl Into<String>, kind: Kind) {
        self.say_then(text, kind, Then::Nothing);
    }

    fn say_then(&mut self, text: impl Into<String>, kind: Kind, then: Then) {
        self.dialogs.push_back(Dialog { text: text.into(), kind, ask: Ask::Ok, yes: then, no: Then::Nothing });
    }

    /// A question: `yes` follows a Yes, nothing a No.
    fn ask(&mut self, text: impl Into<String>, kind: Kind, yes: Then) {
        self.ask_or(text, kind, yes, Then::Nothing);
    }

    fn ask_or(&mut self, text: impl Into<String>, kind: Kind, yes: Then, no: Then) {
        self.dialogs.push_back(Dialog { text: text.into(), kind, ask: Ask::YesNo, yes, no });
    }

    /// The first dialog waiting, over the window (which takes nothing else meanwhile); what
    /// its answer leads to once answered. Enter is Yes (OK), Escape No, as Windows' box had.
    fn show_dialog(&mut self, ctx: &egui::Context) -> Option<Then> {
        let d = self.dialogs.front()?;
        let (yes_label, no_label) = match d.ask {
            Ask::Ok => (self.t("b_ok"), None),
            Ask::YesNo => (self.t("b_yes"), Some(self.t("b_no"))),
        };
        let (mark, color) = match d.kind {
            Kind::Info => ("i", c::SUB),
            Kind::Question => ("?", c::SUB),
            Kind::Warning => ("!", Color32::from_rgb(232, 170, 60)),
            Kind::Error => ("!", c::ACCENT),
        };
        let mut answer = None;
        let frame = egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::CARD_LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(20));
        let shown = egui::Modal::new(egui::Id::unique("dialog")).frame(frame).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
            let w = (ctx.content_rect().width() - 120.0).clamp(280.0, 560.0);
            ui.set_width(w);
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(mark).font(head_font(22.0)).color(color));
                ui.add_space(10.0);
                ui.add(egui::Label::new(RichText::new(&d.text).font(body()).color(c::TEXT)).wrap());
            });
            ui.add_space(16.0);
            // As tall as the buttons (a layout of its own would take the height left).
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), Layout::right_to_left(Align::Center), |ui| {
                if let Some(no) = no_label
                    && button(ui, no, false, 96.0, 32.0).clicked()
                {
                    answer = Some(false);
                }
                ui.add_space(8.0);
                if button(ui, yes_label, true, 96.0, 32.0).clicked() {
                    answer = Some(true);
                }
            });
        });
        if answer.is_none() {
            let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if enter {
                answer = Some(true);
            } else if shown.should_close() && !shown.backdrop_response.clicked() {
                // Escape (a click beside the box does not answer it).
                answer = Some(d.ask == Ask::Ok);
            }
        }
        let yes = answer?;
        let d = self.dialogs.pop_front()?;
        Some(if yes { d.yes } else { d.no })
    }

    /// What an answer leads to.
    fn run(&mut self, then: Then, ctx: &egui::Context) {
        match then {
            Then::Nothing => {}
            Then::Deps(sets) => self.start_task(Work::Deps(sets)),
            Then::Saves(None) => self.s.set("saves_import", "declined"),
            Then::Saves(Some(folder)) => self.import_saves(&folder),
            Then::Report(crash, when) => self.report(&crash, &when),
            Then::Reco(changes) => {
                for (k, v) in changes {
                    self.s.set(k, v);
                }
            }
            Then::Play(n) => self.play(ctx, n),
            Then::EndGame(pids) => {
                let left = paths::end_processes(&pids);
                if left.is_empty() {
                    self.play(ctx, 4);
                } else {
                    self.say(self.t("m_running_stuck").to_owned(), Kind::Error);
                }
            }
            Then::NvHeap(show) => {
                if show {
                    let cmd = self.root.dir.join("nvidia-shader-heap.cmd");
                    if cmd.is_file() {
                        paths::show_in_folder(&cmd);
                    } else {
                        paths::open(&self.root.dir.display().to_string());
                    }
                } else {
                    self.s.set("nv_heap", "declined");
                }
                self.play(ctx, 5);
            }
            Then::Update(rel) => {
                if paths::game_running() {
                    self.say(fmt(self.t("m_update_bad"), &[self.t("m_close_game")]), Kind::Warning);
                } else {
                    self.start_task(Work::Update(rel));
                }
            }
            Then::ClearCache(dir) => {
                services::clear_cache(&dir);
                self.cache_mb = None;
            }
            Then::MoveCache(from, to) => {
                if paths::game_running() {
                    self.say(self.t("m_close_game"), Kind::Warning);
                } else {
                    self.start_task(Work::MoveCache(from, to));
                }
            }
            Then::Reset => {
                let dir = self.s.get("game_dir").to_owned();
                self.s.reset(&dir);
            }
            Then::VirtualMemory => {
                let _ = std::process::Command::new("SystemPropertiesPerformance.exe").spawn();
            }
            Then::OptiScaler(part) => {
                if paths::game_running() {
                    self.say(self.t("m_close_game"), Kind::Warning);
                } else {
                    // OptiScaler takes DLSS frame generation's inputs through Streamline: fetched with it.
                    let streamline = part == optiscaler::Part::OptiScaler && !play::has_streamline(self.root.layer.as_ref());
                    self.start_task(Work::OptiScaler(part, streamline));
                }
            }
            Then::Relaunch => {
                let _ = self.s.save(&self.root.ini());
                self.saved = self.s.clone();
                let _ = std::process::Command::new(self.root.dir.join(paths::LAUNCHER_EXE)).current_dir(&self.root.dir).spawn();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn num(&self, v: &str) -> String {
        if self.lang.decimal_comma() { v.replace('.', ",") } else { v.to_owned() }
    }

    fn game_state(&self) -> GameExe {
        paths::game_exe(self.s.get("game_dir"))
    }

    fn ok(&self) -> bool {
        let layer = self.root.layer.as_ref();
        layer.is_some() && play::has_agility(layer) && self.game_state() == GameExe::Ok
    }

    fn start_check(&mut self) {
        if !self.root.packaged {
            self.check = Check::Dev;
            return;
        }
        let (tx, rx) = channel();
        let tests = self.s.on("update_tests");
        std::thread::spawn(move || {
            let r = if tests { update::latest_with_tests() } else { update::latest() };
            let _ = tx.send(r.map_err(|e| e.to_string()));
        });
        self.check = Check::Checking(rx);
    }

    /// The work of the first frames: the window's title bar, the saves of a folder beside, the
    /// last crash, the update check.
    fn first_frames(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        if self.frames == 2 {
            dark_title_bar();
            update::tidy(&self.root);
        }
        if self.frames != 3 {
            return;
        }
        self.offer_deps();
        self.offer_saves();
        self.offer_crash();
        if self.s.get("update_check") == "on" {
            self.start_check();
        }
        ctx.request_repaint();
    }

    /// No Agility SDK in this folder (a new one): the DLLs from their sources, all at once.
    fn offer_deps(&mut self) {
        let layer = self.root.layer.as_ref();
        if layer.is_none() || play::has_agility(layer) {
            return;
        }
        let mut sets = vec![deps::Set::Agility];
        if !play::has_fsr(layer) {
            sets.push(deps::Set::Fsr);
        }
        if self.has_nvidia && !play::has_dlss(layer) {
            sets.push(deps::Set::Dlss);
        }
        self.ask(self.t("m_deps_first"), Kind::Question, Then::Deps(sets));
    }

    fn offer_saves(&mut self) {
        if self.s.get("saves_import") != "ask" {
            return;
        }
        let Some((folder, count, newest)) = services::other_saves(&self.root) else { return };
        let ask = fmt(self.t("m_saves_found"), &[&folder.display().to_string(), &count.to_string(), &paths::local_time(newest)]);
        self.ask_or(ask, Kind::Question, Then::Saves(Some(folder)), Then::Saves(None));
    }

    fn import_saves(&mut self, folder: &std::path::Path) {
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        let Some(layer) = self.root.layer.clone() else { return };
        let code = services::robocopy(&folder.join("data"), &layer.home.join("data"), &["/E"]);
        if code >= 8 {
            self.say(fmt(self.t("m_saves_failed"), &[&format!("robocopy {code}")]), Kind::Warning);
            return;
        }
        self.s.set("saves_import", "done");
        self.say(self.t("m_saves_copied"), Kind::Info);
    }

    fn offer_crash(&mut self) {
        let Some(crash) = services::last_crash(self.root.layer.as_ref()) else { return };
        if self.s.get("crash_seen").parse::<i64>().unwrap_or(0) >= crash.when {
            return;
        }
        // Kept at once: a launcher closed by force or by a crash would ask about it again.
        self.s.set("crash_seen", crash.when.to_string());
        let _ = self.s.save(&self.root.ini());
        self.saved = self.s.clone();
        let mut what = crash.what.clone();
        if what.chars().count() > 300 {
            what = what.chars().take(300).collect::<String>() + "...";
        }
        let when = paths::local_time(crash.when);
        let ask = fmt(self.t("m_crash_found"), &[&when, &what]);
        self.ask(ask, Kind::Warning, Then::Report(crash, when));
    }

    fn report(&mut self, crash: &services::Crash, when: &str) {
        let Some(layer) = self.root.layer.clone() else { return };
        let zip = services::log_zip(&layer);
        if zip.is_none() {
            self.say(self.t("m_no_zip"), Kind::Warning);
        }
        let hw = self.hw.clone().unwrap_or_else(|| system::hardware(Some(&layer)));
        let url = services::report_url(crash, &self.root.version, &hw.gpu, hw.vram_gb, hw.ram_gb, when, zip.as_deref());
        paths::open(&url);
    }

    /// The suggestion against the choices now; applied if the player says so. `first`: the
    /// folder's first open (asked once, and only when something would change).
    /// Offers the suggestion for this PC: `first` at the first start and when the suggestion
    /// changed since the one this launcher's settings saw (`again`), asked from the Game page
    /// otherwise. Only the first and the asked one say when nothing would change.
    fn recommend(&mut self, first: bool, again: bool) {
        let Some(hw) = self.hw.clone() else { return };
        let mut lines = Vec::new();
        let mut changes = Vec::new();
        for (key, want) in system::recommendation(&hw) {
            let now = self.s.get(key).to_owned();
            if now != want {
                let name = match key {
                    "resolution" => self.t("resolution"),
                    "upscaler" => self.t("upscaler"),
                    "frame_rate" => self.t("rate"),
                    "console" => self.t("console"),
                    "stream_budget" => self.t("budget"),
                    "frame_generation" => self.t("framegen"),
                    "texture_upgrades" => self.t("upgrades"),
                    _ => self.t("texture"),
                };
                lines.push(format!("{name}: {}  ->  {}", self.label_of(key, &now), self.label_of(key, &want)));
                changes.push((key, want));
            }
        }
        if hw.ram_gb > 0.0 && hw.ram_gb < 15.5 {
            lines.push(self.t("reco_ram").to_owned());
        }
        let pc = format!("{}, {:.0} GB", hw.gpu, hw.vram_gb);
        if changes.is_empty() {
            if !first && !again {
                self.say(fmt(self.t("m_reco_same"), &[&pc]), Kind::Info);
            }
            return;
        }
        let key = if again {
            "m_reco_new"
        } else if first {
            "m_reco_first"
        } else {
            "m_reco"
        };
        self.ask(fmt(self.t(key), &[&pc, &lines.join("\n")]), Kind::Question, Then::Reco(changes));
    }

    /// The label a picker shows for `value` of `key`.
    fn label_of(&self, key: &str, value: &str) -> String {
        let (values, labels) = self.choices(key);
        values.iter().position(|v| v == value).map_or_else(|| value.to_owned(), |i| labels[i].clone())
    }

    /// A picker's values and labels.
    fn choices(&self, key: &str) -> (Vec<String>, Vec<String>) {
        let t = |k| self.t(k).to_owned();
        let pairs: Vec<(String, String)> = match key {
            "console" => vec![("series-x".into(), t("v_series_x")), ("series-s".into(), t("v_series_s"))],
            "language" => [
                ("auto", t("v_lang_auto")),
                ("en", "English".into()),
                ("pt-BR", "Português (Brasil)".into()),
                ("es", "Español".into()),
                ("de", "Deutsch".into()),
                ("fr", "Français".into()),
                ("pl", "Polski".into()),
                ("tr", "Türkçe".into()),
                ("zh-CN", "中文 (简体)".into()),
                ("zh-TW", "中文 (繁體)".into()),
            ]
            .into_iter()
            .map(|(v, l)| (v.to_owned(), l))
            .collect(),
            "prompts" => vec![("auto".into(), t("v_prompts_auto")), ("xbox".into(), t("v_xbox")), ("playstation".into(), t("v_playstation")), ("keys".into(), t("v_keys"))],
            "window_mode" => vec![("borderless".into(), t("v_borderless")), ("fullscreen".into(), t("v_fullscreen")), ("windowed".into(), t("v_windowed"))],
            // The monitors of the desktop: the primary first (Windows' own choice), then each by
            // its number, size and name.
            "monitor" => {
                let all = system::displays();
                let mut v = vec![("primary".to_owned(), t("v_mon_primary"))];
                for (i, d) in all.iter().enumerate() {
                    let mut label = fmt(&t("v_mon_n"), &[&(i + 1).to_string(), &d.width.to_string(), &d.height.to_string(), &d.hz.to_string()]);
                    if !d.name.is_empty() {
                        label = format!("{label}, {}", d.name);
                    }
                    if d.primary {
                        label = format!("{label} ({})", t("v_mon_is_primary"));
                    }
                    v.push((d.device.clone(), label));
                }
                v
            }
            "resolution" => {
                // On a monitor that is not 16:9 (ultrawide), the sizes of its own shape come
                // first, as full screen; the others keep their shape with black bars.
                let aspect = |s: &str| {
                    let (w, h) = s.split_once('x').unwrap_or(("16", "9"));
                    w.parse::<f64>().unwrap_or(16.0) / h.parse::<f64>().unwrap_or(9.0).max(1.0)
                };
                let screen = self
                    .hw
                    .as_ref()
                    .filter(|h| h.screen_w > 0 && h.screen_h > 0)
                    .map(|h| f64::from(h.screen_w) / f64::from(h.screen_h))
                    .filter(|a| (a - 16.0 / 9.0).abs() > 0.05);
                let mut sizes: Vec<&str> = RES_SIZES.to_vec();
                if let Some(a) = screen {
                    sizes.sort_by_key(|s| (aspect(s) - a).abs() >= 0.05);
                }
                // The monitor's own size, whatever it is (2560x1600, 5120x2160), where the game
                // takes it: always full screen.
                let monitor = system::monitor_resolution(self.s.get("monitor"))
                    .map(|m| ("monitor".to_owned(), fmt(&t("v_res_monitor"), &[&m.replace('x', " × ")])));
                std::iter::once(("default".to_owned(), t("v_res_default")))
                    .chain(monitor)
                    .chain(sizes.into_iter().map(|s| {
                        let shape = match s {
                            "3840x2160" => " (4K)",
                            "5120x2160" | "3840x1600" | "3440x1440" | "2560x1080" => " (21:9)",
                            "5120x1440" | "3840x1080" => " (32:9)",
                            _ => "",
                        };
                        let fit = match screen {
                            Some(a) if (aspect(s) - a).abs() < 0.05 => format!(", {}", t("v_res_full")),
                            Some(_) => format!(", {}", t("v_res_bars")),
                            None => String::new(),
                        };
                        (s.to_owned(), format!("{}{shape}{fit}", s.replace('x', " × ")))
                    }))
                    .collect()
            }
            "frame_rate" => ["30", "40", "60"].iter().map(|v| ((*v).to_owned(), format!("{v} FPS"))).collect(),
            "upscaler" => {
                let mut v = Vec::new();
                if self.has_nvidia {
                    for m in ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"] {
                        let key = format!("v_dlss_{}", m.replace(' ', "_"));
                        v.push((format!("dlss {m}"), self.t(&key).to_owned()));
                    }
                }
                for m in ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"] {
                    let key = format!("v_fsr_{}", m.replace(' ', "_"));
                    v.push((format!("fsr {m}"), self.t(&key).to_owned()));
                }
                v.push(("game taa".into(), t("v_game_taa")));
                v
            }
            "fsr_version" => vec![("newest".into(), t("v_newest")), ("3.1".into(), "FSR 3.1".into())],
            "sharpening" => {
                let mut v = vec![("default".to_owned(), t("v_sharp_default")), ("off".to_owned(), t("v_off_f"))];
                for x in ["0.2", "0.4", "0.6", "0.8"] {
                    v.push((x.to_owned(), self.num(x)));
                }
                v.push(("1".to_owned(), format!("1 ({})", t("v_max"))));
                v
            }
            "fg_backend" => vec![("ngx".into(), t("v_fg_clancy")), ("streamline".into(), "NVIDIA Streamline".into())],
            "frame_generation" => {
                let mut v = vec![
                    ("off".to_owned(), t("v_off_f")),
                    ("fsr 2x".to_owned(), "FSR 2×".to_owned()),
                    ("mvfg 2x".to_owned(), "MVFG 2×".to_owned()),
                    ("mvfg 3x".to_owned(), "MVFG 3×".to_owned()),
                    ("mvfg 4x".to_owned(), "MVFG 4×".to_owned()),
                ];
                // On RTX 40 and 50 cards NVIDIA's own frame generation is the recommended one (it
                // runs on their hardware); Intel XeSS on every other card (1.7.2).
                let rtx = self.hw.as_ref().and_then(|h| system::rtx_series(&h.gpu)).unwrap_or(0);
                let dlss_first = self.has_nvidia && rtx >= 4;
                if self.has_nvidia {
                    // 3x and 4x: NVIDIA's multi frame generation, RTX 50 cards' own (the driver's
                    // DLSSG.MultiFrameCountMax; the layer keeps to it on any other card).
                    let most: &[&str] = if rtx >= 5 { &["2", "3", "4"] } else { &["2"] };
                    let note = if dlss_first { format!(" ({})", t("v_recommended")) } else { String::new() };
                    for &n in most {
                        v.push((format!("dlss {n}x"), format!("DLSS {n}×{note}")));
                    }
                }
                if play::has_xess(self.root.layer.as_ref()) {
                    // 3x and 4x are Intel's on its own cards only; elsewhere the library gives 2x.
                    let most: &[&str] = if self.has_intel_mfg { &["2", "3", "4"] } else { &["2"] };
                    // The recommended frame generation but on RTX 40 and 50 cards (the user, 1.7.1-1.7.2).
                    let note = if dlss_first { String::new() } else { format!(" ({})", t("v_recommended")) };
                    for &n in most {
                        v.push((format!("xess {n}x"), format!("Intel XeSS {n}×{note}")));
                    }
                }
                v
            }
            "texture_detail" => vec![("full".into(), t("v_full")), ("1 level down".into(), t("v_1down")), ("2 levels down".into(), t("v_2down"))],
            "stream_budget" => std::iter::once(("default".to_owned(), t("v_default")))
                .chain(["3977", "3500", "3000", "2800", "2500", "2200"].iter().map(|v| ((*v).to_owned(), format!("{v} MB"))))
                .collect(),
            "texture_upgrades" => std::iter::once(("default".to_owned(), t("v_upgrades_default")))
                .chain(["10", "20", "40"].iter().map(|v| ((*v).to_owned(), (*v).to_owned())))
                .collect(),
            "input" => vec![("auto".into(), t("v_auto")), ("mnk".into(), t("v_mnk")), ("pad".into(), t("v_pad"))],
            "mouse_sens" => ["0.5", "0.75", "1.0", "1.25", "1.5", "2.0"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "1.0" { format!("{} ({})", self.num(v), t("v_sens_default")) } else { self.num(v) }))
                .collect(),
            "audio_lock" => vec![("auto".into(), t("v_auto")), ("on".into(), t("v_on")), ("off".into(), t("v_off"))],
            "pipeline_wait" => vec![("off".into(), t("v_off_f")), ("4".into(), "4 ms".into()), ("8".into(), "8 ms".into()), ("16".into(), "16 ms".into())],
            _ => Vec::new(),
        };
        pairs.into_iter().unzip()
    }

    // ---- PLAY ----

    /// PLAY from its check `from` on: 0 the game's file, 1 the memory, 2 the Agility SDK, 3
    /// a game already running, 4 NVIDIA's shader heap, 5 the start. A question stops it; its
    /// Yes goes on from the next check.
    fn play(&mut self, ctx: &egui::Context, from: u8) {
        let Some(layer) = self.root.layer.clone() else { return };
        if from == 0 {
            match self.game_state() {
                GameExe::Ok => {}
                other => {
                    self.page = 0;
                    let msg = match other {
                        GameExe::Empty(n) => fmt(self.t("m_game_empty"), &[&paths::format_bytes(n)]),
                        GameExe::Cloud => self.t("m_game_cloud").to_owned(),
                        _ => self.t("m_folder").to_owned(),
                    };
                    self.say(msg, Kind::Warning);
                    return;
                }
            }
        }
        if from <= 1
            && self.s.on("memory_check")
            && let Some((w, block)) = system::memory_check(self.lang)
        {
            // Under 32 GB the game runs out of memory for sure: not started; Windows' page file
            // settings offered (Tools, Memory check turns the check off).
            if block {
                self.ask(w, Kind::Error, Then::VirtualMemory);
            } else {
                self.ask(w, Kind::Warning, Then::Play(2));
            }
            return;
        }
        if from <= 2 && !play::has_agility(Some(&layer)) {
            self.page = 0;
            self.ask(self.t("m_agility"), Kind::Warning, Then::Play(3));
            return;
        }
        if from <= 3 {
            let here = paths::game_processes_of(&layer.exe);
            if !here.is_empty() {
                self.ask(self.t("m_running_here"), Kind::Warning, Then::EndGame(here));
                return;
            }
            if paths::game_running() {
                self.ask(self.t("m_running"), Kind::Warning, Then::Play(4));
                return;
            }
        }
        if from <= 4 && self.nv_heap(&layer) {
            return;
        }
        // The first start of a version that translates many shaders again (`clancy.exe
        // shader-key`, the translator's version the shader cache keys on): said once.
        if from <= 5
            && let Some(key) = play::shader_key(&layer)
            && self.s.get("shaders_seen") != key.version
        {
            let notice = play::shaders_notice(self.s.get("shaders_seen"), &key);
            self.s.set("shaders_seen", &key.version);
            if notice {
                self.say_then(self.t("m_shaders"), Kind::Info, Then::Play(6));
                return;
            }
        }
        // Resizable BAR off: said once (the Status panel keeps it); the game starts all the same.
        // Only when the card's own BAR is off: on with no way to map it is no BIOS matter.
        if from <= 6
            && self.hw.as_ref().is_some_and(|h| h.rebar == Some(false) && h.bar == Some(false) && !h.bar_none)
            && self.s.get("rebar_seen").is_empty()
        {
            self.s.set("rebar_seen", "1");
            self.say_then(fmt(self.t("m_rebar"), &[self.t("rebar_tip")]), Kind::Info, Then::Play(7));
            return;
        }
        let _ = self.s.save(&self.root.ini());
        self.saved = self.s.clone();
        match play::start(&self.s, &layer) {
            Ok(()) => {
                if self.s.on("close_on_play") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => {
                self.say(fmt(self.t("m_failed"), &[&e.to_string()]), Kind::Error);
            }
        }
    }

    /// NVIDIA's shader heap for `clancy.exe`: asked about while it is under 1 GB (and once more
    /// after a crash with the card stopped, where it was declined). Once set it is read again
    /// at each start: installing or changing the NVIDIA driver drops the profile, and the heap
    /// is back at 512 MB with nothing said before the game. Never blocks the start: true when
    /// it asks, the start going on from either answer.
    fn nv_heap(&mut self, layer: &crate::paths::Layer) -> bool {
        let mut again = false;
        if self.s.get("nv_heap") == "declined"
            && let Some(crash) = services::last_crash(Some(layer))
            && services::is_gpu_crash(&crash.what)
            && self.s.get("nv_heap_crash").parse::<i64>().unwrap_or(0) < crash.when
        {
            self.s.set("nv_heap_crash", crash.when.to_string());
            again = true;
        }
        let lost = self.s.get("nv_heap") == "done";
        if (self.s.get("nv_heap") != "ask" && !lost && !again) || !self.has_nvidia {
            return false;
        }
        let Some(mb) = services::nv_heap_mb(layer) else { return false };
        if mb >= 1024 {
            self.s.set("nv_heap", "done");
            return false;
        }
        // Set before and gone now: asked as at first ("No" declines it, as there).
        self.s.set("nv_heap", "ask");
        let first = if again {
            "m_nv_heap_crash"
        } else if lost {
            "m_nv_heap_lost"
        } else {
            ""
        };
        let ask = if first.is_empty() { self.t("m_nv_heap").to_owned() } else { format!("{}\n\n{}", self.t(first), self.t("m_nv_heap")) };
        self.ask_or(ask, Kind::Info, Then::NvHeap(true), Then::NvHeap(false));
        true
    }

    // ---- background work ----

    fn start_task(&mut self, work: Work) {
        if self.task.is_some() {
            return;
        }
        let Some(layer) = self.root.layer.clone() else { return };
        let progress: Progress = Arc::new(Mutex::new(String::new()));
        let (tx, rx) = channel();
        let p = progress.clone();
        let root = self.root.clone();
        // Said after a download that never reached its server (a network or provider blocking it).
        let blocked = self.t("m_net_blocked").to_owned();
        let told = move |e: anyhow::Error| if clancy_net::unreachable(&e) { format!("{e:#}\n\n{blocked}") } else { format!("{e:#}") };
        match &work {
            Work::Deps(sets) => {
                let sets = sets.clone();
                std::thread::spawn(move || {
                    let mut lines = Vec::new();
                    for set in sets {
                        match deps::install(&layer.bin, set, &p) {
                            Ok(mut done) => lines.append(&mut done),
                            Err(e) => {
                                let _ = tx.send(Err(format!("{}{}", lines.iter().map(|l| format!("{l}
")).collect::<String>(), told(e))));
                                return;
                            }
                        }
                    }
                    let _ = tx.send(Ok(lines));
                });
            }
            Work::Update(release) => {
                let release = release.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(update::install(&root, &release, &p).map(|()| Vec::new()).map_err(told));
                });
            }
            Work::MoveCache(from, to) => {
                let (from, to) = (from.clone(), to.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(paths::move_cache(&from, &to, &p).map(|()| Vec::new()).map_err(|e| e.to_string()));
                });
            }
            Work::OptiScaler(part, streamline) => {
                let (part, streamline) = (*part, *streamline);
                std::thread::spawn(move || {
                    let mut lines = Vec::new();
                    if streamline {
                        match deps::install(&layer.bin, deps::Set::Streamline, &p) {
                            Ok(mut done) => lines.append(&mut done),
                            Err(e) => {
                                let _ = tx.send(Err(told(e)));
                                return;
                            }
                        }
                    }
                    let result = optiscaler::install(&layer.bin, part, &p).map(|mut done| {
                        lines.append(&mut done);
                        lines
                    });
                    let _ = tx.send(result.map_err(told));
                });
            }
        }
        self.task = Some(Task { work, progress, done: rx });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.hw_rx
            && let Ok(hw) = rx.try_recv()
        {
            self.hw = Some(hw);
            self.hw_rx = None;
            if self.reco_pending_first {
                self.reco_pending_first = false;
                self.s.set("reco_version", system::RECO_VERSION);
                self.recommend(true, false);
            } else if self.s.get("reco_version") != system::RECO_VERSION {
                // A launcher updated past a change of the suggestion: offered once again.
                self.s.set("reco_version", system::RECO_VERSION);
                self.recommend(false, true);
            }
        }
        if let Check::Checking(rx) = &self.check
            && let Ok(r) = rx.try_recv()
        {
            let mine = update::order_of(&self.root.version);
            self.check = match r {
                Ok(Some(rel)) if mine.is_some_and(|m| rel.order > m) => Check::New(rel),
                Ok(_) => Check::Latest,
                Err(e) => Check::Failed(e),
            };
        }
        let finished = self.task.as_ref().and_then(|t| t.done.try_recv().ok());
        if let Some(result) = finished {
            let task = self.task.take();
            match (task.map(|t| t.work), result) {
                (Some(Work::Update(rel)), Ok(_)) => {
                    self.say_then(fmt(self.t("m_update_done"), &[&rel.version_text()]), Kind::Info, Then::Relaunch);
                }
                (Some(Work::Update(_)), Err(e)) => {
                    self.say(fmt(self.t("m_update_bad"), &[&e]), Kind::Warning);
                }
                (Some(Work::Deps(_)), Err(e)) => {
                    self.say(e, Kind::Warning);
                }
                (Some(Work::MoveCache(_, to)), Ok(_)) => {
                    self.cache_mb = None;
                    self.say(fmt(self.t("m_cache_moved"), &[&to.display().to_string()]), Kind::Info);
                }
                (Some(Work::MoveCache(..)), Err(e)) => {
                    self.cache_mb = None;
                    self.say(fmt(self.t("m_cache_move_bad"), &[&e]), Kind::Warning);
                }
                (Some(Work::OptiScaler(part, _)), result) => {
                    self.mods_view = None;
                    match (part, result) {
                        (optiscaler::Part::OptiScaler, Ok(_)) => self.say(fmt(self.t("m_os_done"), &[optiscaler::VERSION]), Kind::Info),
                        (optiscaler::Part::Unlocker, Ok(_)) => self.say(fmt(self.t("m_mfg_done"), &[optiscaler::UNLOCKER_VERSION]), Kind::Info),
                        (_, Err(e)) => self.say(fmt(self.t("m_os_failed"), &[&e]), Kind::Warning),
                    }
                }
                (Some(Work::Deps(_)), Ok(lines)) => {
                    self.say(fmt(self.t("m_deps_done"), &[&lines.join("
")]), Kind::Info);
                }
                _ => {}
            }
        }
        if let Some((rx, key)) = &self.folder_rx
            && let Ok(picked) = rx.try_recv()
        {
            let key = *key;
            self.folder_rx = None;
            match (picked, key) {
                (Some(p), "cache_dir") => self.cache_folder_chosen(p),
                (Some(p), _) => self.s.set("game_dir", p.display().to_string().trim_end_matches('\\')),
                (None, _) => {}
            }
        }
        if self.task.is_some() || matches!(self.check, Check::Checking(_)) || self.hw_rx.is_some() || self.folder_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    fn on_update(&mut self) {
        let Check::New(rel) = &self.check else {
            self.start_check();
            return;
        };
        let rel = rel.clone();
        let bytes = clancy_net::size(&rel.zip_url()).unwrap_or(18 << 20);
        let mb = ((bytes as f64) / f64::from(1u32 << 20)).round().max(1.0);
        let ask = fmt(self.t("m_update"), &[&self.root.version, &rel.version_text(), &format!("{mb:.0}")]);
        self.ask(ask, Kind::Question, Then::Update(rel));
    }

    fn keys(&mut self, ctx: &egui::Context) -> bool {
        let mut play = false;
        ctx.input(|i| {
            if i.modifiers.ctrl && !i.modifiers.alt {
                let keys = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7];
                for (n, k) in keys.iter().enumerate() {
                    if i.key_pressed(*k) {
                        self.page = n;
                    }
                }
                if i.key_pressed(egui::Key::PageDown) {
                    self.page = (self.page + 1) % PAGES.len();
                }
                if i.key_pressed(egui::Key::PageUp) {
                    self.page = (self.page + PAGES.len() - 1) % PAGES.len();
                }
            } else if i.key_pressed(egui::Key::Enter) && !i.modifiers.any() {
                play = true;
            }
        });
        play && !egui::Popup::is_any_open(ctx) && self.task.is_none() && self.dialogs.is_empty() && self.folder_rx.is_none()
    }
}

// ---- widgets ----

fn paint_text(ui: &egui::Ui, pos: egui::Pos2, anchor: Align2, s: &str, font: FontId, color: Color32) -> Rect {
    ui.painter().text(pos, anchor, s, font, color)
}

/// A section heading (upper case, dim).
fn head(ui: &mut egui::Ui, s: &str, first: bool) {
    if !first {
        ui.add_space(12.0);
    }
    ui.add_space(4.0);
    ui.label(RichText::new(s.to_uppercase()).font(cond(11.5)).color(c::SUB));
    ui.add_space(2.0);
}

/// A card: the title and its note on the left, the control on the right.
fn card(ui: &mut egui::Ui, title: &str, note: &str, enabled: bool, control: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(c::CARD)
        .stroke(Stroke::new(1.0, c::CARD_LINE))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().shrink_left().spacing(24.0).show(
                ui,
                |ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).font(title_font()).color(if enabled { c::TEXT } else { c::DIM }));
                        if !note.is_empty() {
                            ui.add(egui::Label::new(RichText::new(note).font(desc()).color(c::SUB)).wrap());
                        }
                    });
                },
                |ui| {
                    ui.add_enabled_ui(enabled, control);
                },
            );
        });
    ui.add_space(4.0);
}

/// An on/off switch (42 x 22) with "On"/"Off" beside it; true when it changed.
fn toggle(ui: &mut egui::Ui, value: &mut bool, on: &str, off: &str) -> bool {
    let enabled = ui.is_enabled();
    let word = if *value { on } else { off };
    let word_w = ui.fonts_mut(|f| f.layout_no_wrap(on.to_owned(), body(), c::TEXT).size().x.max(f.layout_no_wrap(off.to_owned(), body(), c::TEXT).size().x));
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0 + 12.0 + word_w + 4.0, 30.0), Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }
    let sw = Rect::from_min_size(pos2(rect.right() - 3.0 - 42.0, rect.center().y - 11.0), vec2(42.0, 22.0));
    let hover = resp.hovered();
    let p = ui.painter();
    if !enabled {
        p.rect_filled(sw, CornerRadius::same(11), c::FIELD_OFF);
        p.rect_stroke(sw, CornerRadius::same(11), Stroke::new(1.5, c::CARD_LINE), StrokeKind::Inside);
    } else if *value {
        p.rect_filled(sw, CornerRadius::same(11), if hover { c::ACCENT_HOVER } else { c::ACCENT });
    } else {
        p.rect_stroke(sw, CornerRadius::same(11), Stroke::new(1.5, if hover { c::TEXT } else { c::SUB }), StrokeKind::Inside);
    }
    let d = 12.0;
    let x = if *value { sw.right() - 5.0 - d } else { sw.left() + 5.0 };
    let knob = if !enabled {
        c::DIM
    } else if *value {
        c::WHITE
    } else if hover {
        c::TEXT
    } else {
        c::SUB
    };
    p.circle_filled(pos2(x + d / 2.0, sw.center().y), d / 2.0, knob);
    let color = if !enabled {
        c::DIM
    } else if *value {
        c::TEXT
    } else {
        c::SUB
    };
    paint_text(ui, pos2(sw.left() - 12.0, rect.center().y), Align2::RIGHT_CENTER, word, body(), color);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same(4), Stroke::new(1.0, c::FOCUS), StrokeKind::Inside);
    }
    changed
}

/// A list of choices (250 wide); true when it changed.
fn picker(ui: &mut egui::Ui, id: &str, values: &[String], labels: &[String], current: &mut String, width: f32) -> bool {
    let index = values.iter().position(|v| v == current).unwrap_or(0);
    let shown = labels.get(index).cloned().unwrap_or_default();
    let mut picked = index;
    egui::ComboBox::from_id_salt(id).width(width).height(400.0).selected_text(RichText::new(shown).font(body())).show_ui(ui, |ui| {
        for (i, l) in labels.iter().enumerate() {
            ui.selectable_value(&mut picked, i, RichText::new(l).font(body()));
        }
    });
    if (picked != index || values.get(index) != Some(current)) && picked < values.len() {
        *current = values[picked].clone();
        return true;
    }
    false
}

/// A button: the accent's (`primary`) or the fields' colours.
fn button(ui: &mut egui::Ui, s: &str, primary: bool, min_width: f32, height: f32) -> egui::Response {
    let enabled = ui.is_enabled();
    let (fill, stroke, color) = if primary {
        (if enabled { c::ACCENT } else { c::OFF }, Stroke::NONE, if enabled { c::WHITE } else { c::DIM })
    } else {
        (if enabled { c::FIELD } else { c::FIELD_OFF }, Stroke::new(1.0, c::FIELD_LINE), if enabled { c::TEXT } else { c::DIM })
    };
    let b = egui::Button::new(RichText::new(s).color(color).font(if primary { cond(17.0) } else { body() }))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(if primary { 6 } else { 5 }))
        .min_size(vec2(min_width, height));
    let r = ui.add(b);
    if primary && enabled && r.hovered() {
        ui.painter().rect_filled(r.rect, CornerRadius::same(6), Color32::from_white_alpha(14));
    }
    r
}

/// An information bar (`warn`: the warning's colour and glyph).
fn banner(ui: &mut egui::Ui, s: &str, warn: bool) {
    egui::Frame::new().fill(c::CARD).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin { left: 44, right: 16, top: 11, bottom: 11 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(s).font(desc()).color(c::BANNER_TEXT)).wrap());
        let r = ui.min_rect();
        let outer = r.expand2(vec2(0.0, 11.0));
        let left = outer.left() - 44.0;
        ui.painter().rect_filled(Rect::from_min_size(pos2(left, outer.top() + 6.0), vec2(3.0, outer.height() - 12.0)), 1.0, if warn { c::WARN } else { c::SUB });
        paint_text(ui, pos2(left + 24.0, outer.center().y), Align2::CENTER_CENTER, if warn { "\u{E7BA}" } else { "\u{E946}" }, icon(11.0), if warn { c::WARN } else { c::SUB });
    });
    ui.add_space(4.0);
}

impl App {
    fn toggle_card(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) {
        let (on, off) = (self.t("on"), self.t("off"));
        let mut v = self.s.on(key);
        card(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, |ui| {
            if toggle(ui, &mut v, on, off) {}
        });
        self.s.set(key, if v { "on" } else { "off" });
    }

    fn picker_card(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) -> bool {
        let (values, labels) = self.choices(key);
        let mut cur = self.s.get(key).to_owned();
        let mut changed = false;
        card(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, |ui| {
            changed = picker(ui, key, &values, &labels, &mut cur, 250.0);
        });
        if changed || !values.contains(&cur) {
            // An unknown value (an older one, a DLSS choice on another card) is the first.
            if !values.contains(&cur) && !values.is_empty() {
                cur = values[0].clone();
            }
            self.s.set(key, cur);
        }
        changed
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let brand = paint_text(ui, pos2(rect.left() + 20.0, rect.top() + 10.0), Align2::LEFT_TOP, "CLANCY", cond(25.0), c::TEXT);
        let (sub, color) = match &self.check {
            Check::New(r) => (format!("v{}  ·  {}", self.root.version, fmt(self.t("upd_banner"), &[&r.version_text()])), c::ACCENT),
            _ => (format!("v{}  ·  {}", self.root.version, self.t("subtitle")), c::SUB),
        };
        paint_text(ui, pos2(rect.left() + 23.0, brand.bottom() - 4.0), Align2::LEFT_TOP, &sub, desc(), color);
        // The language, then the status pill to its left.
        let mut lang_value = self.lang.code().to_owned();
        let langs: Vec<String> = Lang::ALL.iter().map(|l| l.code().to_owned()).collect();
        let names: Vec<String> = Lang::ALL.iter().map(|l| l.name().to_owned()).collect();
        let lang_rect = Rect::from_min_size(pos2(rect.right() - 24.0 - 150.0, rect.center().y - 16.0), vec2(150.0, 32.0));
        let mut changed = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(lang_rect), |ui| {
            changed = picker(ui, "ui_language", &langs, &names, &mut lang_value, 140.0);
        })
        .response
        .on_hover_text(self.t("lang_tip"));
        if changed {
            self.s.set("ui_language", lang_value.as_str());
            self.lang = App::lang_of(&lang_value);
            if matches!(self.lang, Lang::ZhCn | Lang::ZhTw) {
                fonts(ui.ctx(), true);
            }
            self.lang_arg = None;
        }
        let ok = self.ok();
        let label = if ok { self.t("ready") } else { self.t("missing") };
        let w = ui.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), strong(), c::TEXT).size().x) + 44.0;
        let pill = Rect::from_min_size(pos2(lang_rect.left() - 12.0 - w, rect.center().y - 14.0), vec2(w, 28.0));
        let resp = ui.interact(pill, ui.scope_id().with("pill"), if ok { Sense::hover() } else { Sense::click() });
        let p = ui.painter();
        if ok {
            p.rect_filled(pill, CornerRadius::same(14), c::CARD);
            p.rect_stroke(pill, CornerRadius::same(14), Stroke::new(1.0, c::CARD_LINE), StrokeKind::Inside);
            p.circle_filled(pos2(pill.left() + 17.0, pill.center().y), 4.0, c::GOOD);
            paint_text(ui, pos2(pill.left() + 28.0, pill.center().y), Align2::LEFT_CENTER, label, strong(), c::TEXT);
        } else {
            p.rect_filled(pill, CornerRadius::same(14), if resp.hovered() { c::ACCENT_HOVER } else { c::ACCENT });
            p.circle_filled(pos2(pill.left() + 17.0, pill.center().y), 4.0, c::WHITE);
            paint_text(ui, pos2(pill.left() + 28.0, pill.center().y), Align2::LEFT_CENTER, label, strong(), c::WHITE);
            if resp.on_hover_text(self.t("missing_tip")).clicked() {
                self.page = 0;
            }
        }
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, c::LINE));
        for (n, (_, key, glyph)) in PAGES.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.left(), rect.top() + 14.0 + 48.0 * n as f32), vec2(rect.width() - 1.0, 46.0));
            let resp = ui.interact(r, ui.scope_id().with(("nav", n)), Sense::click()).on_hover_text(fmt(self.t("nav_tip"), &[&format!("Ctrl+{}", n + 1)]));
            if resp.clicked() {
                self.page = n;
            }
            let sel = self.page == n;
            let p = ui.painter();
            p.rect_filled(r, 0.0, if sel { c::NAV_SEL } else if resp.hovered() { c::NAV_HOVER } else { c::SIDE });
            if sel {
                p.rect_filled(Rect::from_min_size(pos2(r.left(), r.top() + 8.0), vec2(3.0, r.height() - 16.0)), 0.0, c::ACCENT);
            }
            paint_text(ui, pos2(r.left() + 32.0, r.center().y), Align2::CENTER_CENTER, &glyph.to_string(), icon(13.0), if sel { c::TEXT } else { c::SUB });
            paint_text(ui, pos2(r.left() + 56.0, r.center().y), Align2::LEFT_CENTER, self.t(key), head_font(11.5), if sel || resp.hovered() { c::TEXT } else { c::NAV_TEXT });
            paint_text(ui, pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, &format!("Ctrl+{}", n + 1), small(), c::NAV_HINT);
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, nav_w: f32) {
        let rect = ui.max_rect();
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, c::LINE));
        let play_label = self.t("play");
        let play_w = (ui.fonts_mut(|f| f.layout_no_wrap(play_label.to_owned(), cond(17.0), c::TEXT).size().x) + 90.0).max(210.0);
        let play_rect = Rect::from_min_size(pos2(rect.right() - 24.0 - play_w, rect.center().y - 24.0), vec2(play_w, 48.0));
        let enabled = self.root.layer.is_some() && self.task.is_none();
        let mut clicked = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(play_rect), |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(play_w, 48.0), Sense::click());
                let on = ui.is_enabled();
                let fill = if !on {
                    c::OFF
                } else if resp.is_pointer_button_down_on() {
                    c::ACCENT_DOWN
                } else if resp.hovered() {
                    c::ACCENT_HOVER
                } else {
                    c::ACCENT
                };
                ui.painter().rect_filled(r, CornerRadius::same(6), fill);
                if resp.has_focus() {
                    ui.painter().rect_stroke(r.shrink(3.0), CornerRadius::same(4), Stroke::new(1.5, c::WHITE), StrokeKind::Inside);
                }
                let tw = ui.fonts_mut(|f| f.layout_no_wrap(play_label.to_owned(), cond(17.0), c::TEXT).size().x);
                let left = r.center().x - (13.0 + 12.0 + tw) / 2.0;
                let cy = r.center().y;
                let h = 13.0 * 0.58;
                let color = if on { c::WHITE } else { c::DIM };
                ui.painter().add(egui::Shape::convex_polygon(vec![pos2(left, cy - h), pos2(left + 13.0, cy), pos2(left, cy + h)], color, Stroke::NONE));
                paint_text(ui, pos2(left + 25.0, cy), Align2::LEFT_CENTER, play_label, cond(17.0), color);
                let r = resp;
                clicked = r.on_hover_text(self.t("play_tip")).clicked();
            });
        });
        // The Enter keycap left of PLAY.
        let kw = ui.fonts_mut(|f| f.layout_no_wrap("Enter".to_owned(), small(), c::SUB).size().x) + 16.0;
        let key = Rect::from_min_size(pos2(play_rect.left() - 12.0 - kw, rect.center().y - 11.0), vec2(kw, 22.0));
        let mut close = self.s.on("close_on_play");
        let cap = self.t("close_on_play");
        let toggle_x = rect.left() + nav_w + 24.0;
        let cap_w = ui.fonts_mut(|f| f.layout_no_wrap(cap.to_owned(), body(), c::TEXT).size().x);
        let collides = toggle_x + 44.0 + 12.0 + cap_w + 12.0 > key.left();
        if !collides {
            let p = ui.painter();
            p.rect_stroke(key, CornerRadius::same(4), Stroke::new(1.0, c::KEYCAP), StrokeKind::Inside);
            paint_text(ui, key.center(), Align2::CENTER_CENTER, "Enter", small(), c::SUB);
        }
        let tx = if collides { rect.left() + 20.0 } else { toggle_x };
        let tr = Rect::from_min_size(pos2(tx, rect.center().y - 15.0), vec2(44.0 + 12.0 + cap_w + 4.0, 30.0));
        let resp = ui.interact(tr, ui.scope_id().with("close_on_play"), Sense::click());
        if resp.clicked() {
            close = !close;
        }
        let sw = Rect::from_min_size(pos2(tr.left() + 3.0, tr.center().y - 11.0), vec2(42.0, 22.0));
        let p = ui.painter();
        if close {
            p.rect_filled(sw, CornerRadius::same(11), if resp.hovered() { c::ACCENT_HOVER } else { c::ACCENT });
            p.circle_filled(pos2(sw.right() - 11.0, sw.center().y), 6.0, c::WHITE);
        } else {
            p.rect_stroke(sw, CornerRadius::same(11), Stroke::new(1.5, if resp.hovered() { c::TEXT } else { c::SUB }), StrokeKind::Inside);
            p.circle_filled(pos2(sw.left() + 11.0, sw.center().y), 6.0, if resp.hovered() { c::TEXT } else { c::SUB });
        }
        paint_text(ui, pos2(sw.right() + 12.0, tr.center().y), Align2::LEFT_CENTER, cap, body(), c::TEXT);
        self.s.set("close_on_play", if close { "on" } else { "off" });
        if clicked {
            self.play(ctx, 0);
        }
    }

    // ---- pages ----

    fn page_game(&mut self, ui: &mut egui::Ui) {
        if let Check::New(r) = &self.check {
            let mut title = fmt(self.t("home_upd"), &[&r.version_text()]);
            if r.is_test() {
                title = format!("{title} ({})", self.t("upd_tests"));
            }
            let b = fmt(self.t("b_update"), &[&r.version_text()]);
            let url = r.notes_url();
            let (mut go, mut notes) = (false, false);
            card(ui, &title, self.t("home_upd_note"), self.task.is_none(), |ui| {
                go = button(ui, &b, false, 120.0, 32.0).clicked();
                notes = button(ui, self.t("b_notes"), false, 120.0, 32.0).clicked();
            });
            if notes {
                paths::open(&url);
            }
            if go {
                self.on_update();
            }
        }
        // A driver of the card older than half a year: said, with the maker's page, until the
        // player dismisses it for that driver (a laptop maker's driver may be all there is).
        if let Some(d) = self.hw.as_ref().and_then(|h| h.driver.clone())
            && d.age_days() > system::DRIVER_OLD_DAYS
            && self.s.get("driver_dismissed") != d.version
        {
            let note = fmt(self.t("drv_old_note"), &[&d.month_year(), &d.version]);
            let (mut open, mut dismiss) = (false, false);
            card(ui, self.t("drv_old"), &note, true, |ui| {
                open = button(ui, self.t("b_driver"), false, 120.0, 32.0).clicked();
                dismiss = button(ui, self.t("b_driver_dismiss"), false, 120.0, 32.0).clicked();
            });
            if open {
                paths::open(d.page);
            }
            if dismiss {
                self.s.set("driver_dismissed", d.version.as_str());
            }
        }
        head(ui, self.t("grp_game"), true);
        // The game folder: a field and Browse.
        let mut dir = self.s.get("game_dir").to_owned();
        let mut browse = false;
        egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::CARD_LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.t("game_folder")).font(title_font()));
                ui.add_space(14.0);
                ui.label(RichText::new(self.t("browse_desc")).font(desc()).color(c::SUB));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let bw = ui.fonts_mut(|f| f.layout_no_wrap(self.t("browse").to_owned(), body(), c::TEXT).size().x) + 36.0;
                ui.add_sized(vec2(ui.available_width() - bw - 10.0, 32.0), egui::TextEdit::singleline(&mut dir).font(body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)));
                browse = button(ui, self.t("browse"), false, bw, 32.0).clicked();
            });
        });
        ui.add_space(4.0);
        if browse && self.folder_rx.is_none() {
            let (tx, rx) = channel();
            let (title, start) = (self.t("browse_desc"), dir.clone());
            std::thread::spawn(move || {
                let _ = tx.send(paths::pick_folder(title, &start, false));
            });
            self.folder_rx = Some((rx, "game_dir"));
        }
        self.s.set("game_dir", dir.trim_end_matches('\\'));
        // The suggestion for this PC.
        let note = match &self.hw {
            Some(hw) => fmt(
                self.t("reco_note"),
                &[&hw.gpu, &format!("{:.0}", hw.vram_gb), &hw.screen_w.to_string(), &hw.screen_h.to_string(), &hw.hz.to_string(), &format!("{:.0}", hw.ram_gb)],
            ),
            None => self.t("reco_wait").to_owned(),
        };
        let mut reco = false;
        let has_hw = self.hw.is_some();
        card(ui, self.t("reco"), &note, true, |ui| {
            ui.add_enabled_ui(has_hw, |ui| reco = button(ui, self.t("b_reco"), false, 120.0, 32.0).clicked());
        });
        if reco {
            self.recommend(false, false);
        }
        self.picker_card(ui, "console", "console", "console_note", true);
        self.picker_card(ui, "language", "game_language", "game_language_note", true);
        self.picker_card(ui, "prompts", "prompts", "prompts_note", true);
        self.toggle_card(ui, "skip_intro", "skip_intro", "skip_intro_note", true);
        head(ui, self.t("grp_status"), false);
        self.status(ui);
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let layer = self.root.layer.clone();
        let l = layer.as_ref();
        if self.cache_mb.is_none() && let Some(layer) = l {
            self.cache_mb = Some(paths::folder_mb(&paths::cache_dir(&layer.home, self.s.get("cache_dir"))));
        }
        #[derive(Clone, Copy, PartialEq)]
        enum Dot {
            Good,
            Warn,
            Bad,
        }
        let mut rows: Vec<(&str, Dot, String, String, Option<deps::Set>)> = Vec::new();
        let found = self.t("found").to_owned();
        match l {
            Some(layer) => rows.push(("st_layer", Dot::Good, found.clone(), layer.exe.display().to_string(), None)),
            None => rows.push(("st_layer", Dot::Bad, self.t("not_found").to_owned(), String::new(), None)),
        }
        if play::has_agility(l) {
            rows.push(("st_agility", Dot::Good, found.clone(), l.map(|l| l.bin.join("D3D12").join("D3D12Core.dll").display().to_string()).unwrap_or_default(), None));
        } else {
            rows.push(("st_agility", Dot::Bad, self.t("agility_missing").to_owned(), String::new(), Some(deps::Set::Agility)));
        }
        if play::has_fsr(l) {
            rows.push(("st_fsr", Dot::Good, found.clone(), l.map(|l| l.bin.join("fsr").display().to_string()).unwrap_or_default(), None));
        } else {
            rows.push(("st_fsr", Dot::Warn, self.t("fsr_missing").to_owned(), String::new(), Some(deps::Set::Fsr)));
        }
        if self.has_nvidia {
            if play::has_dlss(l) {
                rows.push(("st_dlss", Dot::Good, found.clone(), l.map(|l| l.bin.join("dlss").display().to_string()).unwrap_or_default(), None));
            } else {
                rows.push(("st_dlss", Dot::Warn, self.t("dlss_missing").to_owned(), String::new(), Some(deps::Set::Dlss)));
            }
        }
        if play::has_xess(l) {
            rows.push(("st_xess", Dot::Good, found.clone(), l.map(|l| l.bin.join("xess").display().to_string()).unwrap_or_default(), None));
        } else {
            rows.push(("st_xess", Dot::Warn, self.t("xess_missing").to_owned(), String::new(), Some(deps::Set::Xess)));
        }
        // Streamline: NVIDIA cards only (DLSS frame generation's other backend, OptiScaler's way in).
        if self.has_nvidia {
            if play::has_streamline(l) {
                rows.push(("st_streamline", Dot::Good, found.clone(), l.map(|l| l.bin.join("streamline").display().to_string()).unwrap_or_default(), None));
            } else {
                rows.push(("st_streamline", Dot::Warn, self.t("streamline_missing").to_owned(), String::new(), Some(deps::Set::Streamline)));
            }
        }
        if self.s.on("sdl_pads") {
            if play::has_sdl(l) {
                rows.push(("st_sdl", Dot::Good, found.clone(), l.map(|l| l.bin.join("sdl").display().to_string()).unwrap_or_default(), None));
            } else {
                rows.push(("st_sdl", Dot::Warn, self.t("sdl_missing").to_owned(), String::new(), Some(deps::Set::Sdl)));
            }
        }
        // Resizable BAR: the game's buffers written straight into the card's memory (1.7.1);
        // without it each frame takes longer to prepare.
        // Off in use but on in the card (or unknown): this Windows or driver gives no way to map
        // it, not the BIOS (1.7.5: the card was said off when it was on).
        match self.hw.as_ref().map(|h| (h.rebar, h.bar)) {
            // A card with no Resizable BAR at all: nothing to turn on, said plainly.
            _ if self.hw.as_ref().is_some_and(|h| h.bar_none) => {
                rows.push(("st_rebar", Dot::Warn, self.t("rebar_none").to_owned(), self.t("rebar_none_tip").to_owned(), None))
            }
            Some((Some(true), _)) => rows.push(("st_rebar", Dot::Good, self.t("rebar_on").to_owned(), self.t("rebar_tip").to_owned(), None)),
            Some((Some(false), Some(false))) => rows.push(("st_rebar", Dot::Warn, self.t("rebar_off").to_owned(), self.t("rebar_tip").to_owned(), None)),
            Some((Some(false), _)) => rows.push(("st_rebar", Dot::Warn, self.t("rebar_unused").to_owned(), self.t("rebar_unused_tip").to_owned(), None)),
            _ => {}
        }
        if let Some(d) = self.hw.as_ref().and_then(|h| h.driver.clone()) {
            let old = d.age_days() > system::DRIVER_OLD_DAYS;
            let text = fmt(self.t(if old { "drv_state_old" } else { "drv_state" }), &[&d.month_year(), &d.version]);
            rows.push(("st_driver", if old { Dot::Warn } else { Dot::Good }, text, d.page.to_owned(), None));
        }
        let dir = self.s.get("game_dir").trim().to_owned();
        let game = match self.game_state() {
            GameExe::Ok => (Dot::Good, self.t("game_ok").to_owned()),
            GameExe::Empty(n) => (Dot::Bad, fmt(self.t("game_empty"), &[&paths::format_bytes(n)])),
            GameExe::Cloud => (Dot::Bad, self.t("game_cloud").to_owned()),
            GameExe::Missing => (Dot::Bad, if dir.is_empty() { self.t("game_none") } else { self.t("game_wrong") }.to_owned()),
        };
        rows.push(("st_game", game.0, game.1, dir, None));
        match (l, self.cache_mb) {
            (Some(layer), Some(mb)) => rows.push((
                "st_cache",
                Dot::Good,
                if mb == 0 { self.t("cache_empty").to_owned() } else { fmt(self.t("cache_mb"), &[&mb.to_string()]) },
                paths::cache_dir(&layer.home, self.s.get("cache_dir")).display().to_string(),
                None,
            )),
            _ => rows.push(("st_cache", Dot::Bad, "-".to_owned(), String::new(), None)),
        }
        let busy = self.task.is_some();
        let mut get: Option<deps::Set> = None;
        egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::CARD_LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(16, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let name_w = rows.iter().map(|r| ui.fonts_mut(|f| f.layout_no_wrap(self.t(r.0).to_owned(), body(), c::TEXT).size().x)).fold(0.0, f32::max) + 24.0;
            for (key, dot, value, tip, set) in &rows {
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 28.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, match dot {
                        Dot::Good => c::GOOD,
                        Dot::Warn => c::WARN,
                        Dot::Bad => c::BAD,
                    });
                    let w = name_w.min(ui.available_width() * 0.45);
                    ui.allocate_ui_with_layout(vec2(w, 28.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(w);
                        ui.add(egui::Label::new(RichText::new(self.t(key)).font(body())).truncate());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(set) = set {
                            let url = match set {
                                deps::Set::Agility => paths::AGILITY_PAGE,
                                deps::Set::Fsr => paths::FSR_PAGE,
                                deps::Set::Dlss => paths::DLSS_PAGE,
                                deps::Set::Xess => paths::XESS_PAGE,
                                deps::Set::Sdl => paths::SDL_PAGE,
                                deps::Set::Streamline => paths::STREAMLINE_PAGE,
                            };
                            let r = ui.add_enabled_ui(!busy && self.root.layer.is_some(), |ui| button(ui, self.t("get_it"), false, 60.0, 26.0)).inner;
                            if r.on_hover_text(format!("{}\n{url}", self.t("get_it_tip"))).clicked() {
                                get = Some(*set);
                            }
                        }
                        let resp = ui.add(egui::Label::new(RichText::new(value).font(body()).color(c::SUB)).truncate());
                        if !tip.is_empty() {
                            resp.on_hover_text(tip);
                        }
                    });
                });
            }
        });
        ui.add_space(4.0);
        if let Some(task) = &self.task
            && let Work::Deps(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("… {p}"), false);
        }
        if let Some(set) = get {
            self.start_task(Work::Deps(vec![set]));
        }
    }

    fn page_display(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_window"), true);
        self.picker_card(ui, "window_mode", "window", "window_note", true);
        if system::displays().len() > 1 || self.s.get("monitor") != "primary" {
            self.picker_card(ui, "monitor", "monitor", "monitor_note", true);
        }
        self.picker_card(ui, "resolution", "resolution", "resolution_note", true);
        self.toggle_card(ui, "screen_size", "screen", "screen_note", true);
        head(ui, self.t("grp_frame"), false);
        // The cap: any whole number of frames a second, typed, dragged or stepped one by one.
        let mut rate = play::frame_rate(self.s.get("frame_rate"));
        card(ui, self.t("rate"), self.t("rate_note"), true, |ui| {
            if button(ui, "+", false, 32.0, 32.0).clicked() {
                rate += 1;
            }
            ui.add_sized(vec2(90.0, 32.0), egui::DragValue::new(&mut rate).range(play::RATE_RANGE).speed(0.25).suffix(" FPS"));
            if button(ui, "\u{2212}", false, 32.0, 32.0).clicked() {
                rate -= 1;
            }
            for (v, label) in [(60, "60"), (30, "30")] {
                if button(ui, label, rate == v, 44.0, 32.0).clicked() {
                    rate = v;
                }
            }
        });
        let rate = rate.clamp(*play::RATE_RANGE.start(), *play::RATE_RANGE.end());
        self.s.set("frame_rate", rate.to_string());
        self.toggle_card(ui, "vsync", "vsync", "vsync_note", true);
        self.toggle_card(ui, "even_pacing", "pacing", "pacing_note", true);
        self.toggle_card(ui, "hdr", "hdr", "hdr_note", true);
        let mut tenths = (self.s.get("exposure").parse::<f64>().unwrap_or(0.0) * 10.0).round() as i32;
        let lang = self.lang;
        card(ui, self.t("exposure"), self.t("exposure_note"), true, |ui| {
            let v = f64::from(tenths) / 10.0;
            let mut shown = if tenths == 0 { "0.0".to_owned() } else { format!("{v:+.1}") };
            if lang.decimal_comma() {
                shown = shown.replace('.', ",");
            }
            ui.label(RichText::new(shown).font(body()));
            let r = ui.add_sized(vec2(194.0, 32.0), egui::Slider::new(&mut tenths, -20..=20).show_value(false).handle_shape(egui::style::HandleShape::Circle).trailing_fill(true));
            if r.double_clicked() {
                tenths = 0;
            }
        });
        let v = f64::from(tenths) / 10.0;
        self.s.set("exposure", if tenths == 0 { "0".to_owned() } else { format!("{v:.1}") });
        banner(ui, self.t("live_note"), false);
    }

    fn page_quality(&mut self, ui: &mut egui::Ui) {
        let fsr = play::has_fsr(self.root.layer.as_ref());
        ui.horizontal(|ui| {
            ui.add_space(0.0);
            ui.label(RichText::new(self.t("grp_aa").to_uppercase()).font(cond(11.5)).color(c::SUB));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (key, value, label) in [("pre_fps", "fsr performance", "v_fsr_performance"), ("pre_balanced", "fsr quality", "v_fsr_quality"), ("pre_best", "fsr native", "v_fsr_native")] {
                    let sel = self.s.get("upscaler") == value && self.s.get("fsr_version") == "newest" && self.s.get("sharpening") == "default";
                    let r = ui.add_enabled_ui(fsr, |ui| {
                        egui::Button::new(RichText::new(self.t(key)).font(head_font(10.0)).color(if sel { c::TEXT } else { c::SUB }))
                            .fill(c::FIELD)
                            .stroke(Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { c::ACCENT } else { c::FIELD_LINE }))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(vec2(60.0, 30.0))
                            .ui(ui)
                    });
                    if r.inner.on_hover_text(fmt(self.t("pre_tip"), &[self.t(label)])).clicked() {
                        self.s.set("upscaler", value);
                        self.s.set("fsr_version", "newest");
                        self.s.set("sharpening", "default");
                    }
                }
                ui.label(RichText::new(self.t("presets")).font(desc()).color(c::SUB));
            });
        });
        ui.add_space(4.0);
        self.picker_card(ui, "upscaler", "upscaler", "upscaler_note", true);
        let uses_fsr = fsr && self.s.get("upscaler") != "game taa";
        // Clancy's upscaler at PLAY (`play::menu_choices`): DLSS where its DLL is here, else the
        // same mode by FSR; FSR where its DLLs are. Frame generation needs one of them: its inputs
        // come with the upscaler's dispatch. DLSS alone is enough (1.7.7: it asked for FSR).
        let dlss = play::has_dlss(self.root.layer.as_ref());
        let chosen = self.s.get("upscaler").to_owned();
        let upscaled = if chosen.starts_with("dlss ") { dlss || fsr } else { chosen.starts_with("fsr ") && fsr };
        self.picker_card(ui, "fsr_version", "fsr_version", "fsr_version_note", uses_fsr);
        self.picker_card(ui, "sharpening", "sharpening", "sharpening_note", upscaled);
        self.picker_card(ui, "frame_generation", "framegen", "framegen_note", upscaled);
        // DLSS frame generation's backend: Streamline only on an NVIDIA card with it fetched and
        // DLSS's frames asked for; otherwise the picker is off and Clancy's own is used.
        if self.has_nvidia {
            let usable = play::streamline_usable(&self.s, self.root.layer.as_ref());
            self.picker_card(ui, "fg_backend", "fg_backend", "fg_backend_note", usable);
        }
        let up = self.s.get("upscaler");
        if !fsr && !dlss {
            banner(ui, self.t("no_upscaler"), true);
        } else if !upscaled && up != "game taa" {
            banner(ui, self.t("no_fsr"), true);
        } else if up.ends_with(" native") && self.s.get("console") == "series-s" {
            // The Series S profile has no room for native size at boot: PLAY makes it quality.
            banner(ui, self.t("native_series_s"), true);
        } else if !up.ends_with(" native") && up != "game taa" {
            banner(ui, self.t("upscaling_note"), false);
        }
        head(ui, self.t("grp_memory"), false);
        self.picker_card(ui, "texture_detail", "texture", "texture_note", true);
        self.picker_card(ui, "stream_budget", "budget", "budget_note", true);
        self.picker_card(ui, "texture_upgrades", "upgrades", "upgrades_note", true);
        head(ui, self.t("grp_ultra"), false);
        self.toggle_card(ui, "quality_ultra", "ultra", "ultra_note", true);
    }

    fn page_controls(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_input"), true);
        self.picker_card(ui, "input", "input", "input_note", true);
        self.toggle_card(ui, "first_person", "first_person", "first_person_note", true);
        head(ui, self.t("grp_mouse"), false);
        self.picker_card(ui, "mouse_sens", "sens", "", true);
        self.toggle_card(ui, "invert_y", "invert", "invert_note", true);
        head(ui, self.t("grp_pad"), false);
        // Under SDL the DualSense's trigger effects and light bar are not sent: the switch is off there.
        let sdl = self.s.on("sdl_pads");
        self.toggle_card(ui, "ds_triggers", "triggers", if sdl { "triggers_sdl" } else { "triggers_note" }, !sdl);
        let was = self.s.on("sdl_pads");
        self.toggle_card(ui, "sdl_pads", "sdl", "sdl_note", true);
        // Turned on with SDL3 not here: fetched at once (as the status row's Get would).
        if !was && self.s.on("sdl_pads") && !play::has_sdl(self.root.layer.as_ref()) && self.task.is_none() && self.root.layer.is_some() {
            self.start_task(Work::Deps(vec![deps::Set::Sdl]));
        }
        if let Some(task) = &self.task
            && let Work::Deps(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("… {p}"), false);
        }
        banner(ui, self.t("pad_note"), false);
    }

    fn page_advanced(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_debug"), true);
        self.toggle_card(ui, "perf_panel", "perf", "perf_note", true);
        self.toggle_card(ui, "metrics", "metrics", "metrics_note", true);
        head(ui, self.t("grp_audio"), false);
        self.picker_card(ui, "audio_lock", "audio_lock", "audio_lock_note", true);
        head(ui, self.t("grp_weather"), false);
        self.toggle_card(ui, "weather_fix", "weather", "weather_note", true);
        head(ui, self.t("grp_rt"), false);
        self.toggle_card(ui, "rt_omm", "rt_omm", "rt_omm_note", true);
        head(ui, self.t("grp_pipelines"), false);
        self.toggle_card(ui, "pipelines_all", "all_pipes", "all_pipes_note", true);
        self.picker_card(ui, "pipeline_wait", "wait", "wait_note", true);
        head(ui, self.t("grp_extra"), false);
        let mut extra = self.s.get("extra").to_owned();
        egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::CARD_LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(self.t("extra_title")).font(title_font()));
            ui.add(egui::Label::new(RichText::new(self.t("extra")).font(desc()).color(c::SUB)).wrap());
            ui.add_space(6.0);
            ui.add_sized(vec2(ui.available_width(), 32.0), egui::TextEdit::singleline(&mut extra).font(body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)));
        });
        self.s.set("extra", extra.trim());
    }

    /// Where the shader cache lives: Clancy's own `cache` folder by default, or one chosen (another
    /// drive with room, a faster one). Typed or picked; Default goes back to Clancy's folder.
    fn cache_folder_card(&mut self, ui: &mut egui::Ui, bw: f32) {
        let Some(layer) = self.root.layer.clone() else { return };
        let mut dir = paths::cache_dir(&layer.home, self.s.get("cache_dir")).display().to_string();
        let (mut browse, mut default, mut typed) = (false, false, None);
        egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::CARD_LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(self.t("cache_folder")).font(title_font()));
            ui.add(egui::Label::new(RichText::new(self.t("cache_folder_note")).font(desc()).color(c::SUB)).wrap());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let field = ui.available_width() - 2.0 * bw - 20.0;
                let edit = ui.add_sized(vec2(field, 32.0), egui::TextEdit::singleline(&mut dir).font(body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)));
                browse = button(ui, self.t("browse"), false, bw, 32.0).clicked();
                default = button(ui, self.t("b_default"), false, bw, 32.0).clicked();
                // A typed folder counts when the field is left: no moving, as a typed path may be
                // half written.
                if edit.lost_focus() && !dir.trim().is_empty() {
                    typed = Some(PathBuf::from(dir.trim().trim_end_matches('\\')));
                }
            });
        });
        ui.add_space(4.0);
        if let Some(t) = typed
            && t != paths::cache_dir(&layer.home, self.s.get("cache_dir"))
        {
            self.cache_folder_chosen(t);
        }
        if browse && self.folder_rx.is_none() {
            let (tx, rx) = channel();
            let (title, start) = (self.t("cache_folder_note").to_owned(), dir.clone());
            std::thread::spawn(move || {
                let _ = tx.send(paths::pick_folder(&title, &start, true));
            });
            self.folder_rx = Some((rx, "cache_dir"));
        }
        if default {
            self.cache_folder_chosen(layer.home.join("cache"));
        }
    }

    /// A new folder for the shader cache: kept, and what the old one holds offered to move there
    /// (a cache left behind means every shader compiled again).
    fn cache_folder_chosen(&mut self, to: PathBuf) {
        let Some(layer) = self.root.layer.clone() else { return };
        let from = paths::cache_dir(&layer.home, self.s.get("cache_dir"));
        if paths::nested(&from, &to) && from != to {
            self.say(self.t("m_cache_nested"), Kind::Warning);
            return;
        }
        if to == layer.home.join("cache") {
            self.s.set("cache_dir", "");
        } else {
            self.s.set("cache_dir", to.display().to_string().trim_end_matches('\\'));
        }
        self.cache_mb = None;
        let mb = paths::folder_mb(&from);
        if from != to && mb > 0 {
            let ask = fmt(self.t("m_cache_move"), &[&mb.to_string(), &to.display().to_string()]);
            self.ask(ask, Kind::Question, Then::MoveCache(from, to));
        }
    }

    /// The mods `clancy.exe` loads from its mods folders, each with its switch (a mod turned off
    /// is renamed to `.off`), the switch for all of them, and the folder.
    fn page_mods(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.root.layer.clone() else {
            banner(ui, self.t("m_no_layer"), true);
            return;
        };
        let view = match &self.mods_view {
            Some(v) => v.clone(),
            None => {
                let dirs = mods::dirs(&layer);
                let list = mods::list(&dirs);
                let log = std::fs::read(layer.home.join("logs").join("play.log")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                let v = ModsView { failures: mods::failures(&log), dirs, list, opti: optiscaler::state(&layer.bin) };
                self.mods_view = Some(v.clone());
                v
            }
        };
        self.optiscaler_cards(ui, &layer, &view.opti);
        head(ui, self.t("grp_mods"), false);
        self.toggle_card(ui, "mods", "mods_load", "mods_load_note", true);
        let keys = ["b_open", "b_refresh"];
        let bw = keys.iter().map(|k| ui.fonts_mut(|f| f.layout_no_wrap(self.t(k).to_owned(), body(), c::TEXT).size().x) + 36.0).fold(100.0, f32::max);
        let folders: Vec<String> = view.dirs.iter().map(|d| d.display().to_string()).collect();
        let note = fmt(self.t("mods_folders_note"), &[&folders.join("\n")]);
        let mut act = "";
        card(ui, self.t("mods_folders"), &note, true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "open";
            }
            if button(ui, self.t("b_refresh"), false, bw, 32.0).clicked() {
                act = "refresh";
            }
        });
        banner(ui, self.t("mods_trust"), true);
        if view.list.is_empty() {
            banner(ui, self.t("mods_none"), false);
        }
        let (on_word, off_word) = (self.t("on"), self.t("off"));
        let mut flip: Option<(usize, bool)> = None;
        for (i, m) in view.list.iter().enumerate() {
            let kb = paths::thousands(m.size.div_ceil(1024), self.lang.thousands());
            let mut note = format!("{}  ·  {kb} KB", m.dir.display());
            if let Some(t) = m.modified {
                note = format!("{note}  ·  {}", paths::local_time(t));
            }
            if let Some(first) = &m.shadowed_by {
                note = format!("{note}\n{}", fmt(self.t("mod_shadowed"), &[&first.display().to_string()]));
            } else if let Some(f) = mods::failure_of(m, &view.failures) {
                note = format!("{note}\n{}", fmt(self.t("mod_failed"), &[&f.code.to_string()]));
            }
            let mut on = m.on;
            card(ui, &m.name, &note, true, |ui| {
                if toggle(ui, &mut on, on_word, off_word) {
                    flip = Some((i, on));
                }
            });
        }
        match act {
            "open" => {
                let dir = mods::main_dir(&layer);
                let _ = std::fs::create_dir_all(&dir);
                paths::open(&dir.display().to_string());
            }
            "refresh" => self.mods_view = None,
            _ => {}
        }
        if let Some((i, on)) = flip
            && let Some(m) = view.list.get(i)
        {
            if paths::game_running() {
                self.say(self.t("m_close_game"), Kind::Warning);
            } else if let Err(e) = mods::set_on(m, on) {
                self.say(fmt(self.t("m_mod_rename"), &[&m.path().display().to_string(), &e.to_string()]), Kind::Warning);
            }
            self.mods_view = None;
        }
    }

    /// OptiScaler for frame generation on RTX 20 and 30 cards, and MFG Unlocker with it: each a
    /// switch that downloads and installs it into `bin` (asked first), or removes what the
    /// launcher installed. Off on a card that is not NVIDIA's (Streamline is NVIDIA's), unless
    /// installed: it can always be turned off.
    fn optiscaler_cards(&mut self, ui: &mut egui::Ui, layer: &paths::Layer, st: &optiscaler::State) {
        use optiscaler::Part;
        head(ui, self.t("grp_fg_tools"), true);
        let busy = self.task.is_some();
        let (on_word, off_word) = (self.t("on"), self.t("off"));
        let installed = st.manifest.optiscaler.is_some();
        let mut state = match &st.manifest.optiscaler {
            Some(v) if st.changed.is_empty() => fmt(self.t("os_state_on"), &[v]),
            Some(v) => fmt(self.t("os_state_changed"), &[v, &st.changed.join(", ")]),
            None if !st.foreign.is_empty() => fmt(self.t("os_state_foreign"), &[&st.foreign.join(", ")]),
            None => self.t("os_state_none").to_owned(),
        };
        if installed && !play::has_streamline(Some(layer)) {
            state = format!("{state}. {}", self.t("os_no_streamline"));
        }
        let note = format!("{}\n{state}", self.t(if self.has_nvidia { "os_note" } else { "os_note_other" }));
        let mut os_on = installed;
        let mut click: Option<(Part, bool)> = None;
        card(ui, self.t("os_title"), &note, (self.has_nvidia || installed) && !busy, |ui| {
            if toggle(ui, &mut os_on, on_word, off_word) {
                click = Some((Part::OptiScaler, os_on));
            }
        });
        let unlocker = st.manifest.unlocker.is_some();
        let mfg_state = match &st.manifest.unlocker {
            Some(v) => fmt(self.t("mfg_state_on"), &[v]),
            None if !st.foreign_unlocker.is_empty() => self.t("mfg_state_foreign").to_owned(),
            None => self.t("os_state_none").to_owned(),
        };
        let mfg_note = format!("{}\n{mfg_state}", fmt(self.t("mfg_note"), &[optiscaler::UNLOCKER_VERSION]));
        let mut mfg_on = unlocker;
        card(ui, self.t("mfg_title"), &mfg_note, (installed || unlocker) && !busy, |ui| {
            if toggle(ui, &mut mfg_on, on_word, off_word) {
                click = Some((Part::Unlocker, mfg_on));
            }
        });
        if let Some(task) = &self.task
            && let Work::OptiScaler(..) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("… {p}"), false);
        }
        let Some((part, on)) = click else { return };
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        let bin = layer.bin.display().to_string();
        let foreign = match part {
            Part::OptiScaler => &st.foreign,
            Part::Unlocker => &st.foreign_unlocker,
        };
        if on && !foreign.is_empty() {
            self.say(fmt(self.t("m_os_foreign"), &[&foreign.join(", "), &bin]), Kind::Warning);
        } else if on {
            let ask = match part {
                Part::OptiScaler => fmt(self.t("m_os_get"), &[optiscaler::VERSION, &(optiscaler::SIZE >> 20).to_string(), &bin, optiscaler::PAGE]),
                Part::Unlocker => fmt(self.t("m_mfg_get"), &[optiscaler::UNLOCKER_VERSION, &(optiscaler::UNLOCKER_SIZE >> 20).max(1).to_string(), &bin, optiscaler::UNLOCKER_PAGE]),
            };
            self.ask(ask, Kind::Question, Then::OptiScaler(part));
        } else {
            match optiscaler::remove(&layer.bin, part) {
                Ok(r) => {
                    let removed = if r.removed.is_empty() { "-".to_owned() } else { r.removed.join(", ") };
                    let mut text = fmt(self.t("m_os_removed"), &[&bin, &removed]);
                    if !r.kept.is_empty() {
                        text = format!("{text}\n\n{}", fmt(self.t("m_os_kept"), &[&r.kept.join(", ")]));
                    }
                    self.say(text, Kind::Info);
                }
                Err(e) => self.say(fmt(self.t("m_os_failed"), &[&format!("{e:#}")]), Kind::Warning),
            }
            self.mods_view = None;
        }
    }

    fn page_tools(&mut self, ui: &mut egui::Ui) {
        let keys = ["b_open", "b_zip", "b_clear", "b_reset", "b_check"];
        let bw = keys.iter().map(|k| ui.fonts_mut(|f| f.layout_no_wrap(self.t(k).to_owned(), body(), c::TEXT).size().x) + 36.0).fold(120.0, f32::max);
        let layer = self.root.layer.clone();
        head(ui, self.t("grp_files"), true);
        self.toggle_card(ui, "save_backup", "save_backup", "save_backup_note", true);
        self.toggle_card(ui, "memory_check", "mem_check", "mem_check_note", true);
        let mut act = "";
        card(ui, self.t("t_logs"), self.t("t_logs_note"), true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "logs";
            }
        });
        card(ui, self.t("t_zip"), self.t("t_zip_note"), true, |ui| {
            if button(ui, self.t("b_zip"), false, bw, 32.0).clicked() {
                act = "zip";
            }
        });
        card(ui, self.t("t_saves"), self.t("t_saves_note"), true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "saves";
            }
        });
        card(ui, self.t("t_cache"), self.t("t_cache_note"), true, |ui| {
            if button(ui, self.t("b_clear"), false, bw, 32.0).clicked() {
                act = "cache";
            }
        });
        self.cache_folder_card(ui, bw);
        head(ui, self.t("grp_launcher"), false);
        card(ui, self.t("t_reset"), self.t("t_reset_note"), true, |ui| {
            if button(ui, self.t("b_reset"), false, bw, 32.0).clicked() {
                act = "reset";
            }
        });
        card(ui, self.t("t_page"), self.t("t_page_note"), true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "page";
            }
        });
        let note = format!(
            "{}{}",
            fmt(self.t("upd_current"), &[&self.root.version]),
            match &self.check {
                Check::Idle => String::new(),
                Check::Checking(_) => self.t("upd_checking").to_owned(),
                Check::Latest => self.t("upd_latest").to_owned(),
                Check::New(r) => fmt(self.t("upd_new"), &[&r.version_text()]),
                Check::Failed(e) => fmt(self.t("upd_failed"), &[e]),
                Check::Dev => self.t("upd_dev").to_owned(),
            }
        );
        let upd_label = match &self.check {
            Check::New(r) => fmt(self.t("b_update"), &[&r.version_text()]),
            _ => self.t("b_check").to_owned(),
        };
        let can = !matches!(self.check, Check::Dev | Check::Checking(_)) && self.task.is_none();
        card(ui, self.t("t_update"), &note, true, |ui| {
            ui.add_enabled_ui(can, |ui| {
                if button(ui, &upd_label, false, bw, 32.0).clicked() {
                    act = "update";
                }
            });
            if let Check::New(r) = &self.check
                && button(ui, self.t("b_notes"), false, bw, 32.0).clicked()
            {
                paths::open(&r.notes_url());
            }
        });
        // The test channel: test builds (pre-releases) offered as updates too; a check again
        // when it changes.
        let tests_were = self.s.on("update_tests");
        self.toggle_card(ui, "update_tests", "upd_tests", "upd_tests_note", true);
        if tests_were != self.s.on("update_tests") && self.task.is_none() && !matches!(self.check, Check::Dev) {
            self.start_check();
        }
        if let Some(task) = &self.task
            && let Work::Update(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("… {p}"), false);
        }
        if matches!(act, "logs" | "saves" | "zip" | "cache") && layer.is_none() {
            self.say(self.t("m_no_layer"), Kind::Warning);
            return;
        }
        match act {
            "logs" | "saves" => {
                if let Some(l) = layer {
                    let d = l.home.join(if act == "logs" { "logs" } else { "data" });
                    let _ = std::fs::create_dir_all(&d);
                    paths::open(&d.display().to_string());
                }
            }
            "zip" => {
                if let Some(l) = layer
                    && services::log_zip(&l).is_none()
                {
                    self.say(self.t("m_no_zip"), Kind::Warning);
                }
            }
            "cache" => {
                if let Some(l) = layer {
                    if paths::game_running() {
                        self.say(self.t("m_close_game"), Kind::Warning);
                    } else {
                        let dir = paths::cache_dir(&l.home, self.s.get("cache_dir"));
                        let ask = fmt(self.t("m_clear"), &[&paths::folder_mb(&dir).to_string()]);
                        self.ask(ask, Kind::Question, Then::ClearCache(dir));
                    }
                }
            }
            "reset" => self.ask(self.t("m_reset"), Kind::Question, Then::Reset),
            "page" => paths::open(paths::REPO_URL),
            "update" => self.on_update(),
            _ => {}
        }
    }
}

use egui::Widget as _;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.first_frames(&ctx);
        self.poll(&ctx);
        let enter = self.keys(&ctx);
        let nav_w = {
            let widest = PAGES.iter().map(|p| ctx.fonts_mut(|f| f.layout_no_wrap(self.t(p.1).to_owned(), head_font(11.5), c::TEXT).size().x)).fold(0.0, f32::max);
            let hint = ctx.fonts_mut(|f| f.layout_no_wrap("Ctrl+7".to_owned(), small(), c::TEXT).size().x);
            (56.0 + widest + 18.0 + hint + 16.0).max(200.0)
        };
        egui::Panel::top("header").exact_size(66.0).frame(egui::Frame::new().fill(c::BASE)).show(ui, |ui| self.header(ui));
        egui::Panel::top("stripe").exact_size(2.0).frame(egui::Frame::new().fill(c::ACCENT)).show(ui, |_| {});
        egui::Panel::bottom("footer").exact_size(66.0).frame(egui::Frame::new().fill(c::BASE)).show(ui, |ui| self.footer(ui, &ctx, nav_w));
        egui::Panel::left("nav").exact_size(nav_w).resizable(false).frame(egui::Frame::new().fill(c::SIDE)).show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(c::PAGE)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 12, bottom: 12 }).show(ui, |ui| {
                    ui.set_width((ui.available_width()).max(360.0));
                    match self.page {
                        0 => self.page_game(ui),
                        1 => self.page_display(ui),
                        2 => self.page_quality(ui),
                        3 => self.page_controls(ui),
                        4 => self.page_advanced(ui),
                        5 => self.page_mods(ui),
                        _ => self.page_tools(ui),
                    }
                });
            });
        });
        self.s.set("last_tab", PAGES[self.page].0);
        // The mods folders read again when the Mods page is next shown.
        if PAGES[self.page].0 != "mods" {
            self.mods_view = None;
        }
        if enter && self.root.layer.is_some() {
            self.play(&ctx, 0);
        }
        if let Some(then) = self.show_dialog(&ctx) {
            self.run(then, &ctx);
            ctx.request_repaint();
        }
        if self.s != self.saved {
            let _ = self.s.save(&self.root.ini());
            self.saved = self.s.clone();
        }
    }
}

/// The window's icon: the accent's rounded square with a white C (32 x 32).
pub fn window_icon() -> egui::IconData {
    let n = 32usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // A rounded square (radius 7).
            let (cx, cy) = (fx.clamp(7.0, 25.0), fy.clamp(7.0, 25.0));
            let inside = (fx - cx).powi(2) + (fy - cy).powi(2) <= 49.0;
            if !inside {
                continue;
            }
            let (dx, dy) = (fx - 16.0, fy - 16.0);
            let r = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx).to_degrees();
            let ring = (6.5..=10.5).contains(&r) && !(-40.0..=40.0).contains(&angle);
            let i = (y * n + x) * 4;
            let (cr, cg, cb) = if ring { (255, 255, 255) } else { (200, 16, 46) };
            rgba[i..i + 4].copy_from_slice(&[cr, cg, cb, 255]);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}
