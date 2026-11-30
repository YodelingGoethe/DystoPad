//! Code colors as on GitHub: the grammars `bat` bundles (two-face), mapped to GitHub's "prettylights" colors.
//! For code blocks in Markdown and for whole code files, which the editor highlights line by line (`Code`).

use std::ops::Range;
use std::path::Path;
use std::str::FromStr;
use std::sync::LazyLock;

use egui::Color32;
use syntect::highlighting::{
    Color, FontStyle, HighlightIterator, HighlightState, Highlighter, ScopeSelectors,
    StyleModifier, Theme, ThemeItem, ThemeSettings,
};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

/// (scopes, dark color, light color for printing, bold). Later rules win over earlier ones of the same specificity.
const RULES: &[(&str, u32, u32, bool)] = &[
    (
        "comment, punctuation.definition.comment",
        0x9198a1,
        0x59636e,
        false,
    ),
    (
        "constant, support.constant, support.function.builtin, variable.language, entity.name.constant, meta.property-name, support.type.property-name",
        0x79c0ff,
        0x0550ae,
        false,
    ),
    (
        "entity, entity.name, entity.name.function, entity.name.class, entity.name.type, entity.other.inherited-class, support.function, variable.function, meta.function-call.identifier",
        0xd2a8ff,
        0x6639ba,
        false,
    ),
    ("entity.name.tag", 0x7ee787, 0x0550ae, false),
    (
        "keyword, storage, storage.type, storage.modifier",
        0xff7b72,
        0xcf222e,
        false,
    ),
    (
        "keyword.operator, punctuation.accessor, keyword.operator.assignment",
        0xf0f6fc,
        0x1f2328,
        false,
    ),
    (
        "keyword.operator.word, keyword.operator.logical.python, keyword.operator.new",
        0xff7b72,
        0xcf222e,
        false,
    ),
    (
        "storage.modifier.import, storage.modifier.package",
        0xf0f6fc,
        0x1f2328,
        false,
    ),
    // GitHub's Java grammar has no idea of ALL_CAPS constants.
    ("constant.other.java", 0xf0f6fc, 0x1f2328, false),
    (
        "string, punctuation.definition.string, string.regexp",
        0xa5d6ff,
        0x0a3069,
        false,
    ),
    (
        "constant.character.escape, string.regexp constant.character.escape",
        0x79c0ff,
        0x0550ae,
        false,
    ),
    (
        "variable.other.readwrite.instance, variable.other.readwrite.global, variable.other.readwrite.class, punctuation.definition.variable",
        0xffa657,
        0x953800,
        false,
    ),
    (
        "variable.parameter, variable.other, meta.function-call.arguments",
        0xf0f6fc,
        0x1f2328,
        false,
    ),
    (
        "support.type.property-name.json, meta.mapping.key.json string, meta.mapping.key.json punctuation.definition.string, entity.name.tag.yaml",
        0x7ee787,
        0x116329,
        false,
    ),
    (
        "markup.heading, markup.heading entity.name",
        0x1f6feb,
        0x0550ae,
        true,
    ),
    (
        "markup.list, punctuation.definition.list_item",
        0xf2cc60,
        0x3b2300,
        false,
    ),
    ("markup.raw, markup.inline.raw", 0x79c0ff, 0x0550ae, false),
    ("markup.quote", 0x7ee787, 0x116329, false),
    (
        "markup.inserted, meta.diff.header.to-file, punctuation.definition.inserted",
        0xaff5b4,
        0x116329,
        false,
    ),
    (
        "markup.deleted, meta.diff.header.from-file, punctuation.definition.deleted",
        0xffdcd7,
        0x82071e,
        false,
    ),
    (
        "markup.changed, punctuation.definition.changed",
        0xffdfb6,
        0x953800,
        false,
    ),
    (
        "meta.diff.range, meta.diff.index, meta.separator",
        0xd2a8ff,
        0x8250df,
        true,
    ),
    (
        "invalid.illegal, invalid.deprecated",
        0xf85149,
        0x82071e,
        false,
    ),
];

