//! The windows: tabs, menus, the editor and preview, the status bar, dialogs and the session.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use egui::containers::menu::{MenuBar, MenuButton};
use egui::epaint::CornerRadius;
use egui::text::{CCursor, LayoutJob, TextWrapping};
use egui::{
    Align, Align2, Area, Button, CentralPanel, Color32, ComboBox, Context, CursorIcon, Event,
    FontId, Frame, Id, Key, LayerId, Layout, Margin, Modal, Modifiers, Order, Panel, PointerButton,
    Popup, PopupCloseBehavior, Pos2, Rect, RectAlign, ResizeDirection, RichText, ScrollArea, Sense,
    Shape, Stroke, TextEdit, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
    pos2, vec2,
};

use crate::editor::Colors;
use crate::format::{self, ListKind};
use crate::i18n::{Dict, Lang, fill};
use crate::preview::Preview;
use crate::search::{self, Query};
use crate::session::{self, Look, SavedTab, Session, Settings, View};
use crate::theme::{self, ButtonKind, LINE, MUTED, TEXT, dysto, fade, family, tint};
use crate::{editor, files, highlight, icons, licenses, print, single_instance};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The width of the window buttons, as in Windows.
const WINDOW_BUTTON: f32 = 46.0;
/// How far in from the window's edge it can be resized (`resize_edges`).
const RESIZE_EDGE: f32 = 4.0;
const CHANGELOG: &str = include_str!("../docs/CHANGELOG.md");

pub struct Tab {
    id: u64,
    path: Option<PathBuf>,
    text: String,
    /// The text as it is in the file; `None` when that is unknown, which counts as unsaved.
    saved: Option<String>,
    md: bool,
    /// The language the tab is colored in, from `highlight::languages`; only while Markdown is off.
    code: Option<&'static str>,
    /// Ignored while Markdown is off.
    view: View,
    crlf: bool,
    bom: bool,
    /// The selection in chars, as the editor last reported it.
    cursor: Range<usize>,
    /// Put the cursor back where the session left it, the first time the tab is shown.
    restore_cursor: bool,
    chars: usize,
    preview: Preview,
    hl: editor::Highlighter,
}

impl Tab {
    fn new() -> Self {
        // Unique across windows: a tab keeps its id, and with it the editor's state, when it moves to another.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            path: None,
            text: String::new(),
            saved: Some(String::new()),
            md: false,
            code: None,
            view: View::Split,
            crlf: cfg!(windows),
            bom: false,
            cursor: 0..0,
            restore_cursor: false,
            chars: 0,
            preview: Preview::default(),
            hl: editor::Highlighter::default(),
        }
    }

    fn dirty(&self) -> bool {
        self.saved.as_deref() != Some(self.text.as_str())
    }

    fn set_text(&mut self, text: String) {
        self.chars = text.chars().count();
        self.text = text;
    }

    fn title(&self, untitled: &str) -> String {
        match &self.path {
            Some(path) => path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            None => first_words(&self.text).unwrap_or_else(|| untitled.to_owned()),
        }
    }

    fn editor_id(&self) -> Id {
        Id::unique(("doc", self.id))
    }

    fn shown_view(&self) -> View {
        if self.md { self.view } else { View::Editor }
    }

    fn colors(&self) -> Colors {
        match (self.md, self.code) {
            (true, _) => Colors::Markdown,
            (false, Some(lang)) => Colors::Code(lang),
            (false, None) => Colors::Plain,
        }
    }

    fn restore(saved: SavedTab) -> Self {
        let mut tab = Self::new();
        tab.md = saved.md;
        tab.view = saved.view;
        tab.crlf = saved.crlf;
        tab.bom = saved.bom;
        match saved.path.as_deref().map(files::read) {
            // An unchanged file is read again, in case it changed on disk.
            Some(Ok(disk)) => {
                tab.saved = Some(disk.text.clone());
                if saved.dirty {
                    tab.set_text(saved.text);
                } else {
                    (tab.crlf, tab.bom) = (disk.crlf, disk.bom);
                    tab.set_text(disk.text);
                }
            }
            // A file that is gone keeps its text and counts as unsaved.
            Some(Err(_)) => {
                tab.saved = None;
                tab.set_text(saved.text);
            }
            None => tab.set_text(saved.text),
        }
        tab.code = match saved.code.as_deref() {
            _ if tab.md => None,
            Some(name) => highlight::language(name),
            None => saved
                .path
                .as_deref()
                .and_then(|p| highlight::for_file(p, &tab.text)),
        };
        tab.path = saved.path;
        let cursor = saved.cursor.min(tab.chars);
        tab.cursor = cursor..cursor;
        tab.restore_cursor = true;
        tab
    }

    fn saved(&self) -> SavedTab {
        SavedTab {
            path: self.path.clone(),
            text: self.text.clone(),
            dirty: self.dirty(),
            md: self.md,
            view: self.view,
            cursor: self.cursor.end,
            crlf: self.crlf,
            bom: self.bom,
            code: Some(self.code.unwrap_or("").to_owned()),
        }
    }
}

/// What an unsaved tab is called, as in Notepad: the start of its first line, without Markdown marks.
pub fn first_words(text: &str) -> Option<String> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.trim_matches(['#', '>', '-', '*', ' ']).is_empty())?;
    let line = line.trim_start_matches(['#', '>', ' ']);
    let line = format::parse_item(line)
        .map_or(line, |item| &line[item.indent.len() + item.marker.len()..]);
    let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(words.chars().take(40).collect())
}

fn char_to_byte(text: &str, c: usize) -> usize {
    text.char_indices().nth(c).map_or(text.len(), |(b, _)| b)
}

fn byte_to_char(text: &str, b: usize) -> usize {
    text[..b].chars().count()
}

fn line_col(text: &str, cursor: usize) -> (usize, usize) {
    text.chars().take(cursor).fold((1, 1), |(line, col), c| {
        if c == '\n' {
            (line + 1, 1)
        } else {
            (line, col + 1)
        }
    })
}

#[derive(Clone, Copy)]
enum Fmt {
    Heading(usize),
    List(ListKind),
    Wrap(&'static str),
    Code,
    Link,
    Table,
}

#[derive(Clone, Copy)]
enum Action {
    NewTab,
    Open,
    Save,
    SaveAs,
    Reload,
    Print,
    ExportPdf,
    Close(u64),
    Activate(usize),
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find(bool),
    GoTo,
    Zoom(i32),
    ZoomReset,
    Wrap,
    Fullscreen,
    Maximize,
    Settings,
    Format(Fmt),
    SetView(View),
    Markdown(bool),
    Language(Option<&'static str>),
}

enum Dialog {
    /// Closing a tab with unsaved changes.
    SavePrompt(u64),
    /// Reloading a tab with unsaved changes.
    ReloadPrompt(u64),
    Settings,
    Changelog(Box<Preview>),
    GoTo {
        line: String,
        focus: bool,
    },
}

struct Find {
    query: Query,
    replace: String,
    replacing: bool,
    focus: bool,
    /// The matches and the hash of the text and query they belong to.
    cache: (u64, Vec<Range<usize>>),
}

/// A tab being dragged by the mouse.
struct TabDrag {
    id: u64,
    /// Where the mouse holds it, from its top left corner.
    grab: Vec2,
    /// Where the mouse went down.
    start: Pos2,
    /// Where it is, or was last seen.
    at: Pos2,
    /// Off the strip: let go there, it leaves the window.
    out: bool,
}

/// A tab let go of outside its strip.
struct Dropped {
    id: u64,
    /// On the screen, in pixels.
    at: Option<Pos2>,
    /// How far the mouse moved, in the window's points.
    moved: Vec2,
}

/// Where a window and its tabs are on the screen, in pixels, so tabs dragged from another window can find it.
struct Place {
    window: Rect,
    strip: Rect,
    /// The middle of each tab.
    centers: Vec<f32>,
}

/// The smallest window, in points.
const MIN_SIZE: [f32; 2] = [900.0, 540.0];

/// What the open dialog shows first: text, Markdown and the usual code files.
const DOC_EXTENSIONS: [&str; 44] = [
    "txt", "md", "markdown", "rs", "toml", "c", "h", "cpp", "cc", "cxx", "hpp", "cs", "java", "kt",
    "js", "mjs", "cjs", "jsx", "ts", "tsx", "html", "htm", "css", "scss", "json", "xml", "yaml",
    "yml", "ini", "cfg", "ps1", "psm1", "swift", "cmake", "py", "go", "sh", "bat", "cmd", "sql",
    "php", "rb", "lua", "lock",
];

/// How every DystoPad window is opened.
pub fn viewport() -> ViewportBuilder {
    let viewport = ViewportBuilder::default()
        .with_title("DystoPad")
        .with_app_id("dystopad")
        .with_min_inner_size(MIN_SIZE)
        // The tab strip is the title bar (`Window::tab_strip`).
        .with_decorations(false)
        .with_drag_and_drop(true);
    match eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/icon.png")) {
        Ok(icon) => viewport.with_icon(icon),
        Err(_) => viewport,
    }
}

/// All windows: the one DystoPad starts with (eframe's root viewport) and the ones tabs were dragged out into.
pub struct App {
    windows: Vec<Window>,
    settings: Settings,
    inbox: Receiver<Vec<PathBuf>>,
    /// The window that last had the focus: files from a second start open there.
    focused: ViewportId,
    /// Numbers the windows' viewports.
    opened: u64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, files: Vec<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        theme::install_style(ctx);
        egui_extras::install_image_loaders(ctx);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);

        let (send, inbox) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        single_instance::listen(send, move || wake.request_repaint_of(ViewportId::ROOT));

