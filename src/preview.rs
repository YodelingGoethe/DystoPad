//! The Markdown preview, laid out like GitHub's dark theme (github-markdown-css), scaled with the zoom.
//! Sizes are GitHub's CSS pixels times `z`. With "Dysto Preview" on (`theme::dysto_preview`) it takes the Dysto
//! look's colors, fonts and cut corners instead; code colors and alerts stay GitHub's.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{
    Align, Color32, FontFamily, FontId, Galley, Label, Pos2, Rect, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use pulldown_cmark::Alignment;

use crate::highlight::{self, Span};
use crate::markdown::{self, Alert, Block, Doc, Inlines, Item, Piece, Style};
use crate::theme::{self, DISPLAY, GH, GH_BOLD, MONO_BOLD, UI_BOLD, dysto, family};
use crate::{files, format, icons, mermaid};

const fn rgba(hex: u32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, a)
}

pub const BG: Color32 = rgba(0x0d1117, 0xff);
const FG: Color32 = rgba(0xf0f6fc, 0xff);
const MUTED: Color32 = rgba(0x9198a1, 0xff);
const LINK: Color32 = rgba(0x4493f8, 0xff);
const BORDER: Color32 = rgba(0x3d444d, 0xff);
const BORDER_MUTED: Color32 = rgba(0x3d444d, 0xb3);
const CODE_BG: Color32 = rgba(0x151b23, 0xff);
const INLINE_CODE_BG: Color32 = rgba(0x656c76, 0x33);
const CHECKED: Color32 = rgba(0x1f6feb, 0xff);

/// The colors the preview is drawn in: GitHub's dark theme or the Dysto look's.
struct Palette {
    bg: Color32,
    fg: Color32,
    muted: Color32,
    link: Color32,
    border: Color32,
    border_muted: Color32,
    code_bg: Color32,
    inline_code_bg: Color32,
    /// A ticked checkbox and its tick, and the border and inside of an empty one.
    checked: Color32,
    tick: Color32,
    unchecked: Color32,
    unchecked_bg: Color32,
}

const GITHUB: Palette = Palette {
    bg: BG,
    fg: FG,
    muted: MUTED,
    link: LINK,
    border: BORDER,
    border_muted: BORDER_MUTED,
    code_bg: CODE_BG,
    inline_code_bg: INLINE_CODE_BG,
    checked: CHECKED,
    tick: Color32::WHITE,
    unchecked: MUTED,
    unchecked_bg: Color32::TRANSPARENT,
};

const DYSTO: Palette = Palette {
    bg: dysto::EDITOR_BG,
    fg: dysto::TEXT,
    muted: dysto::MUTED,
    link: dysto::RED,
    border: dysto::LINE,
    border_muted: dysto::LINE,
    code_bg: dysto::PREVIEW_CODE_BG,
    // GitHub's translucent grey, warmed to red.
    inline_code_bg: rgba(0x8a5a5a, 0x33),
    checked: dysto::MAIN,
    tick: dysto::EDITOR_BG,
    unchecked: dysto::EDGE,
    unchecked_bg: dysto::FIELD,
};

#[derive(Default)]
pub struct Preview {
    hash: u64,
    doc: Doc,
    /// Highlighting is slow, so a code block keeps its colors while other parts of the document change.
    code: HashMap<u64, Arc<Vec<Span>>>,
    /// Mermaid diagrams as SVG (`None` if they have errors) and whether the document still has them.
    mermaid: HashMap<u64, Diagram>,
    /// A `#anchor` that was clicked; the preview scrolls there when it draws it.
    scroll_to: Option<String>,
    /// `scroll_to` was already there when the last frame began; one that isn't found in a whole frame is dropped.
    scroll_waited: bool,
    /// How far the preview is scrolled down, and how far it can be, in points.
    pub offset: f32,
    pub max_offset: f32,
    /// Where each top-level block was drawn: its source line and its top, from the top of the content.
    pub marks: Vec<(usize, f32)>,
    /// An offset to scroll to in the next frame (linked scrolling).
    pub target: Option<f32>,
    /// The preview was last drawn in the Dysto look; its diagrams are redrawn when that changes.
    dysto: bool,
}

type Diagram = (Option<Arc<[u8]>>, bool);

fn diagram_uri(hash: u64) -> String {
    format!("bytes://mermaid-{hash:x}.svg")
}

/// How a piece of text looks where it is.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    color: Color32,
    bold: bool,
    /// A heading: the display font in the Dysto look.
    heading: bool,
    /// Line height as a factor of the size.
    line: f32,
}

fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// `#Some-Heading`, `#user-content-some-heading` and `#fn-1` all name the same places as the ids here.
fn anchor(target: &str) -> String {
    let target = target.trim_start_matches('#');
    target
        .strip_prefix("user-content-")
        .unwrap_or(target)
        .to_lowercase()
}