pub const DARK_TEXT: u32 = 0xf0f6fc;
pub const LIGHT_TEXT: u32 = 0x1f2328;

struct Hl {
    syntaxes: SyntaxSet,
    dark: Theme,
    light: Theme,
}

fn theme(dark: bool) -> Theme {
    let color = |hex: u32| Color {
        r: (hex >> 16) as u8,
        g: (hex >> 8) as u8,
        b: hex as u8,
        a: 0xff,
    };
    Theme {
        name: None,
        author: None,
        settings: ThemeSettings {
            foreground: Some(color(if dark { DARK_TEXT } else { LIGHT_TEXT })),
            ..ThemeSettings::default()
        },
        scopes: RULES
            .iter()
            .map(|&(scopes, d, l, bold)| ThemeItem {
                scope: ScopeSelectors::from_str(scopes).unwrap(),
                style: StyleModifier {
                    foreground: Some(color(if dark { d } else { l })),
                    background: None,
                    font_style: Some(if bold {
                        FontStyle::BOLD
                    } else {
                        FontStyle::empty()
                    }),
                },
            })
            .collect(),
    }
}

static HL: LazyLock<Hl> = LazyLock::new(|| Hl {
    syntaxes: two_face::syntax::extra_newlines(),
    dark: theme(true),
    light: theme(false),
});

fn syntax(lang: &str) -> Option<&'static SyntaxReference> {
    let lang = lang.trim().to_ascii_lowercase();
    // Names GitHub knows that the grammars spell differently.
    let token = match lang.as_str() {
        "" => return None,
        "node" | "mjs" | "cjs" | "javascript" => "js",
        "csharp" | "c#" => "cs",
        "shell" | "sh" | "zsh" | "console" | "shellscript" => "bash",
        "c++" | "h" => "cpp",
        "py" | "python3" => "python",
        "golang" => "go",
        "yml" => "yaml",
        "jsonc" | "json5" => "json",
        "md" => "markdown",
        "rs" => "rust",
        "pwsh" | "ps" | "ps1" => "powershell",
        "docker" => "dockerfile",
        other => other,
    };
    let ss = &HL.syntaxes;
    ss.find_syntax_by_token(token)
        .or_else(|| ss.find_syntax_by_extension(token))
}

/// Whether a grammar is one a file can be shown in: not plain text or Markdown, which have their own modes.
fn is_code(s: &SyntaxReference) -> bool {
    !s.hidden
        && !s.file_extensions.is_empty()
        && s.name != "Plain Text"
        && !s.name.contains("Markdown")
}

/// The language a file is shown in as code, by its name (`Dockerfile`, `CMakeLists.txt`), its extension, or, without
/// one, its first line (`#!/bin/sh`). `None` for text, Markdown and files no grammar knows.
pub fn for_file(path: &Path, text: &str) -> Option<&'static str> {
    let ss = &HL.syntaxes;
    let name = path.file_name()?.to_str()?;
    let by_ext = |ext: &str| match ext.to_ascii_lowercase().as_str() {
        "txt" | "text" => None,
        // Headers are C or C++; the C++ grammar reads both (the last grammar to claim .h is Objective-C's).
        "h" => ss.find_syntax_by_name("C++"),
        "mjs" | "cjs" => ss.find_syntax_by_extension("js"),
        // nginx's grammar claims every .conf.
        "conf" => None,
        e => ss.find_syntax_by_extension(e),
    };
    let found = match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => ss.find_syntax_by_extension(name).or_else(|| by_ext(ext)),
        None => ss
            .find_syntax_by_extension(name)
            .or_else(|| ss.find_syntax_by_first_line(text.lines().next()?)),
    };
    found.filter(|s| is_code(s)).map(|s| s.name.as_str())
}