        let settings = session::load_settings();
        let saved = session::load_session();
        let tabs = saved.tabs.into_iter().map(Tab::restore).collect();
        let mut root = Window::new(ViewportId::ROOT, viewport(), settings.clone(), tabs);
        root.active = saved.active.min(root.tabs.len() - 1);
        for file in files {
            root.open_path(file);
        }
        Self {
            windows: vec![root],
            settings,
            inbox,
            focused: ViewportId::ROOT,
            opened: 0,
        }
    }

    fn shown(&self) -> usize {
        self.windows.iter().filter(|w| !w.hidden).count()
    }

    /// The window that last had the focus, or else the first one shown.
    fn focused_window(&self) -> usize {
        let shown = |w: &Window| !w.hidden;
        self.windows
            .iter()
            .position(|w| shown(w) && w.viewport == self.focused)
            .or_else(|| self.windows.iter().position(shown))
            .unwrap_or(0)
    }

    /// The tabs of all windows, as one window, which is how the next start shows them.
    fn save_session(&mut self) {
        let focused = self.focused_window();
        let mut session = Session::default();
        for (k, w) in self.windows.iter().enumerate().filter(|(_, w)| !w.hidden) {
            if k == focused {
                session.active = session.tabs.len() + w.active;
            }
            session.tabs.extend(w.tabs.iter().map(Tab::saved));
        }
        for w in &mut self.windows {
            w.session_due = None;
        }
        if let Err(e) = session::save_session(&session) {
            self.windows[focused].toast(format!("session.json: {e}"));
        }
    }

    /// Moves a tab let go of outside its strip: into the window it was dropped on, or else into a new window
    /// there. A window's only tab moves the window instead.
    fn drop_tab(&mut self, ctx: &Context, from: usize, drop: Dropped) {
        let source = self.windows[from].viewport;
        let over = |w: &Window| {
            let window = w.place.as_ref().map(|p| p.window);
            drop.at.zip(window).is_some_and(|(at, r)| r.contains(at))
        };
        let (outer, inner, maximized) = ctx.input_for(source, |i| {
            let v = i.viewport();
            let maximized = v.maximized == Some(true) || v.fullscreen == Some(true);
            (v.outer_rect, v.inner_rect, maximized)
        });
        // On top of the others, so a drop on it doesn't go to a window behind it.
        let into = (!over(&self.windows[from]))
            .then(|| {
                self.windows
                    .iter()
                    .position(|w| w.viewport != source && !w.hidden && over(w))
            })
            .flatten();
        if let Some(k) = into {
            let Some(tab) = self.windows[from].take_tab_id(drop.id) else {
                return;
            };
            let to = &mut self.windows[k];
            let at = drop.at.unwrap_or_default();
            let i = match &to.place {
                Some(p) if p.strip.contains(at) => p.centers.iter().filter(|c| **c < at.x).count(),
                _ => to.tabs.len(),
            };
            to.insert_tab(i, tab);
            ctx.send_viewport_cmd_to(to.viewport, ViewportCommand::Focus);
        } else if self.windows[from].tabs.len() == 1 {
            if let Some(outer) = outer {
                let to = outer.min + drop.moved;
                ctx.send_viewport_cmd_to(source, ViewportCommand::OuterPosition(to));
            }
        } else if let Some(tab) = self.windows[from].take_tab_id(drop.id) {
            let mut builder = viewport();
            if let Some(outer) = outer {
                builder = builder.with_position(outer.min + drop.moved);
            }
            if let Some(inner) = inner {
                // Out of a maximized window, as a window that leaves some of it in sight.
                let size = inner.size() * if maximized { 0.7 } else { 1.0 };
                builder = builder.with_inner_size(size);
            }
            self.opened += 1;
            let id = ViewportId::from_hash_of(("window", self.opened));
            let mut w = Window::new(id, builder, self.settings.clone(), vec![tab]);
            // Only the first window starts maximized on small screens.
            w.frames = 5;
            self.windows.push(w);
            self.focused = id;
        }
    }

    /// Closes the windows that are gone. The last one ends DystoPad, and the session keeps its tabs.
    fn close_windows(&mut self, ctx: &Context) {
        let mut k = 0;
        while k < self.windows.len() {
            if !self.windows[k].gone {
                k += 1;
                continue;
            }
            if self.shown() == 1 {
                self.save_session();
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                return;
            }
            if k == 0 {
                // eframe ends with its root window, so the first window hides instead, and draws the others.
                let mut root = Window::new(
                    ViewportId::ROOT,
                    viewport(),
                    self.settings.clone(),
                    Vec::new(),
                );
                root.hidden = true;
                self.windows[0] = root;
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(false));
                k += 1;
            } else {
                self.windows.remove(k);
            }
            self.save_session();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::apply(&ctx, self.settings.look, self.settings.dysto_preview);
        while let Ok(files) = self.inbox.try_recv() {
            let w = self.focused_window();
            let w = &mut self.windows[w];
            for file in files {
                w.open_path(file);
            }
            ctx.send_viewport_cmd_to(w.viewport, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(w.viewport, ViewportCommand::Focus);
        }
        let alone = self.shown() == 1;
        for (k, w) in self.windows.iter_mut().enumerate() {
            if w.hidden {
                continue;
            }
            // A setting changed in one window applies to all.
            w.settings.clone_from(&self.settings);
            if k == 0 {
                w.ui(ui, alone);
            } else {
                let builder = w.builder.clone();
                ctx.show_viewport_immediate(w.viewport, builder, |ui, _| w.ui(ui, alone));
            }
            if w.settings != self.settings {
                self.settings.clone_from(&w.settings);
            }
            if ctx.input_for(w.viewport, |i| i.focused) {
                self.focused = w.viewport;
            }
        }
        for k in 0..self.windows.len() {
            if let Some(drop) = self.windows[k].dropped.take() {
                self.drop_tab(&ctx, k, drop);
            }
        }
        self.close_windows(&ctx);
        if let Some(due) = self.windows.iter().filter_map(|w| w.session_due).min() {
            let now = Instant::now();
            if now >= due {
                self.save_session();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
    }

    fn on_exit(&mut self) {
        self.save_session();
    }
}

/// One window: its tabs, menus, editor and preview, dialogs.
struct Window {
    viewport: ViewportId,
    /// How it was opened: egui wants it each frame for the windows after the first.
    builder: ViewportBuilder,
    tabs: Vec<Tab>,
    active: usize,
    /// A copy of `App::settings`.
    settings: Settings,
    actions: Vec<Action>,
    dialog: Option<Dialog>,
    find: Option<Find>,
    toasts: Vec<(String, Instant)>,
    /// Events for the editor's text field (undo, redo), handed to it in the frame they are run.
    inject: Vec<Event>,
    focus_editor: bool,
    scroll_to_cursor: bool,
    /// What's typed in the language picker's search field.
    lang_search: String,
    session_due: Option<Instant>,
    title: String,
    fullscreen: bool,
    zoom_wheel: f32,
    frames: u32,
    /// Pixels per point in the last frame.
    scale: f32,
    /// The tab the strip last scrolled into view.
    shown_tab: u64,
    drag: Option<TabDrag>,
    /// For `App` to move.
    dropped: Option<Dropped>,
    place: Option<Place>,
    /// Closing tab by tab, asking about each unsaved one.
    closing: bool,
    /// Has no tabs left, or was closed as the last window: `App` closes it.
    gone: bool,
    /// The first window, closed while others stay open.
    hidden: bool,
    /// Linked scrolling in split view.
    sync: Sync,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Pane {
    #[default]
    Editor,
    Preview,
}

/// What linked scrolling needs from one frame to the next.
#[derive(Default)]
struct Sync {
    /// The pane the user last scrolled, clicked or typed in: the other one follows it.
    lead: Pane,
    /// The tab and both offsets after the last frame, to see which pane moved.
    last: Option<(u64, f32, f32)>,
    /// An offset for the editor to scroll to in the next frame.
    editor_target: Option<f32>,
    /// The editor's offset and how far it can scroll, and where each line starts (from the top of its content).
    editor: (f32, f32),
    tops: Vec<f32>,
}

impl Window {
    fn new(
        viewport: ViewportId,
        builder: ViewportBuilder,
        settings: Settings,
        mut tabs: Vec<Tab>,
    ) -> Self {
        if tabs.is_empty() {
            tabs.push(Tab::new());
        }
        Self {
            viewport,
            builder,
            tabs,
            active: 0,
            settings,
            actions: Vec::new(),
            dialog: None,
            find: None,
            toasts: Vec::new(),
            inject: Vec::new(),
            focus_editor: true,
            scroll_to_cursor: false,
            lang_search: String::new(),
            session_due: None,
            title: String::new(),
            fullscreen: false,
            zoom_wheel: 1.0,
            frames: 0,
            scale: 0.0,
            sync: Sync::default(),
            shown_tab: 0,
            drag: None,
            dropped: None,
            place: None,
            closing: false,
            gone: false,
            hidden: false,
        }
    }

    fn t(&self) -> &'static Dict {
        self.settings.lang.dict()
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn zoom(&self) -> f32 {
        self.settings.zoom as f32 / 100.0
    }

    /// Whether the editor wraps lines: code files have a setting of their own.
    fn wraps(&self) -> bool {
        if matches!(self.tab().colors(), Colors::Code(_)) {
            self.settings.code_wrap
        } else {
            self.settings.wrap
        }
    }

    /// Schedules the session to be written, once typing pauses.
    fn touch(&mut self) {
        self.session_due = Some(Instant::now() + Duration::from_millis(800));
    }

    fn save_settings(&mut self) {
        if let Err(e) = session::save_settings(&self.settings) {
            self.toast(format!("settings.json: {e}"));
        }
    }

    fn toast(&mut self, message: String) {
        self.toasts.push((message, Instant::now()));
    }

    // ── Files ─────────────────────────────────────────────────────────

    fn open_path(&mut self, path: PathBuf) {
        if let Some(i) = self.tabs.iter().position(|t| {
            t.path
                .as_deref()
                .is_some_and(|p| files::same_path(p, &path))
        }) {
            self.active = i;
            self.focus_editor = true;
            return;
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        match files::read(&path) {
            Err(e) => self.toast(fill(self.t().open_failed, &[&name, &e])),
            Ok(disk) => {
                let mut tab = Tab::new();
                tab.md = files::is_markdown(&path);
                tab.view = if tab.md { View::Preview } else { View::Split };
                if !tab.md {
                    tab.code = highlight::for_file(&path, &disk.text);
                }
                (tab.crlf, tab.bom) = (disk.crlf, disk.bom);
                tab.saved = Some(disk.text.clone());
                tab.set_text(disk.text);
                tab.path = Some(path);
                // An empty, untouched tab makes room for the file, as in Notepad.
                let current = self.tab();
                if current.path.is_none() && current.text.is_empty() {
                    self.tabs[self.active] = tab;
                } else {
                    self.tabs.push(tab);
                    self.active = self.tabs.len() - 1;
                }
                self.focus_editor = true;
                self.touch();
            }
        }
    }

    fn open_dialog(&mut self) {
        let t = self.t();
        let mut dialog = rfd::FileDialog::new()
            .add_filter(t.doc_files, &DOC_EXTENSIONS)
            .add_filter(t.text_files, &["txt"])
            .add_filter(t.md_files, &["md", "markdown"])
            .add_filter(t.all_files, &["*"]);
        if let Some(dir) = self.tab().path.as_deref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        for path in dialog.pick_files().unwrap_or_default() {
            self.open_path(path);
        }
    }

    fn write(&mut self, i: usize, path: PathBuf) -> bool {
        let tab = &self.tabs[i];
        match std::fs::write(&path, files::encode(&tab.text, tab.crlf, tab.bom)) {
            Ok(()) => {
                let tab = &mut self.tabs[i];
                tab.saved = Some(tab.text.clone());
                tab.path = Some(path);
                self.touch();
                true
            }
            Err(e) => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                self.toast(fill(self.t().save_failed, &[&name, &e]));
                false
            }
        }
    }

    fn save(&mut self, i: usize) -> bool {
        match self.tabs[i].path.clone() {
            Some(path) => self.write(i, path),
            None => self.save_as(i),
        }
    }

    /// Suggests `.md` while Markdown is on, the language's extension for code and `.txt` otherwise. A file saved
    /// under a new name is colored as its name says.
    fn save_as(&mut self, i: usize) -> bool {
        let t = self.t();
        let tab = &self.tabs[i];
        let lang = tab.code.filter(|_| !tab.md);
        let ext = match lang {
            _ if tab.md => "md",
            Some(lang) => highlight::extension(lang).unwrap_or("txt"),
            None => "txt",
        };
        let name = match &tab.path {
            Some(path) => {
                let swap = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    ["txt", "md", "markdown"].contains(&e.to_ascii_lowercase().as_str())
                });
                let base = if swap {
                    path.with_extension(ext)
                } else {
                    path.clone()
                };
                base.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            }
            None => format!("{}.{ext}", files::safe_file_name(&tab.title(t.untitled))),
        };
        let text_filter = (t.text_files, vec!["txt"]);
        let md_filter = (t.md_files, vec!["md", "markdown"]);
        let filters = match lang {
            _ if tab.md => vec![md_filter, text_filter],
            Some(lang) => vec![(lang, highlight::extensions(lang)), text_filter],
            None => vec![text_filter, md_filter],
        };
        let mut dialog = rfd::FileDialog::new().set_file_name(name);
        for (label, exts) in filters.into_iter().filter(|f| !f.1.is_empty()) {
            dialog = dialog.add_filter(label, &exts);
        }
        dialog = dialog.add_filter(t.all_files, &["*"]);
        if let Some(dir) = tab.path.as_deref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(mut path) = dialog.save_file() else {
            return false;
        };
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        if !self.write(i, path.clone()) {
            return false;
        }
        let tab = &mut self.tabs[i];
        if !tab.md {
            tab.code = highlight::for_file(&path, &tab.text);
        }
        true
    }

    fn export_pdf(&mut self) {
        let t = self.t();
        let Some(browser) = print::pdf_browser() else {
            self.toast(t.no_pdf_browser.to_owned());
            return;
        };
        let tab = self.tab();
        let title = tab.title(t.untitled);
        let name = match tab.path.as_deref().and_then(|p| p.file_stem()) {
            Some(stem) => stem.to_string_lossy().into_owned(),
            None => files::safe_file_name(&title),
        };
        let mut dialog = rfd::FileDialog::new()
            .set_file_name(format!("{name}.pdf"))
            .add_filter(t.pdf_files, &["pdf"]);
        if let Some(dir) = tab.path.as_deref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(mut pdf) = dialog.save_file() else {
            return;
        };
        if pdf.extension().is_none() {
            pdf.set_extension("pdf");
        }
        let tab = self.tab();
        if let Err(e) = print::export_pdf(
            &browser,
            &tab.text,
            tab.colors(),
            &title,
            tab.path.as_deref(),
            &pdf,
        ) {
            self.toast(fill(t.pdf_failed, &[&e]));
        }
    }

    /// Reads the tab's file again, keeping its mode, view and cursor.
    fn reload(&mut self, i: usize) {
        let tab = &self.tabs[i];
        let Some(path) = tab.path.clone() else {
            return;
        };
        match files::read(&path) {
            Err(e) => {
                let name = tab.title(self.t().untitled);
                self.toast(fill(self.t().open_failed, &[&name, &e]));
            }
            Ok(disk) => {
                let tab = &mut self.tabs[i];
                (tab.crlf, tab.bom) = (disk.crlf, disk.bom);
                tab.saved = Some(disk.text.clone());
                tab.set_text(disk.text);
                let cursor = tab.cursor.end.min(tab.chars);
                tab.cursor = cursor..cursor;
                tab.restore_cursor = true;
                self.focus_editor = true;
                self.touch();
            }
        }
    }

    fn close_tab(&mut self, id: u64) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        if self.tabs[i].dirty() {
            self.dialog = Some(Dialog::SavePrompt(id));
        } else {
            self.take_tab(i);
        }
    }

    /// Closes the tabs one by one while the window closes, and asks about each unsaved one.
    fn close_tabs(&mut self) {
        while self.closing && self.dialog.is_none() && !self.gone {
            if self.tabs[0].dirty() {
                self.active = 0;
                self.dialog = Some(Dialog::SavePrompt(self.tabs[0].id));
            } else {
                self.take_tab(0);
            }
        }
    }

    /// Takes a tab out of the window, to close or move it. Without its last tab the window closes, as in Notepad.
    fn take_tab(&mut self, i: usize) -> Tab {
        let tab = self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.gone = true;
            self.tabs.push(Tab::new());
        } else if self.active > i || self.active == self.tabs.len() {
            self.active -= 1;
        }
        self.focus_editor = true;
        self.touch();
        tab
    }

    fn take_tab_id(&mut self, id: u64) -> Option<Tab> {
        let i = self.tabs.iter().position(|t| t.id == id)?;
        Some(self.take_tab(i))
    }

    fn insert_tab(&mut self, i: usize, tab: Tab) {
        let i = i.min(self.tabs.len());
        self.tabs.insert(i, tab);
        self.active = i;
        self.focus_editor = true;
        self.scroll_to_cursor = true;
        self.touch();
    }

    fn open_link(&mut self, target: String) {
        let web = ["http://", "https://", "mailto:"]
            .iter()
            .any(|p| target.to_ascii_lowercase().starts_with(p));
        if web {
            if let Err(e) = open::that_detached(&target) {
                self.toast(fill(self.t().open_failed, &[&target, &e]));
            }
        } else if let Some(doc) = self.tab().path.clone() {
            self.open_path(files::resolve(&doc, &target));
        }
    }

    // ── Actions ───────────────────────────────────────────────────────

    fn run(&mut self, ctx: &Context, action: Action) {
        let t = self.t();
        match action {
            Action::NewTab => {
                self.tabs.push(Tab::new());
                self.active = self.tabs.len() - 1;
                self.focus_editor = true;
                self.touch();
            }
            Action::Open => self.open_dialog(),
            Action::Save => {
                self.save(self.active);
            }
            Action::SaveAs => {
                self.save_as(self.active);
            }
            Action::Reload => {
                let tab = self.tab();
                if tab.path.is_some() {
                    if tab.dirty() {
                        self.dialog = Some(Dialog::ReloadPrompt(tab.id));
                    } else {
                        self.reload(self.active);
                    }
                }
            }
            Action::Print => {
                let tab = self.tab();
                if let Err(e) = print::print(
                    &tab.text,
                    tab.colors(),
                    &tab.title(t.untitled),
                    tab.path.as_deref(),
                ) {
                    self.toast(fill(t.print_failed, &[&e]));
                }
            }
            Action::ExportPdf => self.export_pdf(),
            Action::Close(id) => self.close_tab(id),
            Action::Activate(i) => {
                self.active = i.min(self.tabs.len() - 1);
                self.focus_editor = true;
                self.touch();
            }
            Action::Undo | Action::Redo => {
                let key = if matches!(action, Action::Undo) {
                    Key::Z
                } else {
                    Key::Y
                };
                self.inject.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                });
                self.focus_editor = true;
            }
            Action::Cut | Action::Copy | Action::Paste => {
                // Opening the menu took the focus from the text field, and egui drops the selection with it.
                let tab = self.tab();
                editor::set_selection(ctx, tab.editor_id(), tab.cursor.clone());
                ctx.send_viewport_cmd(match action {
                    Action::Cut => ViewportCommand::RequestCut,
                    Action::Copy => ViewportCommand::RequestCopy,
                    _ => ViewportCommand::RequestPaste,
                });
                self.focus_editor = true;
            }
            Action::SelectAll => {
                let tab = self.tab();
                editor::set_selection(ctx, tab.editor_id(), 0..tab.chars);
                self.focus_editor = true;
            }
            Action::Find(replacing) => {
                let tab = &mut self.tabs[self.active];
                if tab.shown_view() == View::Preview {
                    tab.view = View::Split;
                }
                let selected = {
                    let (a, b) = (
                        char_to_byte(&tab.text, tab.cursor.start),
                        char_to_byte(&tab.text, tab.cursor.end),
                    );
                    tab.text[a..b].to_owned()
                };
                let find = self.find.get_or_insert_with(|| Find {
                    query: Query::default(),
                    replace: String::new(),
                    replacing,
                    focus: true,
                    cache: (0, Vec::new()),
                });
                find.replacing |= replacing;
                find.focus = true;
                if !selected.is_empty() && !selected.contains('\n') {
                    find.query.needle = selected;
                }
            }
            Action::GoTo => {
                self.dialog = Some(Dialog::GoTo {
                    line: String::new(),
                    focus: true,
                })
            }
            Action::Zoom(delta) => {
                self.settings.zoom = (self.settings.zoom as i32 + delta).clamp(10, 500) as u32;
                self.save_settings();
            }
            Action::ZoomReset => {
                self.settings.zoom = 100;
                self.save_settings();
            }
            Action::Wrap => {
                let code = matches!(self.tab().colors(), Colors::Code(_));
                let s = &mut self.settings;
                let wrap = if code { &mut s.code_wrap } else { &mut s.wrap };
                *wrap = !*wrap;
                self.save_settings();
            }
            Action::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
            }
            // Maximize or restore; in fullscreen the same button leaves fullscreen.
            Action::Maximize => {
                if self.fullscreen {
                    self.run(ctx, Action::Fullscreen);
                } else {
                    let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
            }
            Action::Settings => self.dialog = Some(Dialog::Settings),
            Action::Format(f) => self.format(ctx, f),
            Action::SetView(view) => {
                self.tabs[self.active].view = view;
                self.touch();
            }
            Action::Markdown(on) => {
                let tab = &mut self.tabs[self.active];
                tab.md = on;
                if on {
                    tab.view = View::Split;
                    tab.code = None;
                }
                self.touch();
            }
            Action::Language(lang) => {
                let tab = &mut self.tabs[self.active];
                tab.code = lang;
                if lang.is_some() {
                    tab.md = false;
                }
                self.focus_editor = true;
                self.touch();
            }
        }
    }

    fn format(&mut self, ctx: &Context, f: Fmt) {
        let t = self.t();
        let tab = &mut self.tabs[self.active];
        let (text, sel) = (&tab.text, tab.cursor.clone());
        let edit = match f {
            Fmt::Heading(level) => format::set_heading(text, sel, level),
            Fmt::List(kind) => format::renumber(format::toggle_list(text, sel, kind)),
            Fmt::Wrap(marker) => format::toggle_wrap(text, sel, marker),
            Fmt::Code => format::toggle_code(text, sel),
            Fmt::Link => format::insert_link(text, sel, t.link_text),
            Fmt::Table => format::insert_table(text, sel, |n| fill(t.column, &[&n])),
        };
        tab.set_text(edit.text);
        tab.cursor = edit.sel.clone();
        editor::set_selection(ctx, tab.editor_id(), edit.sel);
        self.focus_editor = true;
        self.scroll_to_cursor = true;
        self.touch();
    }

    fn shortcuts(&mut self, ctx: &Context) {
        let zoom = ctx.input(|i| i.zoom_delta());
        if zoom != 1.0 {
            // Ctrl+wheel: one step per notch, however finely the wheel or touchpad reports it.
            self.zoom_wheel *= zoom;
            if self.zoom_wheel > 1.08 || self.zoom_wheel < 0.92 {
                self.actions
                    .push(Action::Zoom(if self.zoom_wheel > 1.0 { 10 } else { -10 }));
                self.zoom_wheel = 1.0;
            }
        }
        if self.dialog.is_some() {
            return;
        }
        let c = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let n = self.tabs.len();
        // The most specific first: consume_key ignores extra Shift.
        let keys = [
            (cs, Key::S, Action::SaveAs),
            (c, Key::S, Action::Save),
            (c, Key::N, Action::NewTab),
            (c, Key::T, Action::NewTab),
            (c, Key::O, Action::Open),
            (c, Key::P, Action::Print),
            (c, Key::W, Action::Close(self.tab().id)),
            (c, Key::F, Action::Find(false)),
            (c, Key::H, Action::Find(true)),
            (c, Key::G, Action::GoTo),
            (c, Key::Plus, Action::Zoom(10)),
            (c, Key::Equals, Action::Zoom(10)),
            (c, Key::Minus, Action::Zoom(-10)),
            (c, Key::Num0, Action::ZoomReset),
            (Modifiers::NONE, Key::F5, Action::Reload),
            (Modifiers::NONE, Key::F11, Action::Fullscreen),
            (cs, Key::Tab, Action::Activate((self.active + n - 1) % n)),
            (c, Key::Tab, Action::Activate((self.active + 1) % n)),
        ];
        for (mods, key, action) in keys {
            // Where that key is ´, Ctrl with it is code (`editor::keys`).
            if key == Key::Equals && editor::equals_is_dead() {
                continue;
            }
            if ctx.input_mut(|i| i.consume_key(mods, key)) {
                self.actions.push(action);
            }
        }
        if self.find.is_some()
            && !Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.find = None;
            self.focus_editor = true;
        }
    }

    fn receive(&mut self, ctx: &Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for file in dropped {
            self.open_path(file);
        }
    }

    // ── Find ──────────────────────────────────────────────────────────

    fn matches(&mut self) -> Vec<Range<usize>> {
        let Some(find) = &mut self.find else {
            return Vec::new();
        };
        let text = &self.tabs[self.active].text;
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            (
                text,
                &find.query.needle,
                find.query.match_case,
                find.query.whole_word,
            )
                .hash(&mut h);
            h.finish()
        };
        if find.cache.0 != key {
            find.cache = (key, search::find_all(text, &find.query));
        }
        find.cache.1.clone()
    }

    /// The match the selection is on.
    fn current_match(&self, matches: &[Range<usize>]) -> Option<usize> {
        let tab = self.tab();
        let sel =
            char_to_byte(&tab.text, tab.cursor.start)..char_to_byte(&tab.text, tab.cursor.end);
        matches.iter().position(|m| *m == sel)
    }

    fn find_step(&mut self, ctx: &Context, forward: bool) {
        let matches = self.matches();
        if matches.is_empty() {
            return;
        }
        let tab = &mut self.tabs[self.active];
        let (start, end) = (
            char_to_byte(&tab.text, tab.cursor.start),
            char_to_byte(&tab.text, tab.cursor.end),
        );
        let i = if forward {
            matches
                .iter()
                .position(|m| m.start >= end && m.start != start || m.start > start)
                .unwrap_or(0)
        } else {
            matches
                .iter()
                .rposition(|m| m.end <= start && m.start != start)
                .unwrap_or(matches.len() - 1)
        };
        let m = &matches[i];
        let sel = byte_to_char(&tab.text, m.start)..byte_to_char(&tab.text, m.end);
        tab.cursor = sel.clone();
        editor::set_selection(ctx, tab.editor_id(), sel);
        self.scroll_to_cursor = true;
    }

    fn replace_one(&mut self, ctx: &Context) {
        let matches = self.matches();
        let with = self
            .find
            .as_ref()
            .map(|f| f.replace.clone())
            .unwrap_or_default();
        if let Some(m) = self.current_match(&matches).map(|i| matches[i].clone()) {
            let tab = &mut self.tabs[self.active];
            let mut text = tab.text.clone();
            text.replace_range(m.clone(), &with);
            let after = byte_to_char(&text, m.start + with.len());
            tab.set_text(text);
            tab.cursor = after..after;
            editor::set_selection(ctx, tab.editor_id(), after..after);
            self.touch();
        }
        self.find_step(ctx, true);
    }

    fn replace_all(&mut self) {
        let Some(find) = &self.find else { return };
        let tab = &mut self.tabs[self.active];
        let (text, n) = search::replace_all(&tab.text, &find.query, &find.replace);
        if n > 0 {
            tab.set_text(text);
            let end = tab.cursor.end.min(tab.chars);
            tab.cursor = end..end;
            self.touch();
        }
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        let t = self.t();
        let ctx = ui.ctx().clone();
        let matches = self.matches();
        let current = self.current_match(&matches);
        let Some(find) = &mut self.find else { return };
        let mut step = None;
        let mut replace = None;
        let mut close = false;
        let before = find.query.clone();
        cut_frame(ui, dysto::POPUP, dysto::ON, |ui| {
            Frame::new()
                .fill(pick(theme::POPUP, Color32::TRANSPARENT))
                .inner_margin(Margin {
                    left: 12,
                    right: 8,
                    top: 8,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    // Wraps in a narrow pane instead of overlapping.
                    ui.horizontal_wrapped(|ui| {
                        let chevron = if find.replacing {
                            &icons::CHEVRON
                        } else {
                            &icons::CHEVRON_RIGHT
                        };
                        if theme::icon_button(ui, chevron, t.replace_hint, true, false, false)
                            .clicked()
                        {
                            find.replacing = !find.replacing;
                        }
                        let field = theme::field(
                            ui,
                            TextEdit::singleline(&mut find.query.needle)
                                .hint_text(t.find_hint)
                                .desired_width(200.0),
                        );
                        if std::mem::take(&mut find.focus) {
                            field.request_focus();
                        }
                        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            step = Some(!ui.input(|i| i.modifiers.shift));
                            field.request_focus();
                        }
                        let count = match (find.query.needle.is_empty(), matches.len(), current) {
                            (true, ..) => String::new(),
                            (false, 0, _) => t.no_matches.to_owned(),
                            (false, n, Some(i)) => fill(t.matches, &[&(i + 1), &n]),
                            (false, n, None) => fill(t.matches, &[&"–", &n]),
                        };
                        ui.add_sized(
                            vec2(64.0, 20.0),
                            egui::Label::new(
                                RichText::new(count)
                                    .size(12.0)
                                    .color(pick(MUTED, dysto::MUTED)),
                            ),
                        );
                        if theme::icon_button(ui, &icons::ARROW_UP, t.previous, true, false, false)
                            .clicked()
                        {
                            step = Some(false);
                        }
                        if theme::icon_button(ui, &icons::ARROW_DOWN, t.next, true, false, false)
                            .clicked()
                        {
                            step = Some(true);
                        }
                        ui.add_space(6.0);
                        theme::switch(ui, &mut find.query.match_case, t.match_case);
                        ui.add_space(6.0);
                        theme::switch(ui, &mut find.query.whole_word, t.whole_word);
                        ui.add_space(6.0);
                        if theme::icon_button(ui, &icons::X, t.close, true, false, false).clicked()
                        {
                            close = true;
                        }
                    });
                    if find.replacing {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(38.0);
                            theme::field(
                                ui,
                                TextEdit::singleline(&mut find.replace)
                                    .hint_text(t.replace_hint)
                                    .desired_width(200.0),
                            );
                            if ui.button(t.replace_one).clicked() {
                                replace = Some(false);
                            }
                            if ui.button(t.replace_all).clicked() {
                                replace = Some(true);
                            }
                        });
                    }
                })
                .response
                .rect
        });
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, 0.0, pick(theme::hair(), dysto::LINE));
        // Typing jumps to the first match from the cursor on.
        let typed = find.query != before && !find.query.needle.is_empty();
        if close {
            self.find = None;
            self.focus_editor = true;
        } else if let Some(all) = replace {
            if all {
                self.replace_all()
            } else {
                self.replace_one(&ctx)
            }
        } else if let Some(forward) = step {
            self.find_step(&ctx, forward);
        } else if typed {
            let tab = &mut self.tabs[self.active];
            tab.cursor = tab.cursor.start..tab.cursor.start;
            self.find_step(&ctx, true);
        }
    }

    // ── Layout ────────────────────────────────────────────────────────

    /// The tabs share the window's top edge with the window buttons, as in Notepad: the window has no
    /// frame of its own, so the strip's empty space moves the window and a double-click maximizes it.
    fn tab_strip(&mut self, ui: &mut Ui) {
        let t = self.t();
        let window = ui.ctx().content_rect();
        let caption = ui.interact(
            ui.max_rect().with_min_y(window.top()),
            ui.scope_id().with("caption"),
            Sense::click_and_drag(),
        );
        if caption.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if caption.double_clicked() {
            self.actions.push(Action::Maximize);
        }
        let height = 36.0;
        let n = self.tabs.len() as f32;
        // Leave room for the + button, some empty strip to drag the window by, and the window buttons.
        let room = ui.available_width() - 44.0 - 40.0 - 3.0 * WINDOW_BUTTON;
        let width = ((room - 4.0 * (n - 1.0)) / n).clamp(120.0, 220.0);
        let ctx = ui.ctx().clone();
        let (pointer, press, released) = ctx.input(|i| {
            let p = &i.pointer;
            (p.interact_pos(), p.press_origin(), !p.primary_down())
        });
        if let (Some(d), Some(p)) = (&mut self.drag, pointer) {
            d.at = p;
        }
        // Where the tabs are; a dragged tab let go near it stays in the window.
        let tabs = Rect::from_x_y_ranges(
            ui.max_rect().left()..=ui.max_rect().left() + room,
            window.top()..=ui.max_rect().bottom(),
        );
        let mut slots = Vec::with_capacity(self.tabs.len());
        let mut active_rect = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ScrollArea::horizontal()
                .max_width(room)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (i, tab) in self.tabs.iter().enumerate() {
                            let (slot, _) =
                                ui.allocate_exact_size(vec2(width, height), Sense::hover());
                            slots.push(slot);
                            // Its own id, so a drag goes on when the tab changes places.
                            let response = ui.interact(
                                slot,
                                ui.scope_id().with(("tab", tab.id)),
                                Sense::click_and_drag(),
                            );
                            if response.drag_started_by(PointerButton::Primary)
                                && let Some(p) = pointer
                            {
                                self.drag = Some(TabDrag {
                                    id: tab.id,
                                    grab: p - slot.min,
                                    start: press.unwrap_or(p),
                                    at: p,
                                    out: false,
                                });
                                self.active = i;
                                self.focus_editor = true;
                            }
                            // The dragged tab follows the mouse along the strip.
                            let rect = match &self.drag {
                                Some(d) if d.id == tab.id && !d.out => {
                                    let x = (d.at.x - d.grab.x).clamp(
                                        tabs.left(),
                                        (tabs.right() - width).max(tabs.left()),
                                    );
                                    slot.translate(vec2(x - slot.left(), 0.0))
                                }
                                _ => slot,
                            };
                            let close_rect = Rect::from_center_size(
                                pos2(rect.right() - 18.0, rect.center().y),
                                vec2(24.0, 24.0),
                            );
                            let close = ui.interact(
                                close_rect,
                                ui.scope_id().with(("close", tab.id)),
                                Sense::click(),
                            );
                            let active = i == self.active;
                            let hovered = response.hovered() || close.hovered();
                            let painter = ui.painter();
                            let dysto = theme::dysto();
                            let top = CornerRadius {
                                nw: 10,
                                ne: 10,
                                sw: 0,
                                se: 0,
                            };
                            if active {
                                // Only the part the strip shows, so the bottom line stays closed under a hidden tab.
                                active_rect = Some(rect.intersect(ui.clip_rect()));
                            }
                            if active && dysto {
                                paint_dysto_tab(painter, rect);
                            } else if active {
                                painter.add(theme::glow(LINE, 10, 0.35).as_shape(rect, top));
                                painter.rect_filled(rect, top, theme::BG);
                                painter.rect_filled(rect, top, fade(LINE, 0.07));
                                painter.rect_filled(
                                    Rect::from_min_size(
                                        rect.min,
                                        vec2(rect.width(), rect.height() / 2.0),
                                    ),
                                    top,
                                    fade(LINE, 0.06),
                                );
                                // The bottom edge sits below the strip, so the tab opens into the page.
                                painter.rect_stroke(
                                    rect.with_max_y(rect.bottom() + 12.0),
                                    top,
                                    Stroke::new(1.0, tint(LINE, 0.6)),
                                    egui::StrokeKind::Inside,
                                );
                            } else if hovered && !dysto {
                                painter.rect_filled(rect, top, fade(LINE, 0.08));
                            }
                            let color = match (active, hovered) {
                                (true, _) => pick(tint(LINE, 0.25), dysto::BRIGHT),
                                (false, true) => pick(TEXT, dysto::TEXT),
                                _ => pick(MUTED, dysto::MUTED),
                            };
                            let mut job = LayoutJob::simple_singleline(
                                tab.title(t.untitled),
                                tab_font(),
                                color,
                            );
                            job.wrap = TextWrapping {
                                max_width: rect.width() - 14.0 - 36.0,
                                max_rows: 1,
                                break_anywhere: true,
                                overflow_character: Some('…'),
                            };
                            let galley = painter.layout_job(job);
                            let pos =
                                pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0);
                            if active && !dysto {
                                theme::paint_glow_text(painter, pos, &galley, LINE, color);
                            } else {
                                painter.galley(pos, galley, color);
                            }
                            // Unsaved: a dot where the × is (Dysto: a small red square), which comes back on hover.
                            if tab.dirty() && !hovered {
                                if dysto {
                                    painter.rect_filled(
                                        Rect::from_center_size(close_rect.center(), vec2(7.0, 7.0)),
                                        0.0,
                                        dysto::DOT,
                                    );
                                } else {
                                    painter.circle_filled(
                                        close_rect.center(),
                                        6.0,
                                        fade(LINE, 0.25),
                                    );
                                    painter.circle_filled(close_rect.center(), 4.0, LINE);
                                }
                            } else {
                                if close.hovered() {
                                    if dysto {
                                        theme::paint_cut(
                                            painter,
                                            close_rect,
                                            dysto::CUT_SMALL,
                                            dysto::PRESSED,
                                            Stroke::NONE,
                                        );
                                    } else {
                                        painter.rect_filled(close_rect, 6.0, fade(LINE, 0.18));
                                    }
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                                // Dysto: the × in the tab's text color.
                                let x = match (dysto, close.hovered()) {
                                    (true, _) => color,
                                    (false, true) => TEXT,
                                    (false, false) => MUTED,
                                };
                                icons::paint(
                                    ui,
                                    Rect::from_center_size(close_rect.center(), vec2(14.0, 14.0)),
                                    &icons::X,
                                    x,
                                );
                            }
                            if close.clicked() || response.middle_clicked() {
                                self.actions.push(Action::Close(tab.id));
                            } else if response.clicked() {
                                self.actions.push(Action::Activate(i));
                            }
                            if active && (self.frames < 3 || tab.id != self.shown_tab) {
                                response.scroll_to_me(None);
                            }
                        }
                    });
                });
            let (rect, response) = ui.allocate_exact_size(vec2(36.0, height), Sense::click());
            if response.hovered() {
                if theme::dysto() {
                    theme::paint_cut(ui.painter(), rect, dysto::CUT, dysto::PRESSED, Stroke::NONE);
                } else {
                    ui.painter().rect_filled(rect, 8.0, fade(LINE, 0.14));
                }
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            icons::paint(
                ui,
                Rect::from_center_size(rect.center(), vec2(18.0, 18.0)),
                &icons::PLUS,
                pick(LINE, dysto::RED),
            );
            if response.on_hover_text(t.new_tab).clicked() {
                self.actions.push(Action::NewTab);
            }
        });
        self.drag_tab(&ctx, tabs, &slots, width, released);
        self.shown_tab = self.tab().id;
        self.window_buttons(ui, window);
        // The strip's bottom line, open under the active tab.
        let full = ui.max_rect();
        let y = full.bottom() - 0.5;
        let painter = ui.painter();
        let line = Stroke::new(1.0, pick(theme::hair(), dysto::LINE));
        match active_rect {
            Some(r) if r.width() > 0.0 => {
                painter.hline(full.left()..=r.left(), y, line);
                painter.hline(r.right()..=full.right(), y, line);
            }
            _ => {
                painter.hline(full.x_range(), y, line);
            }
        }
    }

    /// A dragged tab changes places with the others along the strip. Off it, it shows under the mouse, and let go
    /// there, `App` moves it to another window or a new one.
    fn drag_tab(&mut self, ctx: &Context, tabs: Rect, slots: &[Rect], width: f32, released: bool) {
        let (inner, ppp) = ctx.input(|i| (i.viewport().inner_rect, i.pixels_per_point));
        let on_screen = |r: Rect| inner.map(|w| r.translate(w.min.to_vec2()) * ppp);
        self.place = inner.map(|w| Place {
            window: w * ppp,
            strip: on_screen(tabs).unwrap_or(Rect::NOTHING),
            centers: slots
                .iter()
                .map(|s| (w.min.x + s.center().x) * ppp)
                .collect(),
        });
        let Some(d) = &mut self.drag else { return };
        let Some(from) = self.tabs.iter().position(|t| t.id == d.id) else {
            self.drag = None;
            return;
        };
        d.out = !tabs.expand2(vec2(0.0, 24.0)).contains(d.at);
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        if released {
            if d.out {
                self.dropped = Some(Dropped {
                    id: d.id,
                    at: inner.map(|w| (w.min + d.at.to_vec2()) * ppp),
                    moved: d.at - d.start,
                });
            }
            self.drag = None;
        } else if d.out {
            let rect = Rect::from_min_size(d.at - d.grab, vec2(width, 36.0));
            let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("tab-ghost")));
            if theme::dysto() {
                let outline = Stroke::new(1.0, dysto::ON);
                theme::paint_cut(&painter, rect, DYSTO_TAB_CUT, dysto::EDITOR_BG, outline);
            } else {
                let top = CornerRadius {
                    nw: 10,
                    ne: 10,
                    sw: 0,
                    se: 0,
                };
                painter.add(theme::glow(LINE, 10, 0.35).as_shape(rect, top));
                painter.rect_filled(rect, top, theme::BG);
                painter.rect_stroke(
                    rect,
                    top,
                    Stroke::new(1.0, tint(LINE, 0.6)),
                    egui::StrokeKind::Inside,
                );
            }
            let mut job = LayoutJob::simple_singleline(
                self.tabs[from].title(self.t().untitled),
                tab_font(),
                pick(tint(LINE, 0.25), dysto::BRIGHT),
            );
            job.wrap = TextWrapping {
                max_width: width - 28.0,
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let galley = painter.layout_job(job);
            let pos = pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0);
            painter.galley(pos, galley, TEXT);
        } else {
            let center = d.at.x - d.grab.x + width / 2.0;
            let to = slots
                .iter()
                .enumerate()
                .filter(|(j, s)| *j != from && s.center().x < center)
                .count();
            if to != from {
                let tab = self.tabs.remove(from);
                self.tabs.insert(to, tab);
                self.active = to;
                self.touch();
            }
        }
    }

    /// Minimize, maximize and close in the window's top right corner, down to the strip's bottom line.
    fn window_buttons(&mut self, ui: &mut Ui, window: Rect) {
        let t = self.t();
        let ctx = ui.ctx().clone();
        let maximized = self.fullscreen || ctx.input(|i| i.viewport().maximized == Some(true));
        let buttons = [
            (&icons::MINUS, t.minimize),
            if maximized {
                (&icons::COPY, t.restore)
            } else {
                (&icons::SQUARE, t.maximize)
            },
            (&icons::X, t.close),
        ];
        for (i, (icon, tooltip)) in buttons.into_iter().enumerate() {
            let left = window.right() - WINDOW_BUTTON * (3 - i) as f32;
            let rect = Rect::from_min_max(
                pos2(left, window.top()),
                pos2(left + WINDOW_BUTTON, ui.max_rect().bottom() - 1.0),
            );
            let response = ui
                .interact(rect, ui.scope_id().with(("window", i)), Sense::click())
                .on_hover_text(tooltip);
            let close = i == 2;
            if response.hovered() {
                let fill = if close {
                    pick(theme::DANGER, dysto::MAIN)
                } else {
                    pick(fade(LINE, 0.14), dysto::PRESSED)
                };
                ui.painter().rect_filled(rect, 0.0, fill);
            }
            let color = match (theme::dysto(), response.hovered()) {
                (false, true) => TEXT,
                (false, false) => tint(LINE, 0.55),
                (true, true) if close => dysto::BRIGHT,
                (true, true) => dysto::TEXT,
                (true, false) => dysto::MUTED,
            };
            icons::paint(
                ui,
                Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
                icon,
                color,
            );
            if response.clicked() {
                match i {
                    0 => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                    1 => self.actions.push(Action::Maximize),
                    _ => ctx.send_viewport_cmd(ViewportCommand::Close),
                }
            }
        }
    }

    fn menubar(&mut self, ui: &mut Ui) {
        let t = self.t();
        let (md, view) = (self.tab().md, self.tab().shown_view());
        let mut actions = Vec::new();
        let item =
            |ui: &mut Ui, actions: &mut Vec<Action>, label: &str, keys: &str, action: Action| {
                if ui
                    .add(
                        Button::new(label).shortcut_text(
                            RichText::new(keys)
                                .size(12.0)
                                .color(pick(MUTED, dysto::MUTED)),
                        ),
                    )
                    .clicked()
                {
                    actions.push(action);
                }
            };
        ui.horizontal_centered(|ui| {
            MenuBar::new().ui(ui, |ui| {
                MenuButton::new(menu_title(t.file)).ui(ui, |ui| {
                    ui.set_min_width(250.0);
                    item(ui, &mut actions, t.new_tab, "Ctrl+N", Action::NewTab);
                    item(ui, &mut actions, t.open, "Ctrl+O", Action::Open);
                    item(ui, &mut actions, t.save, "Ctrl+S", Action::Save);
                    item(ui, &mut actions, t.save_as, "Ctrl+Shift+S", Action::SaveAs);
                    ui.add_enabled_ui(self.tabs[self.active].path.is_some(), |ui| {
                        item(ui, &mut actions, t.reload, "F5", Action::Reload);
                    });
                    ui.separator();
                    item(ui, &mut actions, t.print, "Ctrl+P", Action::Print);
                    item(ui, &mut actions, t.export_pdf, "", Action::ExportPdf);
                    ui.separator();
                    item(
                        ui,
                        &mut actions,
                        t.close_tab,
                        "Ctrl+W",
                        Action::Close(self.tabs[self.active].id),
                    );
                });
                MenuButton::new(menu_title(t.edit)).ui(ui, |ui| {
                    ui.set_min_width(250.0);
                    item(ui, &mut actions, t.undo, "Ctrl+Z", Action::Undo);
                    item(ui, &mut actions, t.redo, "Ctrl+Y", Action::Redo);
                    ui.separator();
                    item(ui, &mut actions, t.cut, "Ctrl+X", Action::Cut);
                    item(ui, &mut actions, t.copy, "Ctrl+C", Action::Copy);
                    item(ui, &mut actions, t.paste, "Ctrl+V", Action::Paste);
                    ui.separator();
                    item(ui, &mut actions, t.find, "Ctrl+F", Action::Find(false));
                    item(ui, &mut actions, t.replace, "Ctrl+H", Action::Find(true));
                    item(ui, &mut actions, t.go_to, "Ctrl+G", Action::GoTo);
                    ui.separator();
                    item(ui, &mut actions, t.select_all, "Ctrl+A", Action::SelectAll);
                });
                MenuButton::new(menu_title(t.view)).ui(ui, |ui| {
                    ui.set_min_width(250.0);
                    item(ui, &mut actions, t.zoom_in, "Ctrl+Plus", Action::Zoom(10));
                    item(
                        ui,
                        &mut actions,
                        t.zoom_out,
                        "Ctrl+Minus",
                        Action::Zoom(-10),
                    );
                    item(ui, &mut actions, t.zoom_reset, "Ctrl+0", Action::ZoomReset);
                    ui.separator();
                    let mut wrap = self.wraps();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        if theme::switch(ui, &mut wrap, t.word_wrap).changed() {
                            actions.push(Action::Wrap);
                        }
                    });
                    ui.add_space(4.0);
                    item(ui, &mut actions, t.fullscreen, "F11", Action::Fullscreen);
                });
                // The menu bar takes the whole row, so the rest of the row goes in it.
                if md {
                    Self::format_bar(t, ui, view != View::Preview, &mut actions);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::icon_button(ui, &icons::GEAR, t.settings, true, false, false)
                        .clicked()
                    {
                        actions.push(Action::Settings);
                    }
                    if md {
                        ui.add_space(8.0);
                        // The switch is one widget, so it reads left to right in this right-to-left row.
                        let views = [View::Editor, View::Split, View::Preview];
                        let labels = [t.view_editor, t.view_split, t.view_preview];
                        let selected = views.iter().position(|v| *v == view).unwrap_or(1);
                        if let Some(i) = theme::pills(ui, &labels, selected) {
                            actions.push(Action::SetView(views[i]));
                        }
                    }
                });
            });
        });
        self.actions.extend(actions);
    }

    fn format_bar(t: &Dict, ui: &mut Ui, enabled: bool, actions: &mut Vec<Action>) {
        ui.add_space(14.0);
        let (rect, _) = ui.allocate_exact_size(vec2(1.0, 28.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, 0.0, pick(theme::hair(), dysto::LINE));
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.x = 2.0;
        let heading = theme::icon_button(ui, &icons::HEADING, t.heading, enabled, true, false);
        Popup::menu(&heading).show(|ui| {
            ui.set_min_width(190.0);
            for level in 1..=6 {
                if ui.button(fill(t.heading_n, &[&level])).clicked() {
                    actions.push(Action::Format(Fmt::Heading(level)));
                }
            }
            ui.separator();
            if ui.button(t.normal_text).clicked() {
                actions.push(Action::Format(Fmt::Heading(0)));
            }
        });
        let list = theme::icon_button(ui, &icons::LIST, t.list, enabled, true, false);
        Popup::menu(&list).show(|ui| {
            ui.set_min_width(190.0);
            for (label, kind) in [
                (t.bulleted, ListKind::Bullet),
                (t.numbered, ListKind::Numbered),
                (t.checklist, ListKind::Task),
            ] {
                if ui.button(label).clicked() {
                    actions.push(Action::Format(Fmt::List(kind)));
                }
            }
        });
        let buttons = [
            (
                &icons::BOLD,
                format!("{} (Ctrl+B)", t.bold),
                Fmt::Wrap("**"),
            ),
            (
                &icons::ITALIC,
                format!("{} (Ctrl+I)", t.italic),
                Fmt::Wrap("*"),
            ),
            (&icons::STRIKE, t.strike.to_owned(), Fmt::Wrap("~~")),
            (
                &icons::CODE,
                format!("{} ({})", t.code, editor::code_shortcut()),
                Fmt::Code,
            ),
            (&icons::LINK, format!("{} (Ctrl+K)", t.link), Fmt::Link),
            (&icons::TABLE, t.table.to_owned(), Fmt::Table),
        ];
        for (icon, tip, f) in buttons {
            if theme::icon_button(ui, icon, &tip, enabled, false, false).clicked() {
                actions.push(Action::Format(f));
            }
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let t = self.t();
        let tab = self.tab();
        let small = |s: String| {
            RichText::new(s)
                .size(12.0)
                .color(pick(MUTED, dysto::MUTED))
                .extra_letter_spacing(0.5)
        };
        let (line, col) = line_col(&tab.text, tab.cursor.end);
        let selected = tab.cursor.len();
        let chars = if selected > 0 {
            fill(t.chars_selected, &[&selected, &tab.chars])
        } else {
            fill(t.chars, &[&tab.chars])
        };
        let mut md = tab.md;
        let code = tab.code;
        let zoom = format!("{}%", self.settings.zoom);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.add_space(4.0);
            ui.label(small(fill(t.position, &[&line, &col])));
            ui.separator();
            ui.label(small(chars));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                // Code has no Markdown mode; Markdown has no other language.
                if code.is_none() && theme::switch(ui, &mut md, t.markdown).changed() {
                    self.actions.push(Action::Markdown(md));
                }
                if !md {
                    if code.is_none() {
                        ui.separator();
                    }
                    self.language_picker(ui, code);
                }
                ui.separator();
                ui.label(small(zoom));
                ui.separator();
            });
        });
    }

    /// The language the tab is colored in, with a list to pick another from: a search field over all of them.
    fn language_picker(&mut self, ui: &mut Ui, code: Option<&'static str>) {
        let t = self.t();
        let name = RichText::new(code.unwrap_or(t.plain_text))
            .size(12.0)
            .color(pick(MUTED, dysto::MUTED))
            .extra_letter_spacing(0.5);
        let button = ui
            .add(Button::new(name).frame_when_inactive(false))
            .on_hover_text(t.syntax);
        if button.clicked() {
            self.lang_search.clear();
        }
        let search = &mut self.lang_search;
        let mut picked = None;
        Popup::menu(&button)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .align(RectAlign::TOP_END)
            .show(|ui| {
                ui.set_width(240.0);
                let field = theme::field(ui, TextEdit::singleline(search).hint_text(t.find_hint));
                if button.clicked() {
                    field.request_focus();
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let query = search.to_lowercase();
                let mut first = None;
                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    let all = std::iter::once((t.plain_text, None)).chain(
                        highlight::languages()
                            .into_iter()
                            .map(|name| (name, Some(name))),
                    );
                    for (label, lang) in all {
                        if !label.to_lowercase().contains(&query) {
                            continue;
                        }
                        first.get_or_insert(lang);
                        if ui.add(Button::selectable(lang == code, label)).clicked() {
                            picked = Some(lang);
                        }
                    }
                });
                if enter && !query.is_empty() {
                    picked = picked.or(first);
                }
                if picked.is_some() {
                    ui.close();
                }
            });
        if let Some(lang) = picked {
            self.actions.push(Action::Language(lang));
        }
    }

    fn workspace(&mut self, ui: &mut Ui) {
        // Keeps the scroll bars clear of the window's resize edge.
        let rect = ui
            .max_rect()
            .with_max_x(ui.max_rect().right() - RESIZE_EDGE);
        if self.tab().shown_view() != View::Split || !self.settings.scroll_sync {
            self.sync.last = None;
        }
        match self.tab().shown_view() {
            View::Editor => self.editor_pane(ui, rect),
            View::Preview => self.preview_pane(ui, rect),
            View::Split => {
                let x = (rect.left() + rect.width() * self.settings.split).round();
                let (left, right) = (rect.with_max_x(x), rect.with_min_x(x + 1.0));
                if self.settings.scroll_sync {
                    self.scroll_lead(ui.ctx(), left, right);
                }
                // The preview first: the editor's scroll-to-cursor would otherwise scroll it too.
                self.preview_pane(ui, right);
                self.editor_pane(ui, left);
                if self.settings.scroll_sync {
                    self.sync_scroll(ui.ctx());
                }
                // The divider, on top of both panes: drag it to share the width differently.
                let handle =
                    Rect::from_center_size(pos2(x, rect.center().y), vec2(9.0, rect.height()));
                let response = ui.interact(handle, Id::unique("split"), Sense::drag());
                if let (true, Some(p)) = (response.dragged(), response.interact_pointer_pos()) {
                    self.settings.split = ((p.x - rect.left()) / rect.width()).clamp(0.15, 0.85);
                }
                if response.drag_stopped() {
                    self.save_settings();
                }
                let lit = response.hovered() || response.dragged();
                if lit {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                    ui.painter().rect_filled(
                        Rect::from_center_size(handle.center(), vec2(3.0, rect.height())),
                        0.0,
                        pick(fade(LINE, 0.25), dysto::LINE),
                    );
                }
                let line = match lit {
                    true => pick(LINE, dysto::ON),
                    false => pick(theme::hair(), dysto::LINE),
                };
                ui.painter()
                    .vline(x + 0.5, rect.y_range(), Stroke::new(1.0, line));
            }
        }
    }

    /// The pane the user scrolls, clicks or types in leads linked scrolling. Called before the panes are drawn,
    /// since a scroll area takes the wheel's movement out of the input.
    fn scroll_lead(&mut self, ctx: &Context, editor_rect: Rect, preview_rect: Rect) {
        let focused = ctx.memory(|m| m.has_focus(self.tab().editor_id()));
        let lead = ctx.input(|i| {
            let typed = focused
                && i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Text(_) | Event::Paste(_) | Event::Key { pressed: true, .. }
                    )
                });
            let scrolled = i.smooth_scroll_delta != Vec2::ZERO || i.pointer.any_down();
            match i.pointer.hover_pos() {
                _ if typed => Some(Pane::Editor),
                Some(p) if scrolled && preview_rect.contains(p) => Some(Pane::Preview),
                Some(p) if scrolled && editor_rect.contains(p) => Some(Pane::Editor),
                _ => None,
            }
        });
        self.sync.lead = lead.unwrap_or(self.sync.lead);
    }

    /// Scrolls the other pane of split view to where the leading one shows.
    fn sync_scroll(&mut self, ctx: &Context) {
        let sync = &mut self.sync;
        let tab = &mut self.tabs[self.active];
        let (e, e_max) = sync.editor;
        let (p, p_max) = (tab.preview.offset, tab.preview.max_offset);
        let anchors = crate::sync::anchors(&sync.tops, &tab.preview.marks, e_max, p_max);
        let (e_moved, p_moved) = match sync.last {
            Some((id, le, lp)) if id == tab.id => ((e - le).abs() > 0.5, (p - lp).abs() > 0.5),
            // A tab just shown in split view: the preview goes to where the editor is.
            _ => (true, false),
        };
        let (mut e_after, mut p_after) = (e, p);
        if p_moved && sync.lead == Pane::Preview {
            let to = crate::sync::map(&anchors, p, true);
            if (to - e).abs() > 0.5 {
                sync.editor_target = Some(to);
                e_after = to;
            }
        } else if e_moved || sync.lead == Pane::Editor {
            // From the editor, also while its text changes the preview's layout.
            let to = crate::sync::map(&anchors, e, false);
            if (to - p).abs() > 0.5 {
                tab.preview.target = Some(to);
                p_after = to;
            }
        }
        if (e_after, p_after) != (e, p) {
            ctx.request_repaint();
        }
        sync.last = Some((tab.id, e_after, p_after));
    }

    fn editor_pane(&mut self, ui: &mut Ui, rect: Rect) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect));
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        ui.painter()
            .rect_filled(rect, 0.0, pick(theme::EDITOR_BG, dysto::EDITOR_BG));
        if self.find.is_some() {
            self.find_bar(&mut ui);
        }
        self.editor(&mut ui);
    }

    fn editor(&mut self, ui: &mut Ui) {
        let t = self.t();
        let ctx = ui.ctx().clone();
        let size = 15.0 * self.zoom();
        let wrap = self.wraps();
        let colors = self.tabs[self.active].colors();
        let matches = self.matches();
        let current = self.current_match(&matches);
        let i = self.active;
        let id = self.tabs[i].editor_id();
        if self.tabs[i].restore_cursor {
            self.tabs[i].restore_cursor = false;
            editor::set_selection(&ctx, id, self.tabs[i].cursor.clone());
            self.scroll_to_cursor = true;
        }
        if std::mem::take(&mut self.focus_editor) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        let inject = std::mem::take(&mut self.inject);
        if !inject.is_empty() {
            ctx.input_mut(|input| input.events.extend(inject));
        }
        let mut changed = false;
        if let Some(edit) = editor::keys(ui, id, &self.tabs[i].text, self.tabs[i].md, t.link_text) {
            // Ctrl+arrows in a table only move the cursor.
            changed = edit.text != self.tabs[i].text;
            if changed {
                self.tabs[i].set_text(edit.text);
            }
            editor::set_selection(&ctx, id, edit.sel);
            self.scroll_to_cursor = true;
        }
        let pane = ui.available_size();
        let mut scroll = if wrap {
            ScrollArea::vertical()
        } else {
            ScrollArea::both()
        };
        if let Some(offset) = self.sync.editor_target.take() {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        let synced = self.settings.scroll_sync && self.tabs[i].shown_view() == View::Split;
        let tops = &mut self.sync.tops;
        let Tab {
            text,
            hl,
            md,
            cursor,
            id: tab_id,
            ..
        } = &mut self.tabs[i];
        let md = *md;
        // Code has line numbers, in a gutter the text starts after.
        let gutter = matches!(colors, Colors::Code(_))
            .then(|| editor::gutter_width(ui, text.matches('\n').count() + 1, size));
        let mut scroll_to_cursor = std::mem::take(&mut self.scroll_to_cursor);
        // Lines added or removed in a numbered list renumber it, unless it's Undo or Redo bringing back old text.
        let (lines_before, undo) = ui.input(|i| {
            let typed = i.events.iter().any(|e| {
                matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut)
                    || matches!(e, egui::Event::Key { pressed: true, .. })
            });
            let undo = i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: egui::Key::Z | egui::Key::Y, pressed: true, modifiers, .. } if modifiers.command)
            });
            (typed.then(|| text.matches('\n').count()), undo)
        });
        let out = scroll
            .id_salt(("editor", *tab_id))
            .auto_shrink(false)
            .show(ui, |ui| {
                let origin = ui.min_rect().top();
                let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, width: f32| {
                    hl.layout(
                        ui,
                        buffer.as_str(),
                        if wrap { width } else { f32::INFINITY },
                        size,
                        colors,
                        &matches,
                        current,
                    )
                };
                let indent = gutter.unwrap_or(0.0);
                let field = TextEdit::multiline(text)
                    .id(id)
                    .font(FontId::monospace(size))
                    .frame(Frame::NONE.inner_margin(Margin {
                        left: if gutter.is_some() { 12 } else { 20 },
                        right: 20,
                        top: 14,
                        bottom: 0,
                    }))
                    .desired_width(f32::INFINITY)
                    .min_size(vec2(pane.x - indent, pane.y))
                    .lock_focus(true)
                    .layouter(&mut layouter);
                // The gutter is painted over the space left of the text field (`Margin` can't be that wide).
                let output = if gutter.is_some() {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(indent);
                        field.show(ui)
                    })
                    .inner
                } else {
                    field.show(ui)
                };
                changed |= output.response.changed();
                if let Some(range) = output.cursor_range {
                    let [a, b] = range.sorted_cursors();
                    *cursor = a.index.into()..b.index.into();
                }
                let lines_changed = lines_before.is_some_and(|n| n != text.matches('\n').count());
                if output.response.changed() && md && lines_changed && !undo {
                    let edit = format::renumber(format::Edit {
                        text: text.clone(),
                        sel: cursor.clone(),
                    });
                    if edit.text != *text {
                        *text = edit.text;
                        *cursor = edit.sel.clone();
                        editor::set_selection(ui.ctx(), id, edit.sel);
                        ui.ctx().request_repaint();
                    }
                }
                hl.paint_strikes(ui, &output.galley, output.galley_pos);
                if let Some(width) = gutter {
                    editor::paint_line_numbers(
                        ui,
                        &output.galley,
                        output.galley_pos,
                        size,
                        width,
                        cursor.end,
                    );
                }
                if synced {
                    // Where each line starts: the first row after a line break.
                    tops.clear();
                    let mut starts = true;
                    for row in &output.galley.rows {
                        if starts {
                            tops.push(output.galley_pos.y + row.pos.y - origin);
                        }
                        starts = row.ends_with_newline;
                    }
                }
                if std::mem::take(&mut scroll_to_cursor) {
                    let at = output
                        .galley
                        .pos_from_cursor(CCursor::new(cursor.end))
                        .translate(output.galley_pos.to_vec2());
                    ui.scroll_to_rect(at.expand2(vec2(size, size * 2.0)), None);
                }
                // Room to scroll the last line up to the middle.
                ui.add_space(pane.y * 0.4);
            });
        let max = (out.content_size.y - out.inner_rect.height()).max(0.0);
        self.sync.editor = (out.state.clamped_offset().y, max);
        if changed {
            let tab = &mut self.tabs[i];
            tab.chars = tab.text.chars().count();
            self.touch();
        }
    }

    fn preview_pane(&mut self, ui: &mut Ui, rect: Rect) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect));
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        let zoom = self.zoom();
        let wide = self.settings.wide_split || self.tab().shown_view() == View::Preview;
        let copy = self.settings.copy_code;
        let Tab {
            preview,
            text,
            path,
            id,
            ..
        } = &mut self.tabs[self.active];
        let clicked = preview.show(
            &mut ui,
            text,
            path.as_deref(),
            zoom,
            wide,
            copy,
            ("preview", *id),
        );
        if let Some(target) = clicked {
            self.open_link(target);
        }
    }

    // ── Dialogs ───────────────────────────────────────────────────────

    fn heading(ui: &mut Ui, text: &str, color: Color32) {
        let font = if theme::dysto() {
            theme::DISPLAY
        } else {
            theme::NEON
        };
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::new(22.0, family(font)))
                    .color(color),
            )
        });
    }

    fn dialogs(&mut self, ctx: &Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let t = self.t();
        self.dialog = match dialog {
            Dialog::SavePrompt(id) => {
                let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return;
                };
                let name = self.tabs[i].title(t.untitled);
                let mut choice = None;
                let response = modal(ctx, "save-prompt", |ui| {
                    ui.set_width(380.0);
                    ui.spacing_mut().item_spacing.y = 14.0;
                    Self::heading(
                        ui,
                        &fill(t.save_prompt, &[&name]),
                        pick(TEXT, dysto::BRIGHT),
                    );
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(t.save_prompt_hint)
                                .size(13.0)
                                .color(pick(MUTED, dysto::MUTED)),
                        )
                    });
                    choice = theme::button_row(
                        ui,
                        &[
                            (t.save, ButtonKind::Primary),
                            (t.dont_save, ButtonKind::Danger),
                            (t.cancel, ButtonKind::Normal),
                        ],
                    );
                });
                match choice {
                    Some(0) => {
                        if self.save(i) {
                            self.take_tab(i);
                        } else {
                            self.closing = false;
                        }
                        None
                    }
                    Some(1) => {
                        self.take_tab(i);
                        None
                    }
                    None if !response.should_close() => Some(Dialog::SavePrompt(id)),
                    // Cancel stops closing the window too.
                    _ => {
                        self.closing = false;
                        None
                    }
                }
            }
            Dialog::ReloadPrompt(id) => {
                let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return;
                };
                let name = self.tabs[i].title(t.untitled);
                let mut choice = None;
                let response = modal(ctx, "reload-prompt", |ui| {
                    ui.set_width(380.0);
                    ui.spacing_mut().item_spacing.y = 14.0;
                    Self::heading(
                        ui,
                        &fill(t.reload_prompt, &[&name]),
                        pick(theme::DANGER, dysto::RED),
                    );
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(t.reload_prompt_hint)
                                .size(13.0)
                                .color(pick(MUTED, dysto::MUTED)),
                        )
                    });
                    choice = theme::button_row(
                        ui,
                        &[
                            (t.reload, ButtonKind::Danger),
                            (t.cancel, ButtonKind::Normal),
                        ],
                    );
                });
                match choice {
                    Some(0) => {
                        self.reload(i);
                        None
                    }
                    None if !response.should_close() => Some(Dialog::ReloadPrompt(id)),
                    _ => None,
                }
            }
            Dialog::Settings => {
                let mut lang = self.settings.lang;
                let mut wrap = self.settings.wrap;
                let mut code_wrap = self.settings.code_wrap;
                let mut wide = self.settings.wide_split;
                let mut sync = self.settings.scroll_sync;
                let mut speed = self.settings.scroll_speed;
                let mut look = self.settings.look;
                let mut preview = self.settings.dysto_preview;
                let mut copy = self.settings.copy_code;
                let mut changelog = false;
                let mut licenses = false;
                let mut done = false;
                let response = modal(ctx, "settings", |ui| {
                    ui.set_width(340.0);
                    ui.spacing_mut().item_spacing.y = 14.0;
                    let logo = pick(theme::LOGO, dysto::RED);
                    ui.vertical_centered(|ui| theme::neon_text(ui, "DYSTOPAD", 30.0, logo));
                    ui.horizontal(|ui| {
                        ui.label(t.language);
                        ComboBox::from_id_salt("language")
                            .selected_text(lang.name())
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for l in Lang::ALL {
                                    ui.selectable_value(&mut lang, l, l.name());
                                }
                            });
                    });
                    let look_name = |l: Look| match l {
                        Look::Dysto => t.look_dysto,
                        Look::Neon => t.look_neon,
                    };
                    ui.horizontal(|ui| {
                        ui.label(t.look);
                        ComboBox::from_id_salt("look")
                            .selected_text(look_name(look))
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for l in [Look::Dysto, Look::Neon] {
                                    ui.selectable_value(&mut look, l, look_name(l));
                                }
                            });
                    });
                    theme::switch(ui, &mut wrap, t.word_wrap);
                    theme::switch(ui, &mut code_wrap, t.code_wrap);
                    theme::switch(ui, &mut wide, t.wide_split);
                    theme::switch(ui, &mut sync, t.scroll_sync);
                    theme::switch(ui, &mut copy, t.copy_code);
                    // The Dysto preview only exists in the Dysto look.
                    ui.add_enabled_ui(look == Look::Dysto, |ui| {
                        theme::switch(ui, &mut preview, t.dysto_preview)
                    });
                    let shown = format!("{speed:.2}×")
                        .replace(".00", "")
                        .replace(".50", ".5");
                    theme::slider(ui, &mut speed, 0.5..=3.0, 0.25, t.scroll_speed, &shown);
                    ui.vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            let version = fill(t.version, &[&VERSION]);
                            let muted = |text: &str| {
                                RichText::new(text)
                                    .size(13.0)
                                    .color(pick(MUTED, dysto::MUTED))
                            };
                            let link = |ui: &mut Ui, text: &str| {
                                let text = RichText::new(text)
                                    .size(13.0)
                                    .color(pick(tint(LINE, 0.5), dysto::RED))
                                    .underline();
                                ui.add(egui::Label::new(text).sense(Sense::click()))
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                            };
                            let width = ui
                                .painter()
                                .layout_no_wrap(
                                    format!("{version} · {} · {}", t.changelog, t.licenses),
                                    FontId::proportional(13.0),
                                    MUTED,
                                )
                                .size()
                                .x;
                            ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.label(muted(&format!("{version} · ")));
                            changelog = link(ui, t.changelog);
                            ui.label(muted(" · "));
                            licenses = link(ui, t.licenses);
                        });
                    });
                    done = theme::button_row(ui, &[(t.done, ButtonKind::Primary)]).is_some();
                });
                let s = &mut self.settings;
                let new = (
                    lang, wrap, code_wrap, wide, sync, speed, look, preview, copy,
                );
                let old = (
                    s.lang,
                    s.wrap,
                    s.code_wrap,
                    s.wide_split,
                    s.scroll_sync,
                    s.scroll_speed,
                    s.look,
                    s.dysto_preview,
                    s.copy_code,
                );
                if new != old {
                    (
                        s.lang,
                        s.wrap,
                        s.code_wrap,
                        s.wide_split,
                        s.scroll_sync,
                        s.scroll_speed,
                        s.look,
                        s.dysto_preview,
                        s.copy_code,
                    ) = new;
                    self.save_settings();
                }
                if licenses && let Err(e) = licenses::open() {
                    self.toast(fill(t.licenses_failed, &[&e]));
                }
                if changelog {
                    Some(Dialog::Changelog(Box::default()))
                } else if done || response.should_close() {
                    self.focus_editor = true;
                    None
                } else {
                    Some(Dialog::Settings)
                }
            }
            Dialog::Changelog(mut preview) => {
                let screen = ctx.content_rect();
                let mut close = false;
                let response = modal(ctx, "changelog", |ui| {
                    ui.set_width((screen.width() * 0.9).min(720.0));
                    ui.spacing_mut().item_spacing.y = 14.0;
                    Self::heading(ui, t.changelog, pick(TEXT, dysto::BRIGHT));
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), (screen.height() * 0.62).min(560.0)),
                        Sense::hover(),
                    );
                    let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
                    inner.set_clip_rect(rect);
                    let _ = preview.show(
                        &mut inner,
                        CHANGELOG,
                        None,
                        0.875,
                        false,
                        false,
                        "changelog",
                    );
                    close = theme::button_row(ui, &[(t.close, ButtonKind::Primary)]).is_some();
                });
                if close || response.should_close() {
                    self.focus_editor = true;
                    None
                } else {
                    Some(Dialog::Changelog(preview))
                }
            }
            Dialog::GoTo { mut line, focus } => {
                let mut go = false;
                let mut cancel = false;
                let response = modal(ctx, "go-to", |ui| {
                    ui.set_width(300.0);
                    ui.spacing_mut().item_spacing.y = 14.0;
                    Self::heading(ui, t.go_to.trim_end_matches('…'), pick(TEXT, dysto::BRIGHT));
                    ui.vertical_centered(|ui| {
                        let field = theme::field(
                            ui,
                            TextEdit::singleline(&mut line)
                                .hint_text(t.line_number)
                                .desired_width(200.0),
                        );
                        if focus {
                            field.request_focus();
                        }
                        go = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    });
                    match theme::button_row(
                        ui,
                        &[(t.go, ButtonKind::Primary), (t.cancel, ButtonKind::Normal)],
                    ) {
                        Some(0) => go = true,
                        Some(_) => cancel = true,
                        None => {}
                    }
                });
                if go {
                    if let Ok(n) = line.trim().parse::<usize>() {
                        let tab = &mut self.tabs[self.active];
                        let start: usize = tab
                            .text
                            .split('\n')
                            .take(n.max(1) - 1)
                            .map(|l| l.chars().count() + 1)
                            .sum();
                        let start = start.min(tab.chars);
                        tab.cursor = start..start;
                        editor::set_selection(ctx, tab.editor_id(), start..start);
                        self.scroll_to_cursor = true;
                    }
                    self.focus_editor = true;
                    None
                } else if cancel || response.should_close() {
                    self.focus_editor = true;
                    None
                } else {
                    Some(Dialog::GoTo { line, focus: false })
                }
            }
        };
    }

    fn toasts(&mut self, ctx: &Context) {
        self.toasts
            .retain(|(_, at)| at.elapsed() < Duration::from_secs(6));
        if self.toasts.is_empty() {
            return;
        }
        Area::new(Id::unique("toasts"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -48.0))
            .order(Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                for (message, _) in &self.toasts {
                    if theme::dysto() {
                        // Errors: a red outline, no glow.
                        cut_frame(ui, dysto::POPUP, dysto::RED, |ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(16, 8))
                                .show(ui, |ui| ui.label(RichText::new(message).color(dysto::TEXT)))
                                .response
                                .rect
                        });
                        continue;
                    }
                    Frame::new()
                        .fill(Color32::from_rgb(0x0b, 0x07, 0x10))
                        .stroke(Stroke::new(1.0, theme::DANGER))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(16, 8))
                        .shadow(theme::glow(theme::DANGER, 14, 0.5))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(message).color(Color32::from_rgb(0xff, 0xd5, 0xdd)),
                            )
                        });
                }
            });
        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