impl Preview {
    /// Draws the document, in GitHub's 980 px column or, if `full_width`, across the whole pane, with copy buttons
    /// on code if `copy`. Returns a clicked link that isn't an anchor in it: a web address or a file.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        text: &str,
        path: Option<&Path>,
        zoom: f32,
        full_width: bool,
        copy: bool,
        id: impl egui::AsIdSalt,
    ) -> Option<String> {
        let h = hash(text);
        let changed = h != self.hash;
        if changed {
            self.hash = h;
            self.doc = markdown::parse(&format::for_preview(text));
            if self.code.len() > 256 {
                self.code.clear();
            }
        }
        if std::mem::replace(&mut self.scroll_waited, self.scroll_to.is_some()) {
            self.scroll_to = None;
            self.scroll_waited = false;
        }
        let dysto = theme::dysto_preview();
        if dysto != std::mem::replace(&mut self.dysto, dysto) {
            for h in self.mermaid.drain().map(|(h, _)| h) {
                ui.ctx().forget_image(&diagram_uri(h));
            }
        }
        let p = if dysto { &DYSTO } else { &GITHUB };
        let z = zoom;
        let mut r = Render {
            z,
            dysto,
            copy,
            p,
            links: &self.doc.links,
            base: path,
            code: &mut self.code,
            mermaid: &mut self.mermaid,
            scroll_to: &mut self.scroll_to,
            clicked: None,
            n: 0,
            marks: &mut self.marks,
            origin: 0.0,
        };
        r.marks.clear();
        let mut area = ScrollArea::vertical().id_salt(id).auto_shrink(false);
        if let Some(target) = self.target.take() {
            area = area.vertical_scroll_offset(target);
        }
        egui::Frame::new().fill(p.bg).show(ui, |ui| {
            let out = area.show(ui, |ui| {
                r.origin = ui.min_rect().top();
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let width = ui.available_width();
                // GitHub's .markdown-body: at most 980 wide and centered, 45 padding (15 on narrow screens).
                let pad = if width < 768.0 * z {
                    15.0 * z
                } else {
                    45.0 * z
                };
                let outer = if full_width {
                    width
                } else {
                    width.min(980.0 * z)
                };
                let content = (outer - 2.0 * pad).max(40.0);
                ui.add_space(32.0 * z);
                ui.horizontal_top(|ui| {
                    ui.add_space((width - outer) / 2.0 + pad);
                    ui.vertical(|ui| {
                        ui.set_width(content);
                        // Barlow is narrower than GitHub's font, so it is a size larger.
                        let body = Look {
                            size: if dysto { 17.0 } else { 16.0 } * z,
                            color: p.fg,
                            bold: false,
                            heading: false,
                            line: 1.5,
                        };
                        r.blocks_at(ui, &self.doc.blocks, body, 0, &self.doc.lines);
                        r.footnotes(ui, &self.doc);
                    });
                });
                ui.add_space(64.0 * z);
            });
            self.offset = out.state.clamped_offset().y;
            self.max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
        });
        let clicked = r.clicked;
        // Each version of a diagram is its own image: free the ones the document no longer has.
        if changed {
            self.mermaid.retain(|h, (_, seen)| {
                let keep = std::mem::take(seen);
                if !keep {
                    ui.ctx().forget_image(&diagram_uri(*h));
                }
                keep
            });
        }
        clicked
    }
}

struct Render<'a> {
    z: f32,
    dysto: bool,
    /// Copy buttons on code (`Settings::copy_code`).
    copy: bool,
    p: &'static Palette,
    links: &'a [String],
    base: Option<&'a Path>,
    code: &'a mut HashMap<u64, Arc<Vec<Span>>>,
    mermaid: &'a mut HashMap<u64, Diagram>,
    scroll_to: &'a mut Option<String>,
    clicked: Option<String>,
    /// Numbers the code blocks, for their scroll positions.
    n: usize,
    /// Where the top-level blocks were drawn (`Preview::marks`), and the top of the content on the screen.
    marks: &'a mut Vec<(usize, f32)>,
    origin: f32,
}

