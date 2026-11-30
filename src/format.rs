//! Markdown editing: the format bar's commands and the keys that continue and nest lists.
//! Every command takes the text and the selection (in chars) and returns both changed.

use std::borrow::Cow;
use std::ops::Range;

#[derive(Debug, PartialEq)]
pub struct Edit {
    pub text: String,
    /// The new selection, in chars.
    pub sel: Range<usize>,
}

fn byte_of(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(b, _)| b)
}

fn char_of(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx].chars().count()
}

fn line_start(text: &str, b: usize) -> usize {
    text[..b].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, b: usize) -> usize {
    text[b..].find('\n').map_or(text.len(), |i| b + i)
}

/// Byte ranges of every line the selection touches.
fn lines(text: &str, sel: &Range<usize>) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = line_start(text, sel.start);
    loop {
        let end = line_end(text, start);
        out.push(start..end);
        if end >= sel.end || end == text.len() {
            return out;
        }
        start = end + 1;
    }
}

/// Applies non-overlapping replacements (byte ranges, in order) and moves the selection with them.
/// Text inserted exactly at a selection edge pushes that edge forward.
fn apply(text: &str, edits: &[(Range<usize>, String)], sel: Range<usize>) -> Edit {
    let map = |p: usize| {
        let mut shift = 0isize;
        for (r, ins) in edits {
            if r.end <= p {
                shift += ins.len() as isize - r.len() as isize;
            } else if r.start < p {
                return (r.start as isize + shift) as usize + ins.len().min(p - r.start);
            }
        }
        (p as isize + shift) as usize
    };
    let mut out = String::with_capacity(text.len() + 16);
    let mut last = 0;
    for (r, ins) in edits {
        out.push_str(&text[last..r.start]);
        out.push_str(ins);
        last = r.end;
    }
    out.push_str(&text[last..]);
    let (a, b) = (map(sel.start), map(sel.end));
    Edit {
        sel: char_of(&out, a)..char_of(&out, b),
        text: out,
    }
}

fn bytes(text: &str, sel: &Range<usize>) -> Range<usize> {
    byte_of(text, sel.start)..byte_of(text, sel.end)
}

// ── Inline markers ────────────────────────────────────────────────────

fn run(s: impl Iterator<Item = char>, ch: char) -> usize {
    s.take(3).take_while(|&c| c == ch).count()
}

/// "**x**" is bold, "*x*" italic and "***x***" both, so a run of three counts as wrapped for either.
fn is_wrapped(run: usize, len: usize) -> bool {
    run == len || run == 3
}

/// Bold (`**`), italic (`*`) or strikethrough (`~~`): wraps the selection, or unwraps it if it already is.
pub fn toggle_wrap(text: &str, sel: Range<usize>, marker: &str) -> Edit {
    let ch = marker.chars().next().unwrap();
    let len = marker.len();
    let r = bytes(text, &sel);
    let before = run(text[..r.start].chars().rev(), ch);
    let after = run(text[r.end..].chars(), ch);
    if is_wrapped(before.min(after), len) {
        let edits = [
            (r.start - len..r.start, String::new()),
            (r.end..r.end + len, String::new()),
        ];
        return apply(text, &edits, r);
    }
    let inner = &text[r.clone()];
    if inner.len() > 2 * len
        && is_wrapped(
            run(inner.chars(), ch).min(run(inner.chars().rev(), ch)),
            len,
        )
    {
        let edits = [
            (r.start..r.start + len, String::new()),
            (r.end - len..r.end, String::new()),
        ];
        let e = apply(text, &edits, r.start..r.start);
        let start = e.sel.start;
        return Edit {
            sel: start..start + inner[len..inner.len() - len].chars().count(),
            text: e.text,
        };
    }
    let edits = [
        (r.start..r.start, marker.to_owned()),
        (r.end..r.end, marker.to_owned()),
    ];
    // The selection stays on the wrapped text, between the markers.
    Edit {
        text: apply(text, &edits, r).text,
        sel: sel.start + len..sel.end + len,
    }
}

// ── Line prefixes ─────────────────────────────────────────────────────

fn heading_prefix(line: &str) -> usize {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return 0;
    }
    let spaces = line[hashes..]
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    if spaces > 0 || hashes == line.len() {
        hashes + spaces
    } else {
        0
    }
}