impl Window {
    /// `alone`: the only window shown, which closes without asking, and ends DystoPad.
    fn ui(&mut self, ui: &mut Ui, alone: bool) {
        let ctx = ui.ctx().clone();
        self.frames = self.frames.saturating_add(1);
        if self.frames < 5 {
            // Start maximized on screens where the default size would not fit.
            if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
                if screen.x < 1480.0 || screen.y < 960.0 {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
                }
                self.frames = 5;
            }
        }
        // egui-winit gives winit the smallest size in pixels, so on a monitor with less scaling the window
        // couldn't snap to half of it.
        let scale = ctx.pixels_per_point();
        if self.scale != scale {
            if self.scale != 0.0 {
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE.into()));
            }
            self.scale = scale;
        }
        #[cfg(windows)]
        crate::win32::type_ctrl_alt(&ctx);
        editor::learn_layout(&ctx);
        let speed = self.settings.scroll_speed;
        if speed != 1.0 {
            ctx.input_mut(|i| i.smooth_scroll_delta *= speed);
        }
        self.receive(&ctx);
        self.shortcuts(&ctx);
        for action in std::mem::take(&mut self.actions) {
            self.run(&ctx, action);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if alone {
                self.gone = true;
            } else {
                // eframe would end with its root window; `App` hides that one once its tabs are gone.
                if self.viewport == ViewportId::ROOT {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                }
                self.closing = true;
            }
        }
        self.close_tabs();

        if theme::dysto() {
            // The bars' dividers (panel lines, separators): Dysto's line.
            ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(1.0, dysto::LINE);
        }
        let bar = |top: i8| {
            Frame::new()
                .fill(pick(theme::BG, dysto::BG))
                .inner_margin(Margin {
                    left: 10,
                    right: 10,
                    top,
                    bottom: 0,
                })
        };
        Panel::top("tabs")
            .frame(bar(8))
            .resizable(false)
            .show_separator_line(false)
            .show(ui, |ui| self.tab_strip(ui));
        Panel::top("menu")
            .frame(bar(0))
            .resizable(false)
            .exact_size(46.0)
            .show(ui, |ui| self.menubar(ui));
        Panel::bottom("status")
            .frame(bar(0))
            .resizable(false)
            .exact_size(32.0)
            .show(ui, |ui| self.status_bar(ui));
        CentralPanel::no_frame().show(ui, |ui| self.workspace(ui));
        if !self.fullscreen && ctx.input(|i| i.viewport().maximized != Some(true)) {
            resize_edges(ui);
        }
        self.dialogs(&ctx);
        self.toasts(&ctx);

        let title = format!("{} - DystoPad", self.tab().title(self.t().untitled));
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if !self.actions.is_empty() {
            ctx.request_repaint();
        }
    }
}