impl Render<'_> {
    fn margins(&self, block: &Block, depth: usize) -> (f32, f32) {
        let (top, bottom) = match block {
            Block::Plain(_) => (0.0, 0.0),
            Block::Heading { .. } => (24.0, 16.0),
            Block::Rule => (24.0, 24.0),
            Block::List { .. } if depth > 0 => (0.0, 0.0),
            _ => (0.0, 16.0),
        };
        (top * self.z, bottom * self.z)
    }

    /// Blocks with GitHub's margins between them, collapsed as in CSS. The first and last have none outside.
    fn blocks(&mut self, ui: &mut Ui, blocks: &[Block], look: Look, depth: usize) {
        self.blocks_at(ui, blocks, look, depth, &[]);
    }

    /// `blocks`, noting where each one starts if their source `lines` are given.
    fn blocks_at(
        &mut self,
        ui: &mut Ui,
        blocks: &[Block],
        look: Look,
        depth: usize,
        lines: &[usize],
    ) {
        let mut prev: Option<f32> = None;
        for (i, block) in blocks.iter().enumerate() {
            let (top, bottom) = self.margins(block, depth);
            if let Some(prev) = prev {
                ui.add_space(prev.max(top));
            }
            if let Some(&line) = lines.get(i) {
                self.marks.push((line, ui.cursor().min.y - self.origin));
            }
            self.block(ui, block, look, depth);
            prev = Some(bottom);
        }
    }

    fn block(&mut self, ui: &mut Ui, block: &Block, look: Look, depth: usize) {
        let z = self.z;
        match block {
            Block::Para(text) | Block::Plain(text) => self.inlines(ui, text, look),
            Block::Heading { level, text, id } => {
                let factor = [2.0, 1.5, 1.25, 1.0, 0.875, 0.85][(*level as usize).clamp(1, 6) - 1];
                let size = 16.0 * z * factor;
                let top = ui.cursor().min;
                let color = match (self.dysto, *level) {
                    (true, 1) => dysto::PREVIEW_H1,
                    (true, _) => dysto::PREVIEW_H2,
                    (false, 6) => MUTED,
                    _ => look.color,
                };
                self.inlines(
                    ui,
                    text,
                    Look {
                        size,
                        color,
                        bold: true,
                        heading: true,
                        line: 1.25,
                    },
                );
                if *level <= 2 {
                    ui.add_space(0.3 * size);
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), z.max(1.0)),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(rect, 0.0, self.p.border_muted);
                }
                self.anchor_here(ui, top, id);
            }
            Block::Code { lang, code } => self.code_block(ui, lang, code),
            Block::Quote(blocks) => {
                let bar = 0.25 * 16.0 * z;
                let rect = self.indented(ui, bar + 16.0 * z, 16.0 * z, |r, ui| {
                    r.blocks(
                        ui,
                        blocks,
                        Look {
                            color: self.p.muted,
                            ..look
                        },
                        depth,
                    )
                });
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, vec2(bar, rect.height())),
                    0.0,
                    self.p.border,
                );
            }
            Block::Alert(kind, blocks) => self.alert(ui, *kind, blocks, look, depth),
            Block::List { start, items } => self.list(ui, *start, items, look, depth),
            Block::Table { aligns, head, rows } => self.table(ui, aligns, head, rows, look),
            Block::Rule => {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 4.0 * z), Sense::hover());
                ui.painter().rect_filled(rect, 0.0, self.p.border);
            }
        }
    }

    /// Scrolls to this spot if its anchor was clicked.
    fn anchor_here(&mut self, ui: &Ui, top: Pos2, id: &str) {
        if self.scroll_to.as_deref() == Some(id) {
            ui.scroll_to_rect(Rect::from_min_size(top, vec2(1.0, 1.0)), Some(Align::TOP));
            *self.scroll_to = None;
        }
    }

    /// Content shifted right by `left` and narrowed by `right`. Returns the whole area it took.
    fn indented(
        &mut self,
        ui: &mut Ui,
        left: f32,
        right: f32,
        content: impl FnOnce(&mut Self, &mut Ui),
    ) -> Rect {
        ui.horizontal_top(|ui| {
            ui.add_space(left);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - right).max(20.0));
                content(self, ui);
            });
        })
        .response
        .rect
    }

    // ── Text ──────────────────────────────────────────────────────────

    fn job(&self, text: &str, runs: &[(Range<usize>, Style)], look: Look, wrap: f32) -> LayoutJob {
        let mut job = LayoutJob::default();
        job.wrap.max_width = wrap;
        let code_pad = 0.4 * 0.85 * look.size;
        let mut after_code = false;
        let mut end = 0;
        let plain = Style::default();
        // Runs cover the text; anything they miss is plain.
        let gaps = runs.iter().flat_map(|(r, st)| {
            let gap = (end < r.start).then(|| (end..r.start, &plain));
            end = r.end;
            gap.into_iter().chain([(r.clone(), st)])
        });
        let pieces: Vec<_> = gaps.collect();
        let tail = (end < text.len()).then(|| (end..text.len(), &plain));
        for (range, st) in pieces.into_iter().chain(tail) {
            let size = if st.code {
                look.size * 0.85
            } else if st.sup {
                look.size * 0.75
            } else {
                look.size
            };
            let font = match (st.code, self.dysto) {
                (true, _) => FontFamily::Monospace,
                (false, true) if look.heading => family(DISPLAY),
                (false, true) if st.strong || look.bold => family(UI_BOLD),
                (false, true) => FontFamily::Proportional,
                (false, false) if st.strong || look.bold => family(GH_BOLD),
                (false, false) => family(GH),
            };
            let color = if st.link.is_some() {
                self.p.link
            } else if self.dysto && st.strong && !look.heading {
                dysto::BRIGHT
            } else {
                look.color
            };
            let format = TextFormat {
                font_id: FontId::new(size, font),
                color,
                line_height: Some(look.size * look.line),
                italics: st.em,
                strikethrough: if st.strike {
                    Stroke::new(look.size / 16.0, color)
                } else {
                    Stroke::NONE
                },
                valign: if st.sup { Align::TOP } else { Align::BOTTOM },
                ..TextFormat::default()
            };
            // Inline code has .4em of padding on each side.
            let lead = if st.code || after_code { code_pad } else { 0.0 };
            job.append(&text[range], lead, format);
            after_code = st.code;
        }
        job
    }

    fn inlines(&mut self, ui: &mut Ui, text: &Inlines, look: Look) {
        let has_image = text.0.iter().any(|p| matches!(p, Piece::Image { .. }));
        let only_images = text.0.iter().all(|p| {
            matches!(p, Piece::Text { text, .. } if text.trim().is_empty())
                || matches!(p, Piece::Image { .. })
        });
        if has_image && only_images {
            // A row of badges or pictures stays a row.
            ui.horizontal_wrapped(|ui| {
                for piece in &text.0 {
                    if let Piece::Image { url, alt, link } = piece {
                        self.image(ui, url, alt, *link, look);
                    }
                }
            });
            return;
        }
        for piece in &text.0 {
            match piece {
                Piece::Text { text, runs } => {
                    let galley =
                        ui.painter()
                            .layout_job(self.job(text, runs, look, ui.available_width()));
                    let height = galley.size().y.max(look.size * look.line);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(galley.size().x, height), Sense::hover());
                    self.text(ui, rect.min, galley, runs);
                }
                Piece::Image { url, alt, link } => self.image(ui, url, alt, *link, look),
            }
        }
    }

    /// Paints laid-out text at `pos` as a selectable label, with inline code boxes, and handles its links.
    fn text(
        &mut self,
        ui: &mut Ui,
        pos: Pos2,
        galley: Arc<Galley>,
        runs: &[(Range<usize>, Style)],
    ) {
        // A footnote reference is the target of the note's way back, also while it's out of sight.
        if let Some(want) = self
            .scroll_to
            .as_deref()
            .and_then(|a| a.strip_prefix("fnref-"))
        {
            let at = runs.iter().find_map(|(range, st)| {
                let target = self.links.get(st.link? as usize)?;
                let label = target.strip_prefix("#user-content-fn-")?;
                (label.to_lowercase() == want).then_some(range.start)
            });
            if let Some(b) = at {
                let c = galley.job.text[..b].chars().count();
                let top = pos + galley.pos_from_cursor(CCursor::new(c)).min.to_vec2();
                let id = format!("fnref-{want}");
                self.anchor_here(ui, top, &id);
            }
        }
        let rect = Rect::from_min_size(pos, galley.size());
        if !ui.is_rect_visible(rect) {
            return;
        }
        // Boxes around inline code and links, one per row: (link or None for code, rect, baseline, run).
        let mut boxes: Vec<(Option<u32>, Rect, f32, Range<usize>)> = Vec::new();
        if runs.iter().any(|(_, s)| s.code || s.link.is_some()) {
            let style_at = |b: usize| {
                runs.iter()
                    .find(|(r, _)| r.contains(&b))
                    .map(|(r, s)| (*s, r.clone()))
                    .unwrap_or_default()
            };
            let mut chars = galley.job.text.char_indices();
            for row in &galley.rows {
                for glyph in &row.glyphs {
                    let Some((b, _)) = chars.next() else { break };
                    let (st, run) = style_at(b);
                    if !st.code && st.link.is_none() {
                        continue;
                    }
                    let min = pos + row.pos.to_vec2() + glyph.pos.to_vec2()
                        - vec2(0.0, glyph.font_ascent);
                    let r = Rect::from_min_size(min, vec2(glyph.advance_width, glyph.font_height));
                    let baseline = pos.y + row.pos.y + glyph.pos.y;
                    let key = if st.code { None } else { st.link };
                    match boxes.last_mut() {
                        Some((k, last, _, last_run))
                            if *k == key
                                && (key.is_some() || *last_run == run)
                                && (last.top() - r.top()).abs() < 0.5
                                && (last.right() - r.left()).abs() < 1.0 =>
                        {
                            *last = last.union(r)
                        }
                        _ => boxes.push((key, r, baseline, run)),
                    }
                }
                if row.ends_with_newline {
                    chars.next();
                }
            }
        }
        let padded = |r: Rect| r.expand2(vec2(0.4, 0.2) * r.height() * 0.85);
        for (key, r, ..) in &boxes {
            if key.is_none() {
                let (r, fill) = (padded(*r), self.p.inline_code_bg);
                if self.dysto {
                    let cut = dysto::CUT_SMALL * self.z;
                    theme::paint_cut(ui.painter(), r, cut, fill, Stroke::NONE);
                } else {
                    ui.painter().rect_filled(r, 6.0 * self.z, fill);
                }
            }
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        child.add(Label::new(galley.clone()).selectable(true));

        // A copy button over the right end of each code span's first row, registered after the text so it wins the click.
        for (i, (key, r, _, run)) in boxes.iter().enumerate() {
            let first = !boxes[..i].iter().any(|b| b.0.is_none() && b.3 == *run);
            if key.is_some() || !first {
                continue;
            }
            let r = padded(*r);
            let button = Rect::from_min_max(
                pos2(r.right() - r.height(), r.top() - r.height()),
                r.right_top(),
            );
            let on_code = boxes
                .iter()
                .any(|b| b.0.is_none() && b.3 == *run && ui.rect_contains_pointer(padded(b.1)));
            self.copy_button(ui, button, on_code, &galley.job.text[run.clone()]);
        }

        let hovered = boxes
            .iter()
            .find(|(k, r, ..)| k.is_some() && ui.rect_contains_pointer(*r))
            .and_then(|(k, ..)| *k);
        if let Some(link) = hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            for (_, r, baseline, _) in boxes.iter().filter(|(k, ..)| *k == Some(link)) {
                let y = baseline + 1.5 * self.z;
                ui.painter()
                    .hline(r.x_range(), y, Stroke::new(self.z.max(1.0), self.p.link));
            }
            if ui.input(|i| i.pointer.primary_clicked()) {
                self.follow(link);
            }
        }
    }

    fn follow(&mut self, link: u32) {
        let Some(target) = self.links.get(link as usize) else {
            return;
        };
        if target.starts_with('#') {
            *self.scroll_to = Some(anchor(target));
        } else {
            self.clicked = Some(target.clone());
        }
    }

    fn image(&mut self, ui: &mut Ui, url: &str, alt: &str, link: Option<u32>, look: Look) {
        let uri = if url.starts_with("http://") || url.starts_with("https://") {
            Some(url.to_owned())
        } else if url.contains(':') && !url.get(1..2).is_some_and(|c| c == ":") {
            None // data: and other schemes
        } else {
            self.base
                .map(|base| format!("file://{}", files::resolve(base, url).display()))
        };
        let Some(uri) = uri else {
            // Without a saved file there is no folder to find a relative picture in.
            let muted = self.p.muted;
            let galley = ui.painter().layout_job(self.job(
                alt,
                &[],
                Look {
                    color: muted,
                    ..look
                },
                ui.available_width(),
            ));
            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley(rect.min, galley, muted);
            return;
        };
        let image = egui::Image::new(uri)
            .fit_to_original_size(self.z)
            .max_width(ui.available_width())
            .alt_text(alt)
            .sense(if link.is_some() {
                Sense::click()
            } else {
                Sense::hover()
            });
        let response = ui.add(image);
        if let Some(link) = link {
            if response.clicked() {
                self.follow(link);
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }

    // ── Blocks ────────────────────────────────────────────────────────

    fn code_block(&mut self, ui: &mut Ui, lang: &str, code: &str) {
        let z = self.z;
        let size = 16.0 * z * 0.85;
        let pad = 16.0 * z;
        let code = code.strip_suffix('\n').unwrap_or(code);
        if lang.eq_ignore_ascii_case("mermaid") {
            // The look is part of the hash, so each look's diagram has its own URI.
            let h = hash((code, self.dysto));
            let (svg, seen) = self.mermaid.entry(h).or_insert_with(|| {
                let id = format!("m{h:x}");
                let svg = if self.dysto {
                    mermaid::svg_dysto(code, &id)
                } else {
                    mermaid::svg(code, true, &id)
                };
                (svg.map(|s| s.into_bytes().into()), false)
            });
            *seen = true;
            // A diagram with errors shows its code, as on GitHub.
            if let Some(svg) = svg.clone() {
                let image = egui::Image::from_bytes(diagram_uri(h), egui::load::Bytes::Shared(svg))
                    .fit_to_original_size(z)
                    .max_width(ui.available_width());
                ui.vertical_centered(|ui| ui.add(image));
                return;
            }
        }
        let spans = self
            .code
            .entry(hash((lang, code)))
            .or_insert_with(|| Arc::new(highlight::spans(lang, code, true)))
            .clone();
        let format = |color: Color32, bold: bool| TextFormat {
            font_id: FontId::new(
                size,
                if bold {
                    family(MONO_BOLD)
                } else {
                    FontFamily::Monospace
                },
            ),
            color,
            line_height: Some(size * 1.45),
            ..TextFormat::default()
        };
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        let mut column = 0;
        let mut end = 0;
        for span in spans.iter() {
            if end < span.range.start {
                push_tabbed(
                    &mut job,
                    &code[end..span.range.start],
                    &mut column,
                    format(self.p.fg, false),
                );
            }
            push_tabbed(
                &mut job,
                &code[span.range.clone()],
                &mut column,
                format(span.color, span.bold),
            );
            end = span.range.end;
        }
        if end < code.len() {
            push_tabbed(
                &mut job,
                &code[end..],
                &mut column,
                format(self.p.fg, false),
            );
        }
        let galley = ui.painter().layout_job(job);
        let height = galley.size().y.max(size * 1.45) + 2.0 * pad;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        if self.dysto {
            let line = Stroke::new(1.0, dysto::PREVIEW_CODE_LINE);
            theme::paint_cut(ui.painter(), rect, 8.0 * z, dysto::PREVIEW_CODE_BG, line);
        } else {
            ui.painter().rect_filled(rect, 6.0 * z, CODE_BG);
        }
        if !ui.is_rect_visible(rect) {
            return;
        }
        self.n += 1;
        let inner = rect.shrink(pad);
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
        ScrollArea::horizontal()
            .id_salt(("code", self.n))
            .auto_shrink([false, true])
            .show(&mut child, |ui| {
                ui.add(Label::new(galley).selectable(true));
            });
        // GitHub's: 8 px in from the top right corner.
        let button = Rect::from_min_size(
            rect.right_top() + vec2(-36.0, 8.0) * z,
            Vec2::splat(28.0 * z),
        );
        self.copy_button(ui, button, ui.rect_contains_pointer(rect), code);
    }

    /// GitHub's copy button at `button`, while the pointer is over the code (`on_code`) or the button. A click copies
    /// `text` and turns the icon into a tick for two seconds.
    fn copy_button(&self, ui: &Ui, button: Rect, on_code: bool, text: &str) {
        if !self.copy || !(on_code || ui.rect_contains_pointer(button)) {
            return;
        }
        let id = egui::Id::unique(("copy", text, button.min.x as i32, button.min.y as i32));
        let response = ui
            .interact(button, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Copy"));
        let copied_at = egui::Id::unique(("copied", text));
        let now = ui.input(|i| i.time);
        if response.clicked() {
            ui.ctx().copy_text(text.to_owned());
            ui.ctx().data_mut(|d| d.insert_temp(copied_at, now));
        }
        let left = ui
            .ctx()
            .data(|d| d.get_temp::<f64>(copied_at))
            .map_or(0.0, |t| 2.0 - (now - t));
        let copied = left > 0.0;
        if copied {
            ui.ctx().request_repaint_after_secs(left as f32);
        }
        if self.dysto {
            let line = Stroke::new(1.0, dysto::PREVIEW_CODE_LINE);
            theme::paint_cut(
                ui.painter(),
                button,
                dysto::CUT_SMALL * self.z,
                dysto::PREVIEW_CODE_BG,
                line,
            );
        } else {
            let corner = 6.0 * self.z;
            ui.painter().rect_filled(button, corner, self.p.code_bg);
            let line = Stroke::new(1.0, self.p.border);
            ui.painter()
                .rect_stroke(button, corner, line, egui::StrokeKind::Inside);
        }
        let (icon, color) = if copied {
            (&icons::CODE_COPIED, rgba(0x3fb950, 0xff))
        } else if response.hovered() {
            (&icons::CODE_COPY, self.p.fg)
        } else {
            (&icons::CODE_COPY, self.p.muted)
        };
        let side = button.height() * 4.0 / 7.0;
        icons::paint(
            ui,
            Rect::from_center_size(button.center(), Vec2::splat(side)),
            icon,
            color,
        );
    }

    fn alert(&mut self, ui: &mut Ui, kind: Alert, blocks: &[Block], look: Look, depth: usize) {
        let z = self.z;
        let (color, icon, title) = match kind {
            Alert::Note => (rgba(0x4493f8, 0xff), &icons::NOTE, "Note"),
            Alert::Tip => (rgba(0x3fb950, 0xff), &icons::TIP, "Tip"),
            Alert::Important => (rgba(0xab7df8, 0xff), &icons::IMPORTANT, "Important"),
            Alert::Warning => (rgba(0xd29922, 0xff), &icons::WARNING, "Warning"),
            Alert::Caution => (rgba(0xf85149, 0xff), &icons::CAUTION, "Caution"),
        };
        let bar = 0.25 * 16.0 * z;
        let rect = self.indented(ui, bar + 16.0 * z, 16.0 * z, |r, ui| {
            ui.add_space(8.0 * z);
            let galley = ui.painter().layout_job(r.job(
                title,
                &[],
                Look {
                    color,
                    line: 1.0,
                    heading: r.dysto,
                    ..look
                },
                f32::INFINITY,
            ));
            let (row, _) = ui.allocate_exact_size(
                vec2(24.0 * z + galley.size().x, galley.size().y.max(16.0 * z)),
                Sense::hover(),
            );
            icons::paint(
                ui,
                Rect::from_min_size(
                    pos2(row.left(), row.center().y - 8.0 * z),
                    vec2(16.0 * z, 16.0 * z),
                ),
                icon,
                color,
            );
            ui.painter().galley(
                pos2(
                    row.left() + 24.0 * z,
                    row.center().y - galley.size().y / 2.0,
                ),
                galley,
                color,
            );
            if !blocks.is_empty() {
                ui.add_space(16.0 * z);
            }
            r.blocks(ui, blocks, look, depth);
            ui.add_space(8.0 * z);
        });
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, vec2(bar, rect.height())),
            0.0,
            color,
        );
    }

    fn list(&mut self, ui: &mut Ui, start: Option<u64>, items: &[Item], look: Look, depth: usize) {
        let z = self.z;
        // In a loose list every item is a paragraph, 16 apart; in a tight one .25em.
        let loose = items
            .iter()
            .any(|item| item.blocks.iter().any(|b| matches!(b, Block::Para(_))));
        let indent = 2.0 * look.size;
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                ui.add_space(if loose { 16.0 * z } else { 0.25 * look.size });
            }
            let rect = self.indented(ui, indent, 0.0, |r, ui| {
                r.blocks(ui, &item.blocks, look, depth + 1)
            });
            let content = pos2(rect.left() + indent, rect.top());
            let line = look.size * look.line;
            let painter = ui.painter();
            if let Some(checked) = item.task {
                let side = 13.0 * z;
                let b = Rect::from_min_size(
                    pos2(
                        content.x - side - 0.2 * look.size,
                        content.y + (line - side) / 2.0,
                    ),
                    vec2(side, side),
                );
                let (pal, cut) = (self.p, dysto::CUT_SMALL * z);
                if checked {
                    if self.dysto {
                        theme::paint_cut(painter, b, cut, pal.checked, Stroke::NONE);
                    } else {
                        painter.rect_filled(b, 3.0 * z, pal.checked);
                    }
                    let p = |x: f32, y: f32| b.min + vec2(x, y) * side;
                    painter.line(
                        vec![p(0.22, 0.52), p(0.43, 0.72), p(0.78, 0.3)],
                        Stroke::new(1.6 * z, pal.tick),
                    );
                } else {
                    let stroke = Stroke::new(z.max(1.0), pal.unchecked);
                    if self.dysto {
                        theme::paint_cut(painter, b, cut, pal.unchecked_bg, stroke);
                    } else {
                        painter.rect_stroke(b, 3.0 * z, stroke, egui::StrokeKind::Inside);
                    }
                }
            } else if let Some(start) = start {
                let n = start + i as u64;
                let marker = match depth {
                    0 => n.to_string(),
                    1 => roman(n),
                    _ => alpha(n),
                } + ".";
                let galley = painter.layout_job(self.job(&marker, &[], look, f32::INFINITY));
                painter.galley(
                    pos2(
                        content.x - 0.3 * look.size - galley.size().x,
                        content.y + (line - galley.size().y) / 2.0,
                    ),
                    galley,
                    look.color,
                );
            } else {
                let center = pos2(
                    content.x - 0.65 * look.size,
                    content.y + line / 2.0 + 0.04 * look.size,
                );
                let radius = 0.17 * look.size;
                match depth {
                    0 => painter.circle_filled(center, radius, look.color),
                    1 => {
                        painter.circle_stroke(center, radius - 0.5 * z, Stroke::new(z, look.color))
                    }
                    _ => painter.rect_filled(
                        Rect::from_center_size(center, Vec2::splat(radius * 1.8)),
                        0.0,
                        look.color,
                    ),
                };
            }
        }
    }

    fn table(
        &mut self,
        ui: &mut Ui,
        aligns: &[Alignment],
        head: &[Inlines],
        rows: &[Vec<Inlines>],
        look: Look,
    ) {
        let z = self.z;
        let pad = vec2(13.0 * z, 6.0 * z);
        let cols = rows
            .iter()
            .map(Vec::len)
            .chain([head.len()])
            .max()
            .unwrap_or(0);
        if cols == 0 {
            return;
        }
        // Half a line of room around it, for the outer borders.
        let border = z.max(1.0);
        let lay = |r: &Self,
                   cells: &[Inlines],
                   bold: bool,
                   widths: Option<&[f32]>|
         -> Vec<(Arc<Galley>, Vec<(Range<usize>, Style)>)> {
            (0..cols)
                .map(|c| {
                    let (text, runs) = cells.get(c).map(flatten).unwrap_or_default();
                    let wrap = widths.map_or(f32::INFINITY, |w| (w[c] - 2.0 * pad.x).max(1.0));
                    (
                        ui.painter()
                            .layout_job(r.job(&text, &runs, Look { bold, ..look }, wrap)),
                        runs,
                    )
                })
                .collect()
        };
        let layout = |r: &Self, widths: Option<&[f32]>| {
            let mut grid = vec![lay(r, head, true, widths)];
            grid.extend(rows.iter().map(|row| lay(r, row, false, widths)));
            grid
        };
        // Tables keep their natural width, like GitHub's (`width: max-content`). A wider one wraps its cells
        // instead of scrolling as GitHub's does.
        let mut grid = layout(self, None);
        let natural: Vec<f32> = (0..cols)
            .map(|c| grid.iter().map(|row| row[c].0.size().x).fold(0.0, f32::max) + 2.0 * pad.x)
            .collect();
        let widths = fit(&natural, ui.available_width() - border);
        if widths != natural {
            grid = layout(self, Some(&widths));
        }
        let line = look.size * look.line;
        let heights: Vec<f32> = grid
            .iter()
            .map(|row| row.iter().map(|(g, _)| g.size().y).fold(line, f32::max) + 2.0 * pad.y)
            .collect();
        let size = vec2(widths.iter().sum(), heights.iter().sum());
        let (outer, _) = ui.allocate_exact_size(size + Vec2::splat(border), Sense::hover());
        if !ui.is_rect_visible(outer) {
            return;
        }
        let rect = Rect::from_min_size(outer.min + Vec2::splat(border / 2.0), size);
        let mut y = rect.top();
        for (r, (row, height)) in grid.into_iter().zip(&heights).enumerate() {
            let row_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(size.x, *height));
            ui.painter().rect_filled(
                row_rect,
                0.0,
                if r > 0 && r % 2 == 0 {
                    self.p.code_bg
                } else {
                    self.p.bg
                },
            );
            let mut x = rect.left();
            for (c, (galley, runs)) in row.into_iter().enumerate() {
                let cell = Rect::from_min_size(pos2(x, y), vec2(widths[c], *height));
                ui.painter().rect_stroke(
                    cell,
                    0.0,
                    Stroke::new(border, self.p.border),
                    // Neighbours share the line, as with `border-collapse`.
                    egui::StrokeKind::Middle,
                );
                let free = widths[c] - 2.0 * pad.x - galley.size().x;
                let shift = match aligns.get(c) {
                    Some(Alignment::Center) => free / 2.0,
                    Some(Alignment::Right) => free,
                    _ => 0.0,
                };
                self.text(ui, pos2(x + pad.x + shift, y + pad.y), galley, &runs);
                x += widths[c];
            }
            y += height;
        }
    }

    fn footnotes(&mut self, ui: &mut Ui, doc: &Doc) {
        if doc.footnotes.is_empty() {
            return;
        }
        let z = self.z;
        ui.add_space(16.0 * z);
        let (rule, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), z.max(1.0)), Sense::hover());
        ui.painter().rect_filled(rule, 0.0, self.p.border);
        let look = Look {
            size: if self.dysto { 12.75 } else { 12.0 } * z,
            color: self.p.muted,
            bold: false,
            heading: false,
            line: 1.5,
        };
        for (i, note) in doc.footnotes.iter().enumerate() {
            ui.add_space(16.0 * z);
            let top = ui.cursor().min;
            let rect = self.indented(ui, 16.0 * z, 0.0, |r, ui| {
                r.blocks(ui, &note.blocks, look, 1)
            });
            let marker =
                ui.painter()
                    .layout_job(self.job(&format!("{}.", i + 1), &[], look, f32::INFINITY));
            ui.painter().galley(
                pos2(
                    rect.left() + 16.0 * z - 0.3 * look.size - marker.size().x,
                    rect.top(),
                ),
                marker,
                self.p.muted,
            );
            self.anchor_here(ui, top, &format!("fn-{}", note.label.to_lowercase()));
        }
    }
}