/// The languages to pick from, by name.
pub fn languages() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = HL
        .syntaxes
        .syntaxes()
        .iter()
        .filter(|s| is_code(s))
        .map(|s| s.name.as_str())
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// A language by its name, as `languages` and `for_file` give it.
pub fn language(name: &str) -> Option<&'static str> {
    HL.syntaxes
        .find_syntax_by_name(name)
        .filter(|s| is_code(s))
        .map(|s| s.name.as_str())
}

/// The usual extension of a language's files, for a name to save them under.
pub fn extension(name: &str) -> Option<&'static str> {
    HL.syntaxes
        .find_syntax_by_name(name)?
        .file_extensions
        .iter()
        .find(|e| {
            e.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
        .map(String::as_str)
}

/// The extensions of a language's files, for the save dialog's filter.
pub fn extensions(name: &str) -> Vec<&'static str> {
    HL.syntaxes
        .find_syntax_by_name(name)
        .map(|s| {
            s.file_extensions
                .iter()
                .filter(|e| !e.contains('.') && !e.starts_with(char::is_uppercase))
                .map(String::as_str)
                .collect()
        })
        .unwrap_or_default()
}

/// One colored stretch of a code block.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub color: Color32,
    pub bold: bool,
}

/// Colors for a code block, or none for a language the grammars don't know (shown in the plain text color).
pub fn spans(lang: &str, code: &str, dark: bool) -> Vec<Span> {
    let Some(syntax) = syntax(lang) else {
        return Vec::new();
    };
    let hl = &*HL;
    let highlighter = Highlighter::new(if dark { &hl.dark } else { &hl.light });
    let mut parse = ParseState::new(syntax);
    let mut state = HighlightState::new(&highlighter, ScopeStack::new());
    let mut out: Vec<Span> = Vec::new();
    let mut offset = 0;
    for line in code.split_inclusive('\n') {
        // A grammar error leaves the rest of the block uncolored, as GitHub does.
        let Some(pieces) = color_line(&mut parse, &mut state, &highlighter, line) else {
            return out;
        };
        for (range, color, bold) in pieces {
            let span = Span {
                range: offset + range.start..offset + range.end,
                color,
                bold,
            };
            match out.last_mut() {
                Some(last)
                    if last.color == span.color
                        && last.bold == span.bold
                        && last.range.end == span.range.start =>
                {
                    last.range.end = span.range.end
                }
                _ => out.push(span),
            }
        }
        offset += line.len();
    }
    out
}

/// One line's colored pieces (byte ranges in the line), or `None` if the grammar fails on it.
fn color_line(
    parse: &mut ParseState,
    state: &mut HighlightState,
    highlighter: &Highlighter,
    line: &str,
) -> Option<Vec<(Range<usize>, Color32, bool)>> {
    let ops = parse.parse_line(line, &HL.syntaxes).ok()?;
    let mut out: Vec<(Range<usize>, Color32, bool)> = Vec::new();
    let mut offset = 0;
    for (style, piece) in HighlightIterator::new(state, &ops, line, highlighter) {
        let c = style.foreground;
        let color = Color32::from_rgb(c.r, c.g, c.b);
        let bold = style.font_style.contains(FontStyle::BOLD);
        let range = offset..offset + piece.len();
        offset += piece.len();
        match out.last_mut() {
            Some(last) if last.1 == color && last.2 == bold => last.0.end = range.end,
            _ => out.push((range, color, bold)),
        }
    }
    Some(out)
}

/// The parser's state is kept at the start of every this many lines.
const CHECKPOINT: usize = 32;

/// Files larger than this (in bytes) aren't colored: the first coloring would take about a second.
pub const MAX_CODE: usize = 1 << 20;

