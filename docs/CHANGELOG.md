# Changelog

Versions are `major.minor.hotfix`. Each version is a `vX.Y.Z` tag on the Releases page, with a Windows installer, a portable Windows `.exe`, a Linux `.deb` and a Linux AppImage.

## 1.7.0 (2026-12-06)

- **Copy buttons on code** in the preview, as on GitHub: point at inline `code` and a small copy button shows above its right end; point at a code block and one shows in its top-right corner. A click puts the code on the clipboard, and the button turns into a green tick. Settings can turn them off.

## 1.6.0 (2026-12-06)

- **A new look, Dysto,** is the default: soft red on black, with thin dark-red lines, corners cut at an angle and no glow. It's kept low in contrast, so it's easy on the eyes when you read for hours. Syntax colors and the colors of GitHub's alerts stay as they were.
- **Settings → Look** switches between Dysto and the neon look of earlier versions.
- **Settings → Dysto Preview** draws the Markdown preview in the Dysto look too. It's off by default, so the preview keeps GitHub's dark style.
- **A new app icon** to match: a red ".Md" on a black square with cut corners.

## 1.5.1 (2026-12-03)

- **Licenses** in Settings, next to "What's new", opens the licenses of everything DystoPad is built from in the browser: the fonts, icons, syntax definitions and Rust libraries, and DystoPad's own GPL. Every download now carries them, the portable `.exe` included.

## 1.5.0 (2026-11-30)

- **Code files** open with syntax highlighting and line numbers, so you can read code without starting an IDE: Rust, C and C++, C#, Java, JavaScript and TypeScript, HTML, CSS, JSON, XML, YAML, TOML, INI, PowerShell, Swift, Dockerfiles, CMake, Python, Go, shell scripts and about 200 more. The language comes from the file's name; the status bar shows it, and clicking it picks another, or plain text. Code isn't wrapped unless you turn on "Word wrap in code files" in Settings or under View.
- **Code blocks in Markdown** know more languages too, TypeScript and TOML among them.
- **"Open with"** lists DystoPad for code files as well as text and Markdown, on Windows and Linux, without making it the default app.
- **A `.deb` package for Linux,** for Debian, Ubuntu and their relatives: `sudo apt install ./DystoPad_1.5.0_amd64.deb` puts DystoPad in the app menu and in "Open with", and `sudo apt remove dystopad` takes it out again. The AppImage stays for other distributions.

## 1.4.0 (2026-11-30)

- **The editor and the preview scroll together** in split view. Scroll either one and the other follows to the same place, also while you type. Settings can turn it off.
- **Scrolling speed** in Settings: the mouse wheel and touchpad scroll from half as far to three times as far.
- **Code:** Ctrl+´ (Ctrl+\` on US keyboards) or the new button in the format bar puts the selection in backticks, or several selected lines in a code block. Again, it takes them out.
- **Tables:** in a Markdown table, Ctrl+arrow keys go to the next cell left, right, up or down.
- **Fixed:** numbered lists keep their numbers in order in the text when you add an item with Enter, nest or un-nest one with Tab, or remove one. Before, only the preview counted on.
- **Fixed:** the ↩ at the end of a footnote scrolls back to where the footnote is referenced.

## 1.3.0 (2026-11-15)

- **F5 reloads the file** from disk, for example after another program changed it. If the tab has unsaved changes, DystoPad asks first. It's also in the File menu.
- **Mermaid diagrams:** a `mermaid` code block shows as a diagram in the preview, as on GitHub: flowcharts, sequence diagrams, pie charts and the other Mermaid diagram types. A diagram with a mistake in it shows its code instead. Printed, diagrams come out in light colors.
- **Export as PDF** in the File menu saves the document as a PDF, laid out like the printout. It uses Microsoft Edge in the background (on Linux, Chrome or Chromium), so it needs one of them installed.

## 1.2.1 (2026-11-11)

- **Fixed:** on Windows, snapping the window onto a monitor with different scaling (Win+arrow keys, or dragging it to the screen's edge) no longer makes it jump back and forth between the two monitors. It now fills exactly the half or quarter of the screen it was snapped to.
- **Fixed:** the window can snap to half of a monitor with less scaling than the one DystoPad started on, instead of staying wider than half.

## 1.2.0 (2026-11-11)

- **Tabs move between windows,** as in Windows Notepad. Drag a tab off the strip and it opens in a window of its own, right where you let go of it. Drop it on another DystoPad window's tabs and it moves there. Drag it along the strip to change the order. A window's only tab moves the whole window.
- **Several windows:** closing one of them asks about its unsaved tabs. Closing the last one doesn't ask, and the next start shows the tabs of every window that was open in one window.
- **The preview fills the window** instead of GitHub's 980-pixel column. In Settings you can keep the narrow column in Split view.
- **Wide tables fit the preview:** their cells wrap instead of the table scrolling sideways.
- **Fixed:** on Windows, Ctrl+Alt types what AltGr types (`@ € ² ³ { [ ] } \ ~ |` on a German keyboard). Ctrl+Alt+Q used to close the window instead of typing `@`.

## 1.1.0 (2026-10-31)

- **The tabs sit in the title bar,** as in Windows Notepad, next to DystoPad's own minimize, maximize and close buttons. Drag the empty space beside the tabs to move the window, double-click it to maximize, and drag the window's edges to resize it.
- **Fixed:** a new or opened tab that doesn't fit in the tab strip is now scrolled into view.

## 1.0.0 (2026-10-28)

Dystonotepad is now **DystoPad**, rebuilt from scratch in Rust as a native app. It starts with the tabs you had open in Dystonotepad, unsaved text included.

- **New icon,** with ".Md" on it.
- **Unsaved tabs are named after their first words,** as in Notepad, and Save as suggests that name.
- **Resizable split view:** drag the line between the editor and the preview.
- **The unsaved dot is blue** instead of gold.
- **Code blocks look like GitHub's:** its colors (method calls like `.load()` included), font size, line height and padding.
- **Fixed:** pressing Enter and then Tab in a list no longer turns the line above into a heading for a moment.
- **Printing** opens the document in your browser, ready to print.
- **Free software** under the GNU GPL, version 3 or later.

## 0.1.0 (2026-10-28), as Dystonotepad

The first version.

- **A plain notepad:** tabs, opening and saving text files, undo and redo, find and replace, go to line, word wrap, printing and zoom (Ctrl +/−, Ctrl+mouse wheel). The status bar shows the line, column, character count and zoom.
- **Tabs stay open** until you close them, unsaved text included, even after closing the app. Files opened from Explorer open as a new tab in the running window.
- **Markdown mode:** the switch in the bottom right turns a tab into a Markdown editor with highlighting and lists that continue on Enter, next to a live preview in GitHub's dark style. The switch at the top shows the editor, both, or only the preview. A format bar adds headings, lists, bold, italic, strikethrough, links and tables.
- **Markdown files** (`.md`) open as their preview. Saving suggests `.md` while Markdown mode is on and `.txt` otherwise.
- **English and German,** switchable in the settings.