/// Level 1 to 6 makes the selected lines headings; 0 makes them plain text again.
pub fn set_heading(text: &str, sel: Range<usize>, level: usize) -> Edit {
    let r = bytes(text, &sel);
    let insert = if level > 0 {
        format!("{} ", "#".repeat(level))
    } else {
        String::new()
    };
    let edits: Vec<_> = lines(text, &r)
        .into_iter()
        .map(|l| (l.start..l.start + heading_prefix(&text[l]), insert.clone()))
        .collect();
    apply(text, &edits, r)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListKind {
    Bullet,
    Numbered,
    Task,
}

/// A list item or quote at the start of a line.
#[derive(Debug, PartialEq)]
pub struct Item<'a> {
    pub indent: &'a str,
    /// The marker with its trailing space, e.g. "- ", "2. ", "- [ ] " or "> ".
    pub marker: &'a str,
    pub kind: Option<ListKind>,
    pub number: Option<u64>,
}

impl Item<'_> {
    fn len(&self) -> usize {
        self.indent.len() + self.marker.len()
    }
}

pub fn parse_item(line: &str) -> Option<Item<'_>> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let (indent, rest) = line.split_at(indent_len);
    // A marker must be followed by a space or end the line.
    let spaced = |n: usize| match rest.as_bytes().get(n) {
        None => Some(n),
        Some(b' ') => Some(n + 1),
        _ => None,
    };
    let (len, kind, number) = if rest.starts_with('>') {
        (spaced(1).unwrap_or(1), None, None)
    } else if rest.starts_with(['-', '*', '+']) {
        let len = spaced(1)?;
        let task = rest[len..]
            .get(..3)
            .is_some_and(|b| matches!(b, "[ ]" | "[x]" | "[X]"));
        match task.then(|| rest.as_bytes().get(len + 3)).flatten() {
            None if task => (len + 3, Some(ListKind::Task), None),
            Some(b' ') => (len + 4, Some(ListKind::Task), None),
            _ => (len, Some(ListKind::Bullet), None),
        }
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !matches!(rest.as_bytes().get(digits), Some(b'.' | b')')) {
            return None;
        }
        (
            spaced(digits + 1)?,
            Some(ListKind::Numbered),
            rest[..digits].parse().ok(),
        )
    };
    Some(Item {
        indent,
        marker: &rest[..len],
        kind,
        number,
    })
}

fn marker_for(kind: ListKind, i: usize) -> String {
    match kind {
        ListKind::Bullet => "- ".into(),
        ListKind::Task => "- [ ] ".into(),
        ListKind::Numbered => format!("{}. ", i + 1),
    }
}

/// Turns the selected lines into a list of this kind, or back into plain lines if they already are one.
pub fn toggle_list(text: &str, sel: Range<usize>, kind: ListKind) -> Edit {
    let r = bytes(text, &sel);
    let all = lines(text, &r);
    // Blank lines inside a selection stay blank.
    let lines: Vec<_> = if all.len() == 1 {
        all
    } else {
        all.into_iter()
            .filter(|l| !text[l.clone()].trim().is_empty())
            .collect()
    };
    let items: Vec<_> = lines
        .iter()
        .map(|l| {
            let line = &text[l.clone()];
            match parse_item(line).filter(|it| it.kind.is_some()) {
                Some(it) => (l.start + it.indent.len(), it.marker.len(), it.kind),
                None => (
                    l.start + line.len() - line.trim_start_matches([' ', '\t']).len(),
                    0,
                    None,
                ),
            }
        })
        .collect();
    let off = items.iter().all(|&(_, _, k)| k == Some(kind));
    let edits: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, &(at, len, _))| {
            (
                at..at + len,
                if off {
                    String::new()
                } else {
                    marker_for(kind, i)
                },
            )
        })
        .collect();
    apply(text, &edits, r)
}