/// A whole file's colors in the dark theme, for the editor, kept between edits. The first `update` colors every line;
/// after an edit, the lines are parsed again from the last checkpoint before the change only until the parser is in
/// the same state as before the edit at a checkpoint after it: from there on, nothing can have changed.
#[derive(Default)]
pub struct Code {
    lang: &'static str,
    text: String,
    lines: Vec<CodeLine>,
    /// Lines parsed by the last `update`.
    pub parsed: usize,
}

struct CodeLine {
    len: usize,
    /// (start, end, color) in the line; plain text has none.
    spans: Vec<(u32, u32, Color32)>,
    state: Option<Box<(ParseState, HighlightState)>>,
}

impl Code {
    /// Colors `text` in `lang` (a name from `languages`), reusing what it can from the last call.
    pub fn update(&mut self, lang: &'static str, text: &str) {
        self.parsed = 0;
        let Some(syntax) = HL.syntaxes.find_syntax_by_name(lang) else {
            *self = Self::default();
            return;
        };
        if lang == self.lang && text == self.text {
            return;
        }
        let highlighter = Highlighter::new(&HL.dark);
        let old_total = self.lines.len();
        let new_total = text.split_inclusive('\n').count();
        let mut old = std::mem::take(&mut self.lines);
        // Where to start (a line with a saved state) and how much of the end is unchanged.
        let (start, suffix) = if lang != self.lang || old.is_empty() {
            old.clear();
            (0, 0)
        } else {
            let (a, b) = (self.text.as_bytes(), text.as_bytes());
            let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
            let room = a.len().min(b.len()) - prefix;
            let suffix = a
                .iter()
                .rev()
                .zip(b.iter().rev())
                .take(room)
                .take_while(|(x, y)| x == y)
                .count();
            let changed = text[..prefix].matches('\n').count().min(old.len() - 1);
            let start = (0..=changed)
                .rev()
                .find(|&i| old[i].state.is_some())
                .unwrap_or(0);
            (start, suffix)
        };
        let mut lines: Vec<CodeLine> = old.drain(..start).collect();
        // `old` now holds the old lines from `start` on.
        let (mut parse, mut state) = match old.first().and_then(|l| l.state.as_deref()) {
            Some((p, s)) => (p.clone(), s.clone()),
            None => (
                ParseState::new(syntax),
                HighlightState::new(&highlighter, ScopeStack::new()),
            ),
        };
        let mut pos: usize = lines.iter().map(|l| l.len).sum();
        let mut failed = false;
        for (k, line) in (start..).zip(text[pos..].split_inclusive('\n')) {
            // In the unchanged end, at a checkpoint the old lines had too, in the same state: the rest stays as it was.
            if pos > text.len() - suffix {
                let j = (k + old_total).checked_sub(new_total + start);
                if let Some(j) = j
                    && let Some(saved) = old.get(j).and_then(|l| l.state.as_deref())
                    && saved.0 == parse
                    && saved.1 == state
                {
                    lines.extend(old.drain(j..));
                    break;
                }
            }
            let checkpoint = (k == start || k % CHECKPOINT == 0)
                .then(|| Box::new((parse.clone(), state.clone())));
            let spans = if failed {
                Vec::new()
            } else {
                match color_line(&mut parse, &mut state, &highlighter, line) {
                    Some(pieces) => pieces
                        .into_iter()
                        .filter(|p| p.1 != DARK)
                        .map(|(r, c, _)| (r.start as u32, r.end as u32, c))
                        .collect(),
                    // As in `spans`, a grammar error leaves the rest uncolored.
                    None => {
                        failed = true;
                        Vec::new()
                    }
                }
            };
            lines.push(CodeLine {
                len: line.len(),
                spans,
                state: checkpoint,
            });
            self.parsed += 1;
            pos += line.len();
        }
        self.lines = lines;
        self.lang = lang;
        self.text = text.to_owned();
    }

