# DystoPad

A small notepad for the desktop, in the red-on-black look of the Dysto apps, with a Markdown mode on top. Written in Rust with [egui](https://github.com/emilk/egui); it runs on Windows and Linux.

![DystoPad in Markdown mode: the editor on the left, the preview on the right](docs/screenshot.png)

- **A plain notepad:** tabs, open, save and reload, undo and redo, find and replace, go to line, word wrap, print, PDF export and zoom. The status bar shows the line, column, character count and zoom.
- **Tabs stay open until you close them,** unsaved text included, even across restarts. An unsaved tab is named after its first words, as in Notepad. Files opened from Explorer ("Open with") or dropped on the window open as a new tab in the running window.
- **Tabs move between windows,** as in Notepad: drag a tab off the strip into a window of its own, onto another window's tabs, or along the strip to reorder.
- **Markdown mode:** the **Markdown** switch in the bottom right turns a tab into a Markdown editor with highlighting, next to a live preview in GitHub's dark style that fills the window. The switch at the top shows the editor, both, or only the preview; drag the line between them to resize. Side by side, the editor and the preview scroll together (Settings can turn that off). A format bar adds headings, lists, bold, italic, strikethrough, code, links and tables.
- **Code files** open with syntax highlighting and line numbers, for reading code without starting an IDE: Rust, C and C++, C#, Java, JavaScript and TypeScript, HTML, CSS, JSON, XML, YAML, TOML, INI, PowerShell, Swift, Dockerfiles, CMake, Python, Go, shell scripts and about 200 more, by the file's name. The status bar shows the language; click it to pick another, or plain text. Code isn't wrapped unless you turn that on.
- **Markdown files** (`.md`) open as their preview. Saving suggests `.md` while Markdown mode is on and `.txt` otherwise.
- **English and German,** switchable under the gear icon, where you can also make the mouse wheel scroll faster or slower, or switch to the neon look of earlier versions.

## Install

Each [release](https://github.com/YodelingGoethe/DystoPad/releases/latest) has four downloads:

| File | For |
| --- | --- |
| `DystoPad_<version>_x64-setup.exe` | Windows, installed. Adds DystoPad to "Open with" for text, Markdown and code files, without changing your default apps. |
| `DystoPad_<version>_x64-portable.exe` | Windows, portable. No install: put it anywhere and run it. |
| `DystoPad_<version>_amd64.deb` | Linux: Debian 12+, Ubuntu 22.04+ and their relatives, installed with `sudo apt install ./DystoPad_<version>_amd64.deb`. Adds DystoPad to the app menu and to "Open with" for text, Markdown and code files; `sudo apt remove dystopad` takes it out again. |
| `DystoPad_<version>_amd64.AppImage` | Linux, any distribution. Make it executable (`chmod +x`) and run it. |

The app isn't signed, so Windows warns on the first start: "More info", then "Run anyway".

Coming from Dystonotepad? DystoPad takes over its open tabs, unsaved text included, the first time it starts.

## Using it

| Key | Action |
| --- | --- |
| Ctrl+N / Ctrl+T | New tab |
| Ctrl+O | Open |
| Ctrl+S / Ctrl+Shift+S | Save / Save as |
| Ctrl+W | Close tab (asks first if it has unsaved changes) |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+F / Ctrl+H | Find / Replace |
| Ctrl+G | Go to line |
| F5 | Reload the file from disk (asks first if the tab has unsaved changes) |
| Ctrl+P | Print |
| Ctrl +/− / Ctrl+0, Ctrl+mouse wheel | Zoom in, out, reset |
| Tab / Shift+Tab | Indent / outdent the line or the selected lines |
| F11 | Fullscreen |

In Markdown mode:

| Key | Action |
| --- | --- |
| Enter | Continues a list, quote or checklist; Enter on an empty item ends it |
| Tab / Shift+Tab | Nests or un-nests a list item, from anywhere in it |
| Ctrl+B / Ctrl+I / Ctrl+K | Bold / italic / link |
| Ctrl+´ (Ctrl+\` on US keyboards) | Code: `inline` within a line, a code block over several lines |
| Ctrl+arrow keys in a table | Next cell left, right, up or down |

Numbered lists keep counting in order when you add, move or remove items.

The preview renders GitHub-flavored Markdown the way GitHub shows it: tables, task lists, strikethrough, footnotes, alerts (`> [!NOTE]`), bare links, code blocks in GitHub's colors, and [Mermaid](https://mermaid.js.org) diagrams (a `mermaid` code block). Images and links relative to the file work, and web links open in the browser. HTML in a document shows its text and images. Printing opens the document in your browser, ready to print: Markdown as GitHub's light style, plain text as it is. File → Export as PDF saves the same pages as a PDF; it uses Microsoft Edge, or Chrome or Chromium on Linux, without opening a window.

Files are read as UTF-8, UTF-16 (with a BOM) or, failing that, Windows-1252, and saved as UTF-8 with their original line endings (CRLF or LF).

## Build it yourself

You need the Rust toolchain ([rustup](https://rustup.rs)). Windows also needs the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) ("Desktop development with C++"). On Debian or Ubuntu, install `libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev libgtk-3-dev`.

```bash
cargo run              # the app
cargo test             # file decoding, Markdown parsing and editing, highlighting, search, printing
cargo build --release  # target/release/dystopad(.exe)
```

The Windows installer is built with [NSIS](https://nsis.sourceforge.io): `makensis /DVERSION=1.0.0 packaging\windows\installer.nsi`. The `.deb`, after the release build: `cargo install cargo-deb`, then `cargo deb --no-build` (into `target/debian`). The AppImage: `packaging/linux/appimage.sh 1.0.0`.

**Releases:** push a tag like `v1.0.0` (`git tag v1.0.0 && git push origin main v1.0.0`). GitHub Actions builds the four downloads above and publishes them on the Releases page. Versions are `major.minor.hotfix`.

[CHANGELOG.md](docs/CHANGELOG.md) lists what changed in each version, [STATUS.md](docs/STATUS.md) has the progress and next steps, and [CLAUDE.md](CLAUDE.md) the architecture notes. The look follows [Stylingguidelines.md](docs/Stylingguidelines.md): the Dysto look, and the neon look shared by the other Dysto apps.

## License

DystoPad is free software under the [GNU General Public License v3.0 or later](LICENSE).

It includes the fonts [Chakra Petch](https://github.com/google/fonts/tree/main/ofl/chakrapetch), [Barlow](https://github.com/google/fonts/tree/main/ofl/barlow), [Quicksand](https://github.com/andrew-paglinawan/QuicksandFamily) and [Tilt Neon](https://github.com/googlefonts/Tilt-Fonts) under the SIL Open Font License (`assets/fonts`), icons from [Lucide](https://lucide.dev) (ISC License) and GitHub's [Octicons](https://github.com/primer/octicons) (MIT License), [github-markdown-css](https://github.com/sindresorhus/github-markdown-css) (MIT License) for printing, and the syntax definitions that [bat](https://github.com/sharkdp/bat) collects, through [two-face](https://github.com/CosmicHorrorDev/two-face) (each under its own license). Their license texts are in `assets/fonts` and `assets/licenses`. The app carries them all, along with the licenses of the Rust crates it's built from: Settings → Licenses opens them in the browser.