/// Code: a selection within a line goes between backticks, several lines into a ``` block. Again, it takes them
/// out.
pub fn toggle_code(text: &str, sel: Range<usize>) -> Edit {
    let r = bytes(text, &sel);
    // A selection that ends at the start of a line doesn't take that line.
    let end = if r.end > r.start && text[..r.end].ends_with('\n') {
        r.end - 1
    } else {
        r.end
    };
    if !text[r.start..end].contains('\n') {
        return toggle_wrap(text, sel, "`");
    }
    let (ls, le) = (line_start(text, r.start), line_end(text, end));
    let fence = |l: &str| l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~");
    let above = (ls > 0).then(|| line_start(text, ls - 1));
    let below = (le < text.len()).then(|| line_end(text, le + 1));
    if let (Some(a), Some(b)) = (above, below) {
        if fence(&text[a..ls - 1]) && matches!(text[le + 1..b].trim(), "```" | "~~~") {
            return apply(text, &[(a..ls, String::new()), (le..b, String::new())], r);
        }
    }
    let edits = [(ls..ls, "```\n".to_owned()), (le..le, "\n```".to_owned())];
    let (cs, ce) = (char_of(text, ls), char_of(text, le));
    Edit {
        text: apply(text, &edits, r).text,
        sel: cs + 4..ce + 4,
    }
}

/// `[selection](https://)` with the address selected, or `[text](https://)` with the text selected.
pub fn insert_link(text: &str, sel: Range<usize>, placeholder: &str) -> Edit {
    const URL: &str = "https://";
    let r = bytes(text, &sel);
    let label = if r.is_empty() {
        placeholder
    } else {
        &text[r.clone()]
    };
    let e = apply(
        text,
        &[(r.clone(), format!("[{label}]({URL})"))],
        r.start..r.start,
    );
    let label_chars = label.chars().count();
    let start = sel.start + 1;
    let new_sel = if r.is_empty() {
        start..start + label_chars
    } else {
        start + label_chars + 2..start + label_chars + 2 + URL.len()
    };
    Edit {
        text: e.text,
        sel: new_sel,
    }
}

/// A two-column table below the current line, with the first header selected.
pub fn insert_table(text: &str, sel: Range<usize>, header: impl Fn(usize) -> String) -> Edit {
    let b = byte_of(text, sel.end);
    let (ls, le) = (line_start(text, b), line_end(text, b));
    let (h1, h2) = (header(1), header(2));
    let (w1, w2) = (h1.chars().count(), h2.chars().count());
    let table = format!(
        "| {h1} | {h2} |\n| {} | {} |\n| {} | {} |",
        "-".repeat(w1),
        "-".repeat(w2),
        " ".repeat(w1),
        " ".repeat(w2)
    );
    // A table right after a paragraph needs a blank line in between.
    let blank = text[ls..le].trim().is_empty();
    let (at, lead) = if blank {
        (ls..le, "")
    } else {
        (le..le, "\n\n")
    };
    let e = apply(
        text,
        &[(at.clone(), format!("{lead}{table}"))],
        at.start..at.start,
    );
    let start = char_of(&e.text, at.start) + lead.len() + 2;
    Edit {
        text: e.text,
        sel: start..start + w1,
    }
}

// ── Keys ──────────────────────────────────────────────────────────────

/// Enter in a list or quote: continues it. On an empty item it steps out one level, or ends the list.
/// `None` means Enter does what it always does.
pub fn continue_markup(text: &str, cursor: usize) -> Option<Edit> {
    let b = byte_of(text, cursor);
    let (ls, le) = (line_start(text, b), line_end(text, b));
    let line = &text[ls..le];
    let item = parse_item(line)?;
    if b < ls + item.len() {
        return None;
    }
    if line[item.len()..].trim().is_empty() && b == le {
        if item.indent.is_empty() {
            return Some(apply(text, &[(ls..le, String::new())], ls..ls));
        }
        let cut = if item.indent.starts_with('\t') {
            1
        } else {
            item.indent.len().min(4)
        };
        return Some(apply(text, &[(ls..ls + cut, String::new())], b..b));
    }
    let next = match (item.kind, item.number) {
        (Some(ListKind::Numbered), Some(n)) => {
            format!("{}{}", n + 1, &item.marker[n.to_string().len()..])
        }
        (Some(ListKind::Task), _) => format!("{} [ ] ", &item.marker[..1]),
        _ => item.marker.to_owned(),
    };
    Some(apply(
        text,
        &[(b..b, format!("\n{}{next}", item.indent))],
        b..b,
    ))
}