    /// The colored stretches of the text, in byte ranges.
    pub fn spans(&self) -> impl Iterator<Item = (Range<usize>, Color32)> + '_ {
        self.lines
            .iter()
            .scan(0, |at, line| {
                let start = *at;
                *at += line.len;
                Some((start, line))
            })
            .flat_map(|(start, line)| {
                line.spans
                    .iter()
                    .map(move |&(a, b, c)| (start + a as usize..start + b as usize, c))
            })
    }
}

const DARK: Color32 = Color32::from_rgb(
    (DARK_TEXT >> 16) as u8,
    (DARK_TEXT >> 8) as u8,
    DARK_TEXT as u8,
);

#[cfg(test)]
mod tests {
    use super::*;

    /// The color of the first occurrence of `word`, which must be colored as one.
    fn color_of(lang: &str, code: &str, word: &str) -> u32 {
        let at = code.find(word).unwrap();
        let spans = spans(lang, code, true);
        let span = spans.iter().find(|s| s.range.contains(&at)).unwrap();
        assert!(
            span.range.end >= at + word.len(),
            "{word} is split: {spans:?}"
        );
        let [r, g, b, _] = span.color.to_array();
        u32::from_be_bytes([0, r, g, b])
    }

    #[test]
    fn java_like_github() {
        let code = "class A {\npublic void onInitializeClient() {\n\tCONFIG = OneChestConfig.load();\n\tif(Globals.IsDevBuild) {\n\tCONFIG.enabled = false;\n\tCONFIG.save();}\n}\n}\n";
        assert_eq!(color_of("java", code, "public"), 0xff7b72);
        assert_eq!(color_of("java", code, "void"), 0xff7b72);
        assert_eq!(color_of("java", code, "onInitializeClient"), 0xd2a8ff);
        assert_eq!(color_of("java", code, "load"), 0xd2a8ff);
        assert_eq!(color_of("java", code, "save"), 0xd2a8ff);
        assert_eq!(color_of("java", code, "false"), 0x79c0ff);
        assert_eq!(color_of("java", code, "if"), 0xff7b72);
        for plain in [
            "CONFIG",
            "OneChestConfig",
            "Globals",
            "IsDevBuild",
            "enabled",
        ] {
            assert_eq!(color_of("java", code, plain), DARK_TEXT, "{plain}");
        }
    }

    #[test]
    fn other_languages() {
        let rust = "fn main() {\n    // hi\n    let s = \"x\";\n    s.len();\n}\n";
        assert_eq!(color_of("rust", rust, "fn"), 0xff7b72);
        assert_eq!(color_of("rust", rust, "main"), 0xd2a8ff);
        assert_eq!(color_of("rust", rust, "// hi"), 0x9198a1);
        assert_eq!(color_of("rs", rust, "len"), 0xd2a8ff);
        let js = "const a = foo.bar(1);\n";
        assert_eq!(color_of("ts", js, "const"), 0xff7b72);
        assert_eq!(color_of("ts", js, "bar"), 0xd2a8ff);
        assert_eq!(color_of("ts", js, "1"), 0x79c0ff);
        assert!(spans("nonsense-lang", "x", true).is_empty());
        // JSON keys are green, values blue, as on GitHub.
        let json = "{\"key\": \"value\"}\n";
        assert_eq!(color_of("json", json, "\"key\""), 0x7ee787);
        assert_eq!(color_of("json", json, "\"value\""), 0xa5d6ff);
    }

