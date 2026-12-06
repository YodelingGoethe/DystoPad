//! The licenses of everything DystoPad is built from, as a page in the browser (Settings → Licenses).
//! They're compiled in, so every download carries them, the portable `.exe` included.
//! `assets/licenses/crates.html` is made by cargo-about from `Cargo.lock` (`about.toml`, `about.hbs`);
//! the syntax definitions' licenses come from two-face, so they always match the grammars built in.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use crate::print::{CSS, escape};

const GPL: &str = include_str!("../LICENSE");
const CRATES: &str = include_str!("../assets/licenses/crates.html");

/// Fonts, icons and styles copied into DystoPad: name, where it's from, license text.
const BUNDLED: [(&str, &str, &str); 8] = [
    (
        "Quicksand",
        "https://github.com/andrew-paglinawan/QuicksandFamily",
        include_str!("../assets/fonts/OFL-Quicksand.txt"),
    ),
    (
        "Tilt Neon",
        "https://github.com/googlefonts/Tilt-Fonts",
        include_str!("../assets/fonts/OFL-TiltNeon.txt"),
    ),
    (
        "Chakra Petch",
        "https://github.com/google/fonts/tree/main/ofl/chakrapetch",
        include_str!("../assets/fonts/OFL-ChakraPetch.txt"),
    ),
    (
        "Barlow",
        "https://github.com/google/fonts/tree/main/ofl/barlow",
        include_str!("../assets/fonts/OFL-Barlow.txt"),
    ),
    (
        "Hack (egui's built-in monospace font)",
        "https://github.com/source-foundry/Hack",
        include_str!("../assets/licenses/Hack-MIT-Bitstream-Vera.txt"),
    ),
    (
        "Lucide icons",
        "https://lucide.dev",
        include_str!("../assets/licenses/Lucide-ISC.txt"),
    ),
    (
        "Octicons",
        "https://github.com/primer/octicons",
        include_str!("../assets/licenses/Octicons-MIT.txt"),
    ),
    (
        "github-markdown-css",
        "https://github.com/sindresorhus/github-markdown-css",
        include_str!("../assets/licenses/github-markdown-css-MIT.txt"),
    ),
];

const PAGE_CSS: &str = "
body { margin: 0; background: #fff; }
.markdown-body { box-sizing: border-box; max-width: 980px; margin: 0 auto; padding: 32px 45px; }
.markdown-body pre { white-space: pre-wrap; overflow-wrap: anywhere; }
.markdown-body summary { cursor: pointer; color: #59636e; }";

fn section(html: &mut String, name: &str, url: &str, text: &str) {
    let _ = write!(
        html,
        "<h3>{}</h3>\n<p><a href=\"{url}\">{url}</a></p>\n\
         <details><summary>License text</summary>\n<pre>{}</pre>\n</details>\n",
        escape(name),
        escape(text)
    );
}

/// `02_Extra/HTML_(Twig)/LICENSE` → `HTML (Twig)`. The first folder only sorts bat's grammars;
/// a file that isn't the license itself (a NOTICE) keeps its name.
fn grammar_name(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let path = path.trim_start_matches("syntaxes/");
    let path = path.split_once('/').map_or(path, |(_, rest)| rest);
    let name = match path.rsplit_once('/') {
        Some((dir, file)) if file.to_lowercase().starts_with("license") => dir.to_owned(),
        Some((dir, file)) => format!("{dir} ({file})"),
        None => path.to_owned(),
    };
    name.replace('_', " ")
}

pub fn page() -> String {
    let mut html = String::from(
        "<h1>DystoPad</h1>\n\
         <p>DystoPad is free software under the GNU General Public License v3.0 or later. \
         Its source code: <a href=\"https://github.com/YodelingGoethe/DystoPad\">github.com/YodelingGoethe/DystoPad</a>.</p>\n",
    );
    let _ = write!(
        html,
        "<details><summary>GNU General Public License v3.0</summary>\n<pre>{}</pre>\n</details>\n",
        escape(GPL)
    );
    html.push_str("<h2>Fonts, icons and styles</h2>\n");
    for (name, url, text) in BUNDLED {
        section(&mut html, name, url, text);
    }
    html.push_str(
        "<h2>Syntax definitions</h2>\n\
         <p>The grammars that color code files, collected by \
         <a href=\"https://github.com/sharkdp/bat\">bat</a> and bundled by \
         <a href=\"https://github.com/CosmicHorrorDev/two-face\">two-face</a>.</p>\n",
    );
    for license in two_face::acknowledgement::listing().for_syntaxes() {
        let _ = write!(
            html,
            "<h3>{}</h3>\n<details><summary>License text</summary>\n<pre>{}</pre>\n</details>\n",
            escape(&grammar_name(&license.rel_path)),
            escape(&license.text)
        );
    }
    html.push_str("<h2>Rust crates</h2>\n");
    html.push_str(CRATES);
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <title>DystoPad: licenses</title><style>{CSS}{PAGE_CSS}</style></head>\n\
         <body><article class=\"markdown-body\">\n{html}</article></body></html>\n"
    )
}

/// Opens the page in the default browser.
pub fn open() -> io::Result<()> {
    let file = std::env::temp_dir().join("DystoPad licenses.html");
    std::fs::write(&file, page())?;
    open::that_detached(&file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licenses_page_lists_everything() {
        let html = page();
        for (name, _, _) in BUNDLED {
            assert!(html.contains(&escape(name)), "{name}");
        }
        assert!(html.contains("GNU GENERAL PUBLIC LICENSE"));
        assert!(html.contains("Copyright (c) 2026 Lucide Icons and Contributors"));
        assert!(html.contains("BITSTREAM VERA LICENSE"));
        assert!(html.contains("The Chakra Petch Project Authors"));
        assert!(html.contains("The Barlow Project Authors"));
        // The grammars' licenses and the crates (egui among them) are filled in.
        assert!(two_face::acknowledgement::listing().for_syntaxes().len() > 10);
        assert!(html.contains("egui 0."));
        assert!(html.contains("epaint_default_fonts"));
        // License texts are text: no markup gets through, and the page runs no script.
        assert!(!html.contains("<script"));
        assert_eq!(
            html.matches("<pre>").count(),
            html.matches("</pre>").count()
        );
    }

    #[test]
    fn grammars_are_named_by_their_folder() {
        let name = |p: &str| grammar_name(Path::new(p));
        assert_eq!(name("01_Packages/Rust/LICENSE.txt"), "Rust");
        assert_eq!(name("syntaxes/02_Extra/HTML_(Twig)/LICENSE"), "HTML (Twig)");
        assert_eq!(name("02_Extra/MediaWiki/license.md"), "MediaWiki");
        assert_eq!(
            name("02_Extra/Lean/vscode-lean4/LICENSE"),
            "Lean/vscode-lean4"
        );
        assert_eq!(name("02_Extra/PureScript/NOTICE"), "PureScript (NOTICE)");
    }
}