/// The width of a line's indentation, a tab counting as four.
fn indent_width(line: &str) -> usize {
    line.chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

/// A line that ends a list instead of continuing its paragraph: a fence, heading or quote at its start.
fn breaks_list(line: &str) -> bool {
    let l = line.trim_start();
    l.starts_with("```") || l.starts_with("~~~") || l.starts_with('#') || l.starts_with('>')
}

/// The lines (byte ranges) of the list around line `k`: items, the lines indented under them, paragraph
/// lines that continue an item, and the blank lines between them. `None` if line `k` isn't in a list.
fn list_block(text: &str, all: &[Range<usize>], k: usize) -> Option<Range<usize>> {
    let line = |i: usize| &text[all[i].clone()];
    let blank = |i: usize| line(i).trim().is_empty();
    let item = |i: usize| parse_item(line(i)).is_some_and(|it| it.kind.is_some());
    let inner = |i: usize| !blank(i) && (item(i) || indent_width(line(i)) > 0);
    let plain = |i: usize| !blank(i) && !inner(i) && !breaks_list(line(i));
    // A list line at line k, or above it in the same paragraph, or next to it if it's blank.
    let mut top = k;
    if blank(k) {
        top = if k > 0 && inner(k - 1) {
            k - 1
        } else if k + 1 < all.len() && inner(k + 1) {
            k + 1
        } else {
            return None;
        };
    }
    while plain(top) && top > 0 && !blank(top - 1) {
        top -= 1;
    }
    if !inner(top) {
        return None;
    }
    // Upwards: list lines, blanks with a list line above them, paragraph lines that continue an item.
    let mut a = top;
    while a > 0 {
        let mut j = a - 1;
        while j > 0 && blank(j) {
            j -= 1;
        }
        if inner(j) {
            a = j;
            continue;
        }
        if j + 1 < a || !plain(j) {
            break;
        }
        let mut p = j;
        while p > 0 && plain(p - 1) {
            p -= 1;
        }
        if p == 0 || !inner(p - 1) {
            break;
        }
        a = p - 1;
    }
    // Downwards: list lines, paragraph lines right after a line in it, blanks followed by a list line.
    let mut b = k.max(top);
    while b + 1 < all.len() {
        let j = b + 1;
        if inner(j) || plain(j) && !blank(b) {
            b = j;
            continue;
        }
        let mut n = j;
        while n < all.len() && blank(n) {
            n += 1;
        }
        if n < all.len() && inner(n) {
            b = n;
            continue;
        }
        break;
    }
    Some(a..b + 1)
}

/// Numbers every numbered list in the list around the selection in order, from its first item's number on.
/// Called after the edits that add, move or remove list items.
pub fn renumber(edit: Edit) -> Edit {
    let text = edit.text.as_str();
    let mut all = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if c == '\n' {
            all.push(start..i);
            start = i + 1;
        }
    }
    all.push(start..text.len());
    let cursor = byte_of(text, edit.sel.start);
    let k = all
        .iter()
        .position(|l| l.end >= cursor)
        .unwrap_or(all.len() - 1);
    let Some(block) = list_block(text, &all, k) else {
        return edit;
    };
    // Open lists, innermost last: (marker column, content column, next number and delimiter if numbered).
    let mut open: Vec<(usize, usize, Option<(u64, u8)>)> = Vec::new();
    let mut edits = Vec::new();
    let mut after_blank = false;
    for l in &all[block] {
        let line = &text[l.clone()];
        if line.trim().is_empty() {
            after_blank = true;
            continue;
        }
        let w = indent_width(line);
        match parse_item(line).filter(|it| it.kind.is_some()) {
            Some(it) => {
                while open.last().is_some_and(|&(m, ..)| m > w) {
                    open.pop();
                }
                let delim = it.marker.as_bytes()[it.marker.trim_end().len() - 1];
                let numbered = it.kind == Some(ListKind::Numbered);
                let sibling = open.last().filter(|&&(m, c, _)| m <= w && w < c).copied();
                let n = match sibling {
                    Some((_, _, Some((next, d)))) if numbered && d == delim => next,
                    _ => it.number.unwrap_or(1),
                };
                if sibling.is_some() {
                    open.pop();
                }
                if numbered && Some(n) != it.number {
                    let at = l.start + it.indent.len();
                    let digits = it.marker.bytes().take_while(u8::is_ascii_digit).count();
                    edits.push((at..at + digits, n.to_string()));
                }
                let content = w + it.marker.len().max(1);
                open.push((w, content, numbered.then_some((n + 1, delim))));
            }
            // A paragraph line after a blank one ends the lists it isn't indented under.
            None if after_blank => {
                while open.last().is_some_and(|&(_, c, _)| c > w) {
                    open.pop();
                }
            }
            None => {}
        }
        after_blank = false;
    }
    if edits.is_empty() {
        return edit;
    }
    apply(text, &edits, bytes(text, &edit.sel))
}