/// Code with its tabs as spaces to the next multiple of 8 columns, as browsers show them.
fn push_tabbed(job: &mut LayoutJob, text: &str, column: &mut usize, format: TextFormat) {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => {
                let n = 8 - *column % 8;
                out.extend(std::iter::repeat_n(' ', n));
                *column += n;
            }
            '\n' => {
                out.push(c);
                *column = 0;
            }
            _ => {
                out.push(c);
                *column += 1;
            }
        }
    }
    job.append(&out, 0.0, format);
}

/// A cell's text in one piece; pictures in table cells show their alt text.
fn flatten(text: &Inlines) -> (String, Vec<(Range<usize>, Style)>) {
    let mut out = String::new();
    let mut runs = Vec::new();
    for piece in &text.0 {
        let base = out.len();
        match piece {
            Piece::Text { text, runs: r } => {
                out.push_str(text);
                runs.extend(
                    r.iter()
                        .map(|(range, st)| (range.start + base..range.end + base, *st)),
                );
            }
            Piece::Image { alt, .. } => {
                out.push_str(alt);
                runs.push((base..out.len(), Style::default()));
            }
        }
    }
    (out, runs)
}

fn roman(mut n: u64) -> String {
    const NUMERALS: [(u64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (value, numeral) in NUMERALS {
        while n >= value {
            out.push_str(numeral);
            n -= value;
        }
    }
    out
}

fn alpha(mut n: u64) -> String {
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// Narrows a table's columns to `room`, roughly as browsers do: the columns narrower than an even share keep
/// their width, and the wider ones share the rest evenly.
fn fit(natural: &[f32], room: f32) -> Vec<f32> {
    let mut sorted = natural.to_vec();
    sorted.sort_by(f32::total_cmp);
    let (mut left, mut n) = (room, sorted.len() as f32);
    let mut cap = f32::INFINITY;
    for w in sorted {
        if w * n > left {
            cap = left / n;
            break;
        }
        left -= w;
        n -= 1.0;
    }
    natural.iter().map(|w| w.min(cap)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_numbers() {
        assert_eq!(
            [1, 4, 9, 14, 2024].map(roman),
            ["i", "iv", "ix", "xiv", "mmxxiv"]
        );
        assert_eq!([1, 26, 27, 52].map(alpha), ["a", "z", "aa", "az"]);
    }

    #[test]
    fn wide_tables_narrow_their_widest_columns() {
        assert_eq!(fit(&[100.0, 200.0], 1000.0), [100.0, 200.0]);
        assert_eq!(fit(&[50.0, 300.0, 600.0], 600.0), [50.0, 275.0, 275.0]);
        assert_eq!(fit(&[400.0, 400.0], 300.0), [150.0, 150.0]);
    }

    #[test]
    fn anchors_match_ids() {
        assert_eq!(anchor("#user-content-fn-1"), "fn-1");
        assert_eq!(anchor("#Hello-World"), "hello-world");
    }

    /// Clicking a footnote reference scrolls to the note, and its ↩ scrolls back to the reference.
    #[test]
    fn footnote_links_jump_both_ways() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut text = String::from("Text with a note[^A] here.\n\n");
        for i in 0..80 {
            text.push_str(&format!("Paragraph {i}\n\n"));
        }
        text.push_str("[^A]: The note.\n");
        let mut p = Preview::default();
        let frame = |p: &mut Preview, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                p.show(ui, &text, None, 1.0, true, false, "p");
            });
            out.textures_delta.clear();
            out.platform_output.cursor_icon
        };
        let link_in = |p: &mut Preview, ys: Range<i32>| {
            for y in ys.clone().step_by(5) {
                for x in (0..400).step_by(4) {
                    let at = pos2(x as f32, y as f32);
                    let hand = frame(p, vec![egui::Event::PointerMoved(at)]);
                    if hand == egui::CursorIcon::PointingHand {
                        return at;
                    }
                }
            }
            panic!("no link in {ys:?}");
        };
        let click = |p: &mut Preview, pos| {
            for pressed in [true, false] {
                let button = egui::PointerButton::Primary;
                let modifiers = Default::default();
                let e = egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                };
                frame(p, vec![e]);
            }
            for _ in 0..30 {
                frame(p, vec![]);
            }
        };
        frame(&mut p, vec![]);
        let reference = link_in(&mut p, 30..70);
        click(&mut p, reference);
        assert!(p.offset > 2000.0, "scrolled to {}", p.offset);
        let back = link_in(&mut p, 300..600);
        click(&mut p, back);
        assert!(p.offset < 50.0, "scrolled back to {}", p.offset);
        assert_eq!(p.scroll_to, None);
    }

    /// Hovering inline code or a code block shows a copy button above it, which copies the code.
    #[test]
    fn copy_buttons_copy_code() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let text = "Run `cargo test` now.