    #[test]
    fn languages_by_file_name() {
        let lang = |name: &str, text: &str| for_file(Path::new(name), text);
        for (name, want) in [
            ("main.rs", "Rust"),
            ("a.c", "C"),
            ("a.h", "C++"),
            ("a.hpp", "C++"),
            ("Program.cs", "C#"),
            ("Main.java", "Java"),
            ("app.js", "JavaScript (Babel)"),
            ("app.mjs", "JavaScript (Babel)"),
            ("app.ts", "TypeScript"),
            ("App.tsx", "TypeScriptReact"),
            ("index.html", "HTML"),
            ("style.css", "CSS"),
            ("data.json", "JSON"),
            ("pom.xml", "XML"),
            ("Cargo.toml", "TOML"),
            ("Cargo.lock", "TOML"),
            ("setup.ini", "INI"),
            ("build.ps1", "PowerShell"),
            ("main.swift", "Swift"),
            ("Dockerfile", "Dockerfile"),
            ("CMakeLists.txt", "CMake"),
            ("x.cmake", "CMake"),
            ("Makefile", "Makefile"),
            ("x.py", "Python"),
            ("x.yml", "YAML"),
        ] {
            assert_eq!(lang(name, ""), Some(want), "{name}");
        }
        assert_eq!(
            lang("run", "#!/bin/bash\necho"),
            Some("Bourne Again Shell (bash)")
        );
        for plain in [
            "notes.txt",
            "README.md",
            "README",
            "nginx.conf.bak",
            "x.unknown",
        ] {
            assert_eq!(lang(plain, "hello"), None, "{plain}");
        }
        assert_eq!(lang("x.conf", ""), None);
        // Every language can be found by its name again, and a few have an extension to save as.
        for name in languages() {
            assert_eq!(language(name), Some(name));
        }
        assert_eq!(extension("Rust"), Some("rs"));
        assert_eq!(extension("CMake"), Some("cmake"));
        assert!(extensions("C++").contains(&"hpp"));
    }

    fn full(lang: &'static str, text: &str) -> Vec<(Range<usize>, Color32)> {
        let mut code = Code::default();
        code.update(lang, text);
        code.spans().collect()
    }

    #[test]
    fn code_files_color_again_only_where_they_changed() {
        let unit = "/// Docs.\nfn f(x: u32) -> String {\n    let s = \"a {x}\";\n    s.to_owned() // done\n}\n\n";
        let text = unit.repeat(200);
        let mut code = Code::default();
        code.update("Rust", &text);
        assert_eq!(code.parsed, 1200);
        assert_eq!(code.spans().collect::<Vec<_>>(), full("Rust", &text));

        // A changed word in the middle: a checkpoint's worth of lines, not the rest of the file.
        let mut edited = text.clone();
        let at = text.len() / 2 + text[text.len() / 2..].find("let").unwrap();
        edited.replace_range(at..at + 3, "const");
        code.update("Rust", &edited);
        assert!(code.parsed <= 2 * CHECKPOINT, "{}", code.parsed);
        assert_eq!(code.spans().collect::<Vec<_>>(), full("Rust", &edited));

        // An opened string or comment colors everything after it; closing it again goes back.
        let mut open = edited.clone();
        open.insert_str(at, "/*");
        code.update("Rust", &open);
        assert_eq!(code.spans().collect::<Vec<_>>(), full("Rust", &open));
        code.update("Rust", &edited);
        assert_eq!(code.spans().collect::<Vec<_>>(), full("Rust", &edited));

        // Random edits: lines added and removed anywhere, multi-byte text, the start and the end.
        let mut text = edited;
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n.max(1)
        };
        let bits = [
            "\n", "\"", "/*", "*/", "fn ", "ä", "}\n", "// x\n", "\n\n\n", "r#\"",
        ];
        for _ in 0..300 {
            let mut at = next(text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            if next(3) == 0 {
                let mut end = (at + next(80)).min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.replace_range(at..end, "");
            } else {
                text.insert_str(at, bits[next(bits.len())]);
            }
            code.update("Rust", &text);
            assert_eq!(code.spans().collect::<Vec<_>>(), full("Rust", &text));
        }
        code.update("Rust", "");
        assert_eq!(code.spans().count(), 0);
        code.update("Rust", "fn");
        assert_eq!(code.spans().collect::<Vec<_>>(), full("Rust", "fn"));
    }
}