/// The color for the look in use: `neon` in the Neon look, `dysto` in the Dysto one.
fn pick(neon: Color32, dysto: Color32) -> Color32 {
    if theme::dysto() { dysto } else { neon }
}

/// The tabs' font: Chakra Petch in the Dysto look, Quicksand in the Neon one; the same size.
fn tab_font() -> FontId {
    match theme::dysto() {
        true => FontId::new(14.0, family(theme::DISPLAY)),
        false => FontId::proportional(14.0),
    }
}

/// A menu bar title: Dysto's text color; in the Neon look the style's.
fn menu_title(title: &str) -> RichText {
    match theme::dysto() {
        true => RichText::new(title).color(dysto::TEXT),
        false => RichText::new(title),
    }
}

/// How far the Dysto tabs' top-left corner is cut.
const DYSTO_TAB_CUT: f32 = 8.0;

/// Dysto's selected tab: its top-left corner cut, an `ON` outline, open at the bottom into the bar below.
fn paint_dysto_tab(painter: &egui::Painter, rect: Rect) {
    let c = DYSTO_TAB_CUT;
    let (l, r, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom() + 1.0);
    let fill = vec![
        pos2(l + c, t),
        pos2(r, t),
        pos2(r, b),
        pos2(l, b),
        pos2(l, t + c),
    ];
    painter.add(Shape::convex_polygon(fill, dysto::EDITOR_BG, Stroke::NONE));
    let (l, r, t) = (l + 0.5, r - 0.5, t + 0.5);
    let outline = vec![
        pos2(l, b),
        pos2(l, t + c - 0.5),
        pos2(l + c - 0.5, t),
        pos2(r, t),
        pos2(r, b),
    ];
    painter.add(Shape::line(outline, Stroke::new(1.0, dysto::ON)));
}