```rust
let x = 1;
```
";
        let mut p = Preview::default();
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                p.show(ui, text, None, 1.0, true, true, "p");
            });
            out.textures_delta.clear();
            out.platform_output
        };
        let mut copied = Vec::new();
        let mut y = 0;
        while y < 300 && copied.len() < 2 {
            let button = (0..800)
                .step_by(6)
                .map(|x| pos2(x as f32, y as f32))
                .find(|&at| {
                    let out = frame(vec![egui::Event::PointerMoved(at)]);
                    out.cursor_icon == egui::CursorIcon::PointingHand
                });
            if let Some(pos) = button {
                for pressed in [true, false] {
                    let button = egui::PointerButton::Primary;
                    let modifiers = Default::default();
                    let e = egui::Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers,
                    };
                    for c in frame(vec![e]).commands {
                        if let egui::OutputCommand::CopyText(t) = c {
                            copied.push(t);
                        }
                    }
                }
                y += 40; // past this button
            }
            y += 4;
        }
        assert_eq!(copied, ["cargo test", "let x = 1;"]);
    }

    /// Link and inline-code boxes assume one glyph per char, wrapped rows included.
    #[test]
    fn galleys_have_a_glyph_per_char() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let text = "Some words that wrap across rows,\nwith a break and   spaces.";
            let mut job = LayoutJob::simple(
                text.into(),
                FontId::proportional(14.0),
                Color32::WHITE,
                60.0,
            );
            job.wrap.max_width = 60.0;
            let galley = ui.painter().layout_job(job);
            assert!(galley.rows.len() > 3);
            let glyphs: usize = galley
                .rows
                .iter()
                .map(|r| r.glyphs.len() + r.ends_with_newline as usize)
                .sum();
            assert_eq!(glyphs, text.chars().count());
        });
        output.textures_delta.clear();
    }
}