// ── Tables ────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// The byte ranges of a table row's cells, between its pipes. Escaped pipes and pipes in code don't count.
fn cells(line: &str) -> Vec<Range<usize>> {
    let mut pipes = Vec::new();
    let (mut code, mut escaped) = (false, false);
    for (i, c) in line.char_indices() {
        match c {
            '\\' if !escaped => {
                escaped = true;
                continue;
            }
            '`' if !escaped => code = !code,
            '|' if !escaped && !code => pipes.push(i),
            _ => {}
        }
        escaped = false;
    }
    let lead = line.len() - line.trim_start().len();
    let mut bounds: Vec<isize> = Vec::new();
    if pipes.first() != Some(&lead) {
        bounds.push(lead as isize - 1);
    }
    bounds.extend(pipes.iter().map(|&p| p as isize));
    let trail = line.trim_end().len();
    if pipes.last().is_none_or(|&p| p + 1 != trail) {
        bounds.push(trail as isize);
    }
    bounds
        .windows(2)
        .map(|w| (w[0] + 1) as usize..w[1] as usize)
        .collect()
}

fn is_delimiter_row(line: &str) -> bool {
    let cells = cells(line);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = line[c.clone()].trim();
            let dashes = c.trim_start_matches(':').trim_end_matches(':');
            !dashes.is_empty() && dashes.bytes().all(|b| b == b'-')
        })
}

/// Ctrl+arrow in a table: the cursor goes to the start of the next cell that way, in the row or across rows. `None`
/// outside a table, and where there is no cell that way.
pub fn table_move(text: &str, cursor: usize, dir: Dir) -> Option<usize> {
    let b = byte_of(text, cursor);
    // The table's rows: the lines around the cursor with a pipe in them, the second one its delimiter row.
    let row_at = |s: usize| {
        let e = line_end(text, s);
        text[s..e].contains('|').then_some(s..e)
    };
    let here = row_at(line_start(text, b))?;
    let mut rows = vec![here.clone()];
    while rows[0].start > 0 {
        match row_at(line_start(text, rows[0].start - 1)) {
            Some(r) => rows.insert(0, r),
            None => break,
        }
    }
    while rows.last().unwrap().end < text.len() {
        match row_at(rows.last().unwrap().end + 1) {
            Some(r) => rows.push(r),
            None => break,
        }
    }
    let delimiter = rows
        .iter()
        .position(|r| is_delimiter_row(&text[r.clone()]))?;
    if delimiter != 1 {
        return None;
    }
    rows.remove(1);
    let row = rows.iter().position(|r| r.start == here.start)?;
    let cells_of = |r: usize| cells(&text[rows[r].clone()]);
    let here_cells = cells_of(row);
    let col = here_cells
        .iter()
        .position(|c| b - here.start <= c.end)
        .unwrap_or(here_cells.len().saturating_sub(1));
    let (r, c) = match dir {
        Dir::Right if col + 1 < here_cells.len() => (row, col + 1),
        Dir::Right if row + 1 < rows.len() => (row + 1, 0),
        Dir::Left if col > 0 => (row, col - 1),
        Dir::Left if row > 0 => (row - 1, cells_of(row - 1).len().checked_sub(1)?),
        Dir::Up if row > 0 => (row - 1, col),
        Dir::Down if row + 1 < rows.len() => (row + 1, col),
        _ => return None,
    };
    let cells = cells_of(r);
    let cell = cells.get(c).or(cells.last())?;
    let line = &text[rows[r].clone()];
    let content = &line[cell.clone()];
    let pad = content.len() - content.trim_start().len();
    // An empty cell: after its first space.
    let at = if content.trim().is_empty() {
        pad.min(1)
    } else {
        pad
    };
    Some(char_of(text, rows[r].start + cell.start + at))
}