/// Dysto's frame for dialogs, the find bar and toasts: a `Frame` can't cut corners, so the cut shape is painted under
/// what `add` draws, around the rect it returns, with a 1px outline. Paints nothing in the Neon look.
fn cut_frame(ui: &mut Ui, fill: Color32, outline: Color32, add: impl FnOnce(&mut Ui) -> Rect) {
    let under = ui.painter().add(Shape::Noop);
    let rect = add(ui);
    if theme::dysto() {
        let points = theme::cut_points(rect.shrink(0.5), dysto::CUT_FRAME - 0.5);
        let shape = Shape::convex_polygon(points, fill, Stroke::new(1.0, outline));
        ui.painter().set(under, shape);
    }
}

/// A dialog: `neon_box` in the Neon look, a cut frame with an `ON` outline in the Dysto one.
fn modal(ctx: &Context, id: &str, add: impl FnOnce(&mut Ui)) -> egui::ModalResponse<()> {
    let margin = Margin::symmetric(26, 22);
    let (frame, backdrop) = match theme::dysto() {
        true => (
            Frame::new().inner_margin(margin),
            Color32::from_black_alpha(153),
        ),
        false => (
            theme::neon_box(LINE),
            Color32::from_rgba_unmultiplied(1, 1, 6, 184),
        ),
    };
    Modal::new(Id::unique(id))
        .frame(frame)
        .backdrop_color(backdrop)
        .show(ctx, |ui| {
            cut_frame(ui, dysto::POPUP, dysto::ON, |ui| {
                add(ui);
                ui.min_rect() + margin
            })
        })
}