/// Tab. In a Markdown list it nests the selected items; otherwise it types a tab, or indents every selected line.
pub fn indent(text: &str, sel: Range<usize>, markdown: bool) -> Edit {
    let r = bytes(text, &sel);
    let lines = lines(text, &r);
    let in_list = markdown
        && lines
            .iter()
            .all(|l| parse_item(&text[l.clone()]).is_some_and(|it| it.kind.is_some()));
    if in_list {
        let mut edits: Vec<_> = lines
            .iter()
            .map(|l| (l.start..l.start, "    ".to_owned()))
            .collect();
        // A numbered item that starts a nested list counts from 1, or the nested list would start at its old number.
        if let [l] = lines.as_slice() {
            let item = parse_item(&text[l.clone()]).unwrap();
            let prev = (l.start > 0)
                .then(|| &text[line_start(text, l.start - 1)..l.start - 1])
                .and_then(parse_item);
            let starts_list = prev.is_none_or(|p| {
                p.kind != Some(ListKind::Numbered) || p.indent.len() != item.indent.len() + 4
            });
            if let (Some(n), true) = (item.number, starts_list) {
                if n != 1 {
                    let at = l.start + item.indent.len();
                    edits.push((at..at + n.to_string().len(), "1".into()));
                }
            }
        }
        return apply(text, &edits, r);
    }
    if lines.len() > 1 {
        let edits: Vec<_> = lines
            .iter()
            .map(|l| (l.start..l.start, "\t".to_owned()))
            .collect();
        return apply(text, &edits, r);
    }
    let e = apply(text, &[(r.clone(), "\t".into())], r.start..r.start);
    Edit {
        sel: e.sel.end..e.sel.end,
        text: e.text,
    }
}

/// Shift+Tab: removes one level of indentation (a tab or up to four spaces) from every selected line.
pub fn outdent(text: &str, sel: Range<usize>) -> Edit {
    let r = bytes(text, &sel);
    let edits: Vec<_> = lines(text, &r)
        .into_iter()
        .map(|l| {
            let line = &text[l.clone()];
            let cut = if line.starts_with('\t') {
                1
            } else {
                line.bytes().take(4).take_while(|&b| b == b' ').count()
            };
            (l.start..l.start + cut, String::new())
        })
        .collect();
    apply(text, &edits, r)
}