/// The window has no frame, so its outermost pixels resize it. Registered after everything else, so they win.
fn resize_edges(ui: &mut Ui) {
    const CORNER: f32 = 12.0;
    let w = ui.ctx().content_rect();
    let (l, r, t, b) = (w.left(), w.right(), w.top(), w.bottom());
    let at = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    use CursorIcon as C;
    use ResizeDirection as D;
    // Corners last, so they win over the sides.
    let edges = [
        (at(l, t, r, t + RESIZE_EDGE), D::North, C::ResizeNorth),
        (at(l, b - RESIZE_EDGE, r, b), D::South, C::ResizeSouth),
        (at(l, t, l + RESIZE_EDGE, b), D::West, C::ResizeWest),
        (at(r - RESIZE_EDGE, t, r, b), D::East, C::ResizeEast),
        (
            at(l, t, l + CORNER, t + CORNER),
            D::NorthWest,
            C::ResizeNorthWest,
        ),
        (
            at(r - CORNER, t, r, t + CORNER),
            D::NorthEast,
            C::ResizeNorthEast,
        ),
        (
            at(l, b - CORNER, l + CORNER, b),
            D::SouthWest,
            C::ResizeSouthWest,
        ),
        (
            at(r - CORNER, b - CORNER, r, b),
            D::SouthEast,
            C::ResizeSouthEast,
        ),
    ];
    for (i, (rect, direction, cursor)) in edges.into_iter().enumerate() {
        let response = ui.interact(rect, Id::unique(("resize", i)), Sense::drag());
        if response.hovered() {
            ui.ctx().set_cursor_icon(cursor);
            // On the press, not once a drag is recognized, so the edge doesn't lag behind the mouse.
            if ui.input(|i| i.pointer.primary_pressed()) {
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::BeginResize(direction));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_tabs_are_named_after_their_first_words() {
        assert_eq!(
            first_words("\n\n  12 Okay   some insight\nmore").as_deref(),
            Some("12 Okay some insight")
        );
        assert_eq!(
            first_words("# Weekend plans\n- a").as_deref(),
            Some("Weekend plans")
        );
        assert_eq!(first_words("- [ ] buy milk").as_deref(), Some("buy milk"));
        assert_eq!(first_words("  \n\n"), None);
        assert_eq!(
            first_words(&"long ".repeat(20)).unwrap().chars().count(),
            40
        );
    }

    /// Wheel over the editor in split view: the preview follows. Then over the preview: the editor follows.
    #[test]
    fn split_view_scrolls_together() {
        let dir = std::env::temp_dir().join(format!("dystopad-test-{}", std::process::id()));
        // Safety: set before anything reads it; the test touches no other environment.
        unsafe { std::env::set_var("DYSTOPAD_DATA_DIR", &dir) };
        let ctx = Context::default();
        theme::install_fonts(&ctx);
        egui_extras::install_image_loaders(&ctx);
        let mut tab = Tab::new();
        let mut text = String::new();
        for i in 0..60 {
            text.push_str(&format!("## Section {i}\n\nSome text for section {i}.\n\n"));
        }
        tab.set_text(text);
        tab.md = true;
        tab.view = View::Split;
        let mut w = Window::new(
            ViewportId::ROOT,
            ViewportBuilder::default(),
            Settings::default(),
            vec![tab],
        );
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0));
        let frame = |w: &mut Window, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| w.ui(ui, true));
            out.textures_delta.clear();
        };
        let wheel = |at: Pos2| {
            vec![
                Event::PointerMoved(at),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -600.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                },
            ]
        };
        for _ in 0..3 {
            frame(&mut w, vec![]);
        }
        let section_at_top = |w: &Window, offset: f32, marks: bool| {
            // The last section that starts above the offset, in the editor's lines or the preview's blocks.
            let tab = &w.tabs[0];
            if marks {
                let line = tab
                    .preview
                    .marks
                    .iter()
                    .rev()
                    .find(|m| m.1 <= offset + 1.0)
                    .unwrap()
                    .0;
                line / 4
            } else {
                let line = w
                    .sync
                    .tops
                    .iter()
                    .rposition(|&t| t <= offset + 1.0)
                    .unwrap();
                line / 4
            }
        };
        let mut before = 0.0;
        for (pos, pane) in [
            (pos2(300.0, 400.0), "editor"),
            (pos2(900.0, 400.0), "preview"),
        ] {
            for _ in 0..2 {
                frame(&mut w, wheel(pos));
            }
            for _ in 0..40 {
                frame(&mut w, vec![Event::PointerMoved(pos)]);
            }
            let (e, p) = (w.sync.editor.0, w.tabs[0].preview.offset);
            assert!(
                e > before + 300.0 && p > 300.0,
                "after scrolling the {pane}: editor {e}, preview {p}"
            );
            before = e;
            assert_eq!(
                section_at_top(&w, e, false),
                section_at_top(&w, p, true),
                "{pane}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Where a text (or, ending in "…", the start of one) is drawn in a frame's shapes.
    fn find_text(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<Rect> {
        fn walk(shape: &egui::Shape, text: &str) -> Option<Rect> {
            let found = |t: &str| match text.strip_suffix('…') {
                Some(start) => t.starts_with(start),
                None => t == text,
            };
            match shape {
                egui::Shape::Text(t) if found(t.galley.text()) => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, text)),
                _ => None,
            }
        }
        shapes.iter().rev().find_map(|c| walk(&c.shape, text))
    }

    #[test]
    fn code_files_have_colors_line_numbers_and_a_language_picker() {
        let dir = std::env::temp_dir().join(format!("dystopad-code-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Safety: set before anything reads it; the test touches no other environment.
        unsafe { std::env::set_var("DYSTOPAD_DATA_DIR", &dir) };
        let file = dir.join("main.rs");
        let source: String = (0..400)
            .map(|i| format!("fn f{i}() -> u32 {{ {i} }} // a comment that is fairly long, to be cut off at the right edge\n"))
            .collect();
        std::fs::write(&file, &source).unwrap();
        let ctx = Context::default();
        theme::install_fonts(&ctx);
        let mut w = Window::new(
            ViewportId::ROOT,
            ViewportBuilder::default(),
            Settings::default(),
            vec![],
        );
        w.open_path(file.clone());
        assert_eq!(w.tabs.len(), 1);
        assert_eq!(w.tab().colors(), Colors::Code("Rust"));
        assert!(!w.wraps(), "code isn't wrapped by default");
        // The smallest window the app must fit.
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1093.0, 560.0));
        let frame = |w: &mut Window, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| w.ui(ui, true));
            out.textures_delta.clear();
            out.shapes
        };
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes = frame(&mut w, vec![]);
        }
        // Line numbers in the gutter, left of the text.
        let one = find_text(&shapes, "1").expect("line number 1");
        let code = find_text(&shapes, "fn f0()…").expect("the code");
        assert!(one.right() < code.left(), "{one:?} {code:?}");
        // The status bar names the language; its list picks another, here by searching.
        let label = find_text(&shapes, "Rust").expect("the language in the status bar");
        assert!(screen.contains_rect(label));
        let click = |at: Pos2| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(&mut w, click(label.center()));
        let shapes = frame(&mut w, vec![]);
        let popup = ctx.memory(|m| {
            m.layer_ids()
                .filter(|l| l.order == Order::Foreground && m.areas().is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .find(|r| r.height() > 200.0)
        });
        let popup = popup.expect("the language list");
        assert!(screen.contains_rect(popup), "{popup:?}");
        assert!(find_text(&shapes, "Ada").is_some());
        frame(&mut w, vec![Event::Text("tom".into())]);
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&mut w, vec![key(Key::Enter)]);
        frame(&mut w, vec![]);
        assert_eq!(w.tab().code, Some("TOML"));

        // Back to plain text: the Markdown switch is back, and the language stays plain after a restart.
        w.run(&ctx, Action::Language(None));
        let saved = w.tab().saved();
        assert_eq!(saved.code.as_deref(), Some(""));
        assert_eq!(Tab::restore(saved).code, None);
        // A session from before code files takes the language from the file name.
        let mut old = w.tab().saved();
        old.code = None;
        assert_eq!(Tab::restore(old).code, Some("Rust"));
        w.run(&ctx, Action::Language(Some("Rust")));
        assert_eq!(Tab::restore(w.tab().saved()).code, Some("Rust"));

        // Settings, with the switch for wrapping code, still fit.
        w.dialog = Some(Dialog::Settings);
        for _ in 0..3 {
            frame(&mut w, vec![]);
        }
        // In every language, the line with the version and the links leaves the dialog at its width.
        for lang in Lang::ALL {
            w.settings.lang = lang;
            for _ in 0..3 {
                frame(&mut w, vec![]);
            }
            let dialog = ctx.memory(|m| m.area_rect(Id::unique("settings"))).unwrap();
            assert!(screen.contains_rect(dialog), "{dialog:?}");
            // 340 wide plus its margins (392 in the Dysto look, 395 in the Neon one, which has a 1.5 px outline).
            assert!(dialog.width() < 400.0, "{lang:?}: {dialog:?}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Settings, with the Look row and the Dysto Preview switch, fit the smallest window in English and German.
    #[test]
    fn settings_with_look_fit() {
        let dir = std::env::temp_dir().join(format!("dystopad-look-{}", std::process::id()));
        // Safety: set before anything reads it; the test touches no other environment.
        unsafe { std::env::set_var("DYSTOPAD_DATA_DIR", &dir) };
        let ctx = Context::default();
        theme::install_fonts(&ctx);
        let mut w = Window::new(
            ViewportId::ROOT,
            ViewportBuilder::default(),
            Settings::default(),
            vec![Tab::new()],
        );
        w.dialog = Some(Dialog::Settings);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1093.0, 560.0));
        for lang in [Lang::En, Lang::De] {
            w.settings.lang = lang;
            let mut shapes = Vec::new();
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| w.ui(ui, true));
                out.textures_delta.clear();
                shapes = out.shapes;
            }
            let t = lang.dict();
            let dialog = ctx.memory(|m| m.area_rect(Id::unique("settings"))).unwrap();
            // 392×417 in the Dysto look.
            assert!(screen.contains_rect(dialog), "{lang:?}: {dialog:?}");
            for text in [t.look, t.dysto_preview, t.copy_code, t.done] {
                let at = find_text(&shapes, text).unwrap_or_else(|| panic!("{lang:?}: {text}"));
                assert!(dialog.contains_rect(at), "{lang:?}: {text} at {at:?}");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn positions() {
        assert_eq!(line_col("ab\ncd", 4), (2, 2));
        assert_eq!(line_col("äö", 2), (1, 3));
        assert_eq!(char_to_byte("äb", 1), 2);
        assert_eq!(byte_to_char("äb", 2), 1);
    }
}