/// The text the preview renders. A list item that is only its marker ("- " right after pressing Enter and Tab)
/// would read as a heading underline for the line above, so it gets an invisible character.
pub fn for_preview(text: &str) -> Cow<'_, str> {
    let bare = |l: &str| matches!(l.trim(), "-" | "*" | "+");
    if !text.lines().any(bare) {
        return Cow::Borrowed(text);
    }
    let fixed: Vec<String> = text
        .lines()
        .map(|l| {
            if bare(l) {
                format!("{} \u{200B}", l.trim_end())
            } else {
                l.to_owned()
            }
        })
        .collect();
    Cow::Owned(fixed.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows the result with [ ] around the new selection.
    fn show(e: Edit) -> String {
        let a = byte_of(&e.text, e.sel.start);
        let b = byte_of(&e.text, e.sel.end);
        format!("{}[{}]{}", &e.text[..a], &e.text[a..b], &e.text[b..])
    }

    #[test]
    fn code() {
        assert_eq!(show(toggle_code("a word", 2..6)), "a `[word]`");
        assert_eq!(show(toggle_code("a `word`", 3..7)), "a [word]");
        assert_eq!(show(toggle_code("ab", 1..1)), "a`[]`b");
        // Several lines become a block, selected whole; the same selection again takes the fences out.
        let block = toggle_code("x\nfn a() {\n}\ny", 2..12);
        assert_eq!(show(block), "x\n```\n[fn a() {\n}]\n```\ny");
        let back = toggle_code("x\n```\nfn a() {\n}\n```\ny", 6..16);
        assert_eq!(show(back), "x\n[fn a() {\n}]\ny");
        // A selection that ends at the start of the next line doesn't take it.
        assert_eq!(show(toggle_code("a\nb\nc", 0..4)), "```\n[a\nb]\n```\nc");
    }

    #[test]
    fn moves_between_table_cells() {
        let t = "Text\n\n| Name | Age |\n|:-----|----:|\n| Ann  | 31  |\n| Bob  |     |\n\nAfter | pipe";
        let at = |s: &str| t.find(s).unwrap();
        let go = |from: usize, dir| table_move(t, from, dir);
        // Along the row, and from the end of a row to the start of the next; the delimiter row is skipped.
        assert_eq!(go(at("Name"), Dir::Right), Some(at("Age")));
        assert_eq!(go(at("Age") + 2, Dir::Right), Some(at("Ann")));
        assert_eq!(go(at("Ann"), Dir::Left), Some(at("Age")));
        assert_eq!(go(at("Ann") + 1, Dir::Up), Some(at("Name")));
        assert_eq!(go(at("31"), Dir::Down), Some(at("31") + 15));
        assert_eq!(go(at("Name"), Dir::Up), None);
        assert_eq!(go(at("Bob"), Dir::Down), None);
        // Outside a table, and in lines with a pipe that aren't one.
        assert_eq!(go(0, Dir::Right), None);
        assert_eq!(go(at("pipe"), Dir::Left), None);
        // Rows without the outer pipes, and a pipe in code.
        let t = "a | `x|y`\n--|--\n1 | 2";
        assert_eq!(table_move(t, 0, Dir::Right), Some(t.find('`').unwrap()));
        assert_eq!(
            table_move(t, t.find('`').unwrap(), Dir::Down),
            Some(t.len() - 1)
        );
    }

    #[test]
    fn wraps_and_unwraps() {
        assert_eq!(show(toggle_wrap("a word", 2..6, "**")), "a **[word]**");
        assert_eq!(show(toggle_wrap("a **word**", 4..8, "**")), "a [word]");
        assert_eq!(show(toggle_wrap("a **word**", 2..10, "**")), "a [word]");
        assert_eq!(show(toggle_wrap("ab", 1..1, "~~")), "a~~[]~~b");
    }

    #[test]
    fn keeps_bold_and_italic_apart() {
        assert_eq!(show(toggle_wrap("**word**", 2..6, "*")), "***[word]***");
        assert_eq!(show(toggle_wrap("***word***", 3..7, "*")), "**[word]**");
        assert_eq!(show(toggle_wrap("***word***", 3..7, "**")), "*[word]*");
        assert_eq!(show(toggle_wrap("*word*", 1..5, "**")), "***[word]***");
    }

    #[test]
    fn works_with_umlauts() {
        assert_eq!(
            show(toggle_wrap("schön grün", 6..10, "**")),
            "schön **[grün]**"
        );
    }

    #[test]
    fn headings() {
        assert_eq!(show(set_heading("Title", 0..0, 2)), "## []Title");
        assert_eq!(show(set_heading("### Title", 9..9, 1)), "# Title[]");
        assert_eq!(show(set_heading("# Title", 7..7, 0)), "Title[]");
        assert_eq!(show(set_heading("a\nb", 0..3, 3)), "### [a\n### b]");
    }

    #[test]
    fn lists() {
        assert_eq!(
            show(toggle_list("a\nb", 0..3, ListKind::Bullet)),
            "- [a\n- b]"
        );
        assert_eq!(
            show(toggle_list("- a\n- b", 0..7, ListKind::Bullet)),
            "[a\nb]"
        );
        assert_eq!(
            show(toggle_list("a\n\nb", 0..4, ListKind::Numbered)),
            "1. [a\n\n2. b]"
        );
        assert_eq!(
            show(toggle_list("  - a", 5..5, ListKind::Task)),
            "  - [ ] a[]"
        );
        assert_eq!(show(toggle_list("1. a", 4..4, ListKind::Bullet)), "- a[]");
    }

    #[test]
    fn links_and_tables() {
        assert_eq!(
            show(insert_link("see docs", 4..8, "text")),
            "see [docs]([https://])"
        );
        assert_eq!(show(insert_link("", 0..0, "text")), "[[text]](https://)");
        let h = |n: usize| format!("Col {n}");
        assert_eq!(
            show(insert_table("", 0..0, h)),
            "| [Col 1] | Col 2 |\n| ----- | ----- |\n|       |       |"
        );
        assert_eq!(
            show(insert_table("text", 2..2, h)),
            "text\n\n| [Col 1] | Col 2 |\n| ----- | ----- |\n|       |       |"
        );
    }

    #[test]
    fn parses_items() {
        assert_eq!(
            parse_item("  - [x] done").map(|i| (i.indent, i.marker, i.kind)),
            Some(("  ", "- [x] ", Some(ListKind::Task)))
        );
        assert_eq!(
            parse_item("12) x").map(|i| (i.marker, i.number)),
            Some(("12) ", Some(12)))
        );
        assert_eq!(
            parse_item("> quote").map(|i| (i.marker, i.kind)),
            Some(("> ", None))
        );
        assert_eq!(parse_item("-x"), None);
        assert_eq!(parse_item("2024 was"), None);
    }

    /// Renumbers the text with the cursor at `|`.
    fn renumbered(t: &str) -> String {
        let at = t.find('|').unwrap();
        let text = t.replace('|', "");
        let c = text[..at].chars().count();
        show(renumber(Edit { text, sel: c..c }))
    }

    #[test]
    fn renumbers_lists() {
        // Enter after "1. a" adds a second "2.": the items below move up.
        assert_eq!(
            renumbered("1. a\n2. |\n2. b\n3. c\n\nAfter\n\n7. other"),
            "1. a\n2. []\n3. b\n4. c\n\nAfter\n\n7. other"
        );
        // A deleted item closes the gap; the start number stays.
        assert_eq!(renumbered("3. a\n5. b|\n6. c"), "3. a\n4. b[]\n5. c");
        // Nested lists count on their own; the outer list counts on past them, over blanks and paragraphs.
        assert_eq!(
            renumbered("1. a\n    1. x\n    3. y|\n3. b\n\n   more of b\n\n5. c"),
            "1. a\n    1. x\n    2. y[]\n2. b\n\n   more of b\n\n3. c"
        );
        // A paragraph line right after an item continues it; one after a blank line ends the list.
        assert_eq!(renumbered("1. a\nlazy|\n5. b"), "1. a\nlazy[]\n2. b");
        assert_eq!(renumbered("1. a|\n\nPara\n5. b"), "1. a[]\n\nPara\n5. b");
        // Bullets and the other delimiter start new lists, as in the preview.
        assert_eq!(
            renumbered("1. a\n- b|\n5. c\n6) d"),
            "1. a\n- b[]\n5. c\n6) d"
        );
        // From the middle of the list, and with the cursor in a paragraph line under an item.
        assert_eq!(renumbered("1. a\n1. b\n1. c|"), "1. a\n2. b\n3. c[]");
        assert_eq!(renumbered("Text|\n\n1. a\n1. b"), "Text[]\n\n1. a\n1. b");
        assert_eq!(renumbered("9. a\n9. b|"), "9. a\n10. b[]");
    }

    #[test]
    fn enter_continues_and_ends_lists() {
        let enter = |t: &str| show(continue_markup(t, t.chars().count()).expect("handled"));
        assert_eq!(enter("- one"), "- one\n- []");
        assert_eq!(enter("9. nine"), "9. nine\n10. []");
        assert_eq!(enter("- [x] done"), "- [x] done\n- [ ] []");
        assert_eq!(enter("> said"), "> said\n> []");
        // An empty nested item steps out one level, an empty top-level item ends the list.
        assert_eq!(enter("- one\n    - "), "- one\n- []");
        assert_eq!(enter("- one\n- "), "- one\n[]");
        assert_eq!(continue_markup("plain", 5), None);
        // Enter inside the marker itself is plain Enter.
        assert_eq!(continue_markup("- one", 1), None);
    }

    #[test]
    fn enter_splits_an_item() {
        assert_eq!(
            show(continue_markup("- onetwo", 5).unwrap()),
            "- one\n- []two"
        );
    }

    #[test]
    fn tab_nests_list_items_and_types_tabs() {
        assert_eq!(show(indent("- a\n- b", 7..7, true)), "- a\n    - b[]");
        assert_eq!(show(indent("1. a\n2. b", 9..9, true)), "1. a\n    1. b[]");
        assert_eq!(
            show(indent("1. a\n    1. b\n3. c", 18..18, true)),
            "1. a\n    1. b\n    3. c[]"
        );
        assert_eq!(show(indent("abc", 0..0, true)), "\t[]abc");
        assert_eq!(show(indent("- a", 3..3, false)), "- a\t[]");
        assert_eq!(show(indent("a\nb", 0..3, false)), "\t[a\n\tb]");
        assert_eq!(show(outdent("\ta\n    b", 0..8)), "[a\nb]");
    }

    #[test]
    fn preview_keeps_bare_markers_as_list_items() {
        assert_eq!(for_preview("- one\n    - "), "- one\n    - \u{200B}");
        assert!(matches!(for_preview("# fine"), Cow::Borrowed(_)));
    }
}
