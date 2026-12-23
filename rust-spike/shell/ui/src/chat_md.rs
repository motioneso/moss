//! Safe Markdown renderer for chat replies inside `.chatd-md`.
//!
//! Renders structured paragraphs, bold/italic/code spans, bullet and numbered lists, headings,
//! blockquotes, horizontal rules, fenced code blocks, and safe external links as typed Leptos
//! DOM nodes (never raw HTML). When `streaming` is true, places the blinking `.chatd-caret`
//! inside the last rendered block to match the agreed live-steps mockup.

use leptos::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Strong(Vec<Inline>),
    Em(Vec<Inline>),
    Code(String),
    Link { label: String, href: String },
    Break,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    UnorderedList(Vec<Vec<Inline>>),
    OrderedList(Vec<Vec<Inline>>),
    Code(String),
    Blockquote(Vec<Inline>),
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
}

#[component]
pub fn Markdown(text: String, #[prop(default = false)] streaming: bool) -> impl IntoView {
    let blocks = parse_blocks(&text);
    if blocks.is_empty() {
        return view! {
            <p>{streaming.then(|| view! { <span class="chatd-caret" aria-hidden="true"></span> })}</p>
        }
        .into_any();
    }
    let last_idx = blocks.len() - 1;
    blocks
        .into_iter()
        .enumerate()
        .map(|(i, block)| render_block(block, streaming && i == last_idx))
        .collect_view()
        .into_any()
}

fn caret_view(show: bool) -> impl IntoView {
    show.then(|| view! { <span class="chatd-caret" aria-hidden="true"></span> })
}

fn render_block(block: Block, with_caret: bool) -> AnyView {
    match block {
        Block::Paragraph(inlines) => view! {
            <p>{render_inlines(inlines)}{caret_view(with_caret)}</p>
        }
        .into_any(),
        Block::Heading { level, inlines } => match level {
            1 => view! { <h1>{render_inlines(inlines)}{caret_view(with_caret)}</h1> }.into_any(),
            2 => view! { <h2>{render_inlines(inlines)}{caret_view(with_caret)}</h2> }.into_any(),
            3 => view! { <h3>{render_inlines(inlines)}{caret_view(with_caret)}</h3> }.into_any(),
            4 => view! { <h4>{render_inlines(inlines)}{caret_view(with_caret)}</h4> }.into_any(),
            5 => view! { <h5>{render_inlines(inlines)}{caret_view(with_caret)}</h5> }.into_any(),
            _ => view! { <h6>{render_inlines(inlines)}{caret_view(with_caret)}</h6> }.into_any(),
        },
        Block::UnorderedList(items) => {
            let last = items.len().saturating_sub(1);
            view! {
                <ul>
                    {items.into_iter().enumerate().map(|(idx, item)| view! {
                        <li>{render_inlines(item)}{caret_view(with_caret && idx == last)}</li>
                    }).collect_view()}
                </ul>
            }
            .into_any()
        }
        Block::OrderedList(items) => {
            let last = items.len().saturating_sub(1);
            view! {
                <ol>
                    {items.into_iter().enumerate().map(|(idx, item)| view! {
                        <li>{render_inlines(item)}{caret_view(with_caret && idx == last)}</li>
                    }).collect_view()}
                </ol>
            }
            .into_any()
        }
        Block::Code(code) => view! {
            <pre><code>{code}{caret_view(with_caret)}</code></pre>
        }
        .into_any(),
        Block::Blockquote(inlines) => view! {
            <blockquote><p>{render_inlines(inlines)}{caret_view(with_caret)}</p></blockquote>
        }
        .into_any(),
        Block::Table { head, rows } => view! {
            <div class="chatd-md__table">
                <table>
                    <thead>
                        <tr>{head.into_iter().map(|cell| view! { <th scope="col">{render_inlines(cell)}</th> }).collect_view()}</tr>
                    </thead>
                    <tbody>
                        {rows.into_iter().map(|row| view! {
                            <tr>{row.into_iter().map(|cell| view! { <td>{render_inlines(cell)}</td> }).collect_view()}</tr>
                        }).collect_view()}
                    </tbody>
                </table>
            </div>
            {caret_view(with_caret)}
        }
        .into_any(),
        Block::Rule => view! {
            <hr />
            {caret_view(with_caret)}
        }
        .into_any(),
    }
}

fn render_inlines(inlines: Vec<Inline>) -> AnyView {
    inlines
        .into_iter()
        .map(|node| match node {
            Inline::Text(t) => t.into_any(),
            Inline::Strong(children) => {
                view! { <strong>{render_inlines(children)}</strong> }.into_any()
            }
            Inline::Em(children) => view! { <em>{render_inlines(children)}</em> }.into_any(),
            Inline::Code(code) => view! { <code>{code}</code> }.into_any(),
            Inline::Link { label, href } => view! {
                <a href=href target="_blank" rel="noopener noreferrer">{label}</a>
            }
            .into_any(),
            Inline::Break => view! { <br /> }.into_any(),
        })
        .collect_view()
        .into_any()
}

pub fn parse_blocks(input: &str) -> Vec<Block> {
    let lines: Vec<&str> = input.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block.
        if trimmed.starts_with("```") {
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            blocks.push(Block::Code(code_lines.join("\n")));
            continue;
        }

        // Horizontal rule.
        if is_rule(trimmed) {
            blocks.push(Block::Rule);
            i += 1;
            continue;
        }

        // ATX heading.
        if let Some((level, rest)) = parse_heading(trimmed) {
            blocks.push(Block::Heading {
                level,
                inlines: parse_inlines(rest),
            });
            i += 1;
            continue;
        }

        // Blockquote.
        if trimmed.starts_with('>') {
            let mut quote_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(rest) = t.strip_prefix('>') {
                    quote_lines.push(rest.trim_start());
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(Block::Blockquote(parse_inlines_multiline(&quote_lines)));
            continue;
        }

        // Unordered list.
        if parse_unordered_item(trimmed).is_some() {
            let mut items = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(rest) = parse_unordered_item(t) {
                    items.push(parse_inlines(rest));
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(Block::UnorderedList(items));
            continue;
        }

        // Ordered list.
        if parse_ordered_item(trimmed).is_some() {
            let mut items = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(rest) = parse_ordered_item(t) {
                    items.push(parse_inlines(rest));
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(Block::OrderedList(items));
            continue;
        }

        // Pipe table: a header line, a line of dashes, then rows.
        if is_table_start(&lines, i) {
            let head: Vec<_> = table_cells(trimmed)
                .iter()
                .map(|c| parse_inlines(c))
                .collect();
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                let mut row: Vec<_> = table_cells(lines[i].trim())
                    .iter()
                    .map(|c| parse_inlines(c))
                    .collect();
                row.resize(head.len(), Vec::new());
                rows.push(row);
                i += 1;
            }
            blocks.push(Block::Table { head, rows });
            continue;
        }

        // Ordinary paragraph until blank line or block opener.
        let mut para_lines = Vec::new();
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with("```")
                || is_rule(t)
                || parse_heading(t).is_some()
                || t.starts_with('>')
                || parse_unordered_item(t).is_some()
                || parse_ordered_item(t).is_some()
                || is_table_start(&lines, i)
            {
                break;
            }
            para_lines.push(lines[i]);
            i += 1;
        }
        if !para_lines.is_empty() {
            blocks.push(Block::Paragraph(parse_inlines_multiline(&para_lines)));
        }
    }

    blocks
}

fn parse_inlines_multiline(lines: &[&str]) -> Vec<Inline> {
    let mut out = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push(Inline::Break);
        }
        out.extend(parse_inlines(line));
    }
    out
}

/// The trimmed cells of one table line. An escaped pipe stays inside its cell.
fn table_cells(line: &str) -> Vec<String> {
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                cells.last_mut().unwrap().push('|');
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut().unwrap().push(c),
        }
    }
    if line.ends_with('|') && cells.last().is_some_and(String::is_empty) {
        cells.pop();
    }
    cells.iter().map(|c| c.trim().to_owned()).collect()
}

fn is_table_start(lines: &[&str], i: usize) -> bool {
    let Some(divider) = lines.get(i + 1).map(|l| l.trim()) else {
        return false;
    };
    let head = lines[i].trim();
    if !head.contains('|') || !divider.contains('-') {
        return false;
    }
    let marks = table_cells(divider);
    marks.len() == table_cells(head).len()
        && marks.iter().all(|m| {
            let dashes = m.trim_matches(':');
            !dashes.is_empty() && dashes.chars().all(|c| c == '-')
        })
}

fn is_rule(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && (compact.chars().all(|c| c == '-')
            || compact.chars().all(|c| c == '*')
            || compact.chars().all(|c| c == '_'))
}

fn parse_heading(trimmed: &str) -> Option<(u8, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = trimmed[hashes..].strip_prefix(' ')?;
    Some((hashes as u8, rest.trim()))
}

fn parse_unordered_item(trimmed: &str) -> Option<&str> {
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))?;
    Some(rest.trim())
}

fn parse_ordered_item(trimmed: &str) -> Option<&str> {
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 4 {
        return None;
    }
    let after = &trimmed[digits..];
    let rest = after
        .strip_prefix(". ")
        .or_else(|| after.strip_prefix(") "))?;
    Some(rest.trim())
}

pub fn parse_inlines(input: &str) -> Vec<Inline> {
    let mut nodes = Vec::new();
    let mut buf = String::new();
    let mut rest = input;

    let flush = |buf: &mut String, nodes: &mut Vec<Inline>| {
        if !buf.is_empty() {
            nodes.push(Inline::Text(std::mem::take(buf)));
        }
    };

    while !rest.is_empty() {
        // Inline code: `...`
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                if end > 0 {
                    flush(&mut buf, &mut nodes);
                    nodes.push(Inline::Code(after[..end].to_owned()));
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }

        // Bold + italic: ***...***
        if let Some(after) = rest.strip_prefix("***") {
            if let Some(end) = after.find("***") {
                if end > 0 {
                    flush(&mut buf, &mut nodes);
                    nodes.push(Inline::Strong(vec![Inline::Em(parse_inlines(
                        &after[..end],
                    ))]));
                    rest = &after[end + 3..];
                    continue;
                }
            }
        }

        // Bold: **...**
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                if end > 0 {
                    flush(&mut buf, &mut nodes);
                    nodes.push(Inline::Strong(parse_inlines(&after[..end])));
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }

        // Italic: *...* (not starting with space)
        if let Some(after) = rest.strip_prefix('*') {
            if !after.starts_with('*') && !after.starts_with(' ') {
                if let Some(end) = after.find('*') {
                    if end > 0 && !after[..end].ends_with(' ') {
                        flush(&mut buf, &mut nodes);
                        nodes.push(Inline::Em(parse_inlines(&after[..end])));
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }

        // Safe external link: [label](https://...) or [label](http://...)
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close_bracket) = after.find("](") {
                let label = &after[..close_bracket];
                let url_rest = &after[close_bracket + 2..];
                if let Some(close_paren) = url_rest.find(')') {
                    let href = url_rest[..close_paren].trim();
                    if !label.is_empty()
                        && !label.contains(']')
                        && !label.contains('[')
                        && (href.starts_with("https://") || href.starts_with("http://"))
                        && !href.chars().any(char::is_whitespace)
                    {
                        flush(&mut buf, &mut nodes);
                        nodes.push(Inline::Link {
                            label: label.to_owned(),
                            href: href.to_owned(),
                        });
                        rest = &url_rest[close_paren + 1..];
                        continue;
                    }
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        rest = &rest[ch.len_utf8()..];
    }

    flush(&mut buf, &mut nodes);
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_report_layout_with_bold_lead_and_bullets() {
        let md = "**Moved 5 tasks to Mon 22 Dec.**\n\nLeft on the Harbour St quote:\n\n- Price the tiles\n- Confirm skip hire dates\n- Add the VAT line";
        let blocks = parse_blocks(md);
        assert_eq!(
            blocks,
            vec![
                Block::Paragraph(vec![Inline::Strong(vec![Inline::Text(
                    "Moved 5 tasks to Mon 22 Dec.".into()
                )])]),
                Block::Paragraph(vec![Inline::Text("Left on the Harbour St quote:".into())]),
                Block::UnorderedList(vec![
                    vec![Inline::Text("Price the tiles".into())],
                    vec![Inline::Text("Confirm skip hire dates".into())],
                    vec![Inline::Text("Add the VAT line".into())],
                ]),
            ]
        );
    }

    #[test]
    fn parses_a_pipe_table_after_a_paragraph() {
        let blocks = parse_blocks(
            "Here you go:\n| Day | Plan |\n| --- | :-: |\n| Mon | **Run** |\n| Tue |\n\nDone.",
        );
        let text = |s: &str| vec![Inline::Text(s.into())];
        assert_eq!(blocks.len(), 3);
        assert_eq!(
            blocks[1],
            Block::Table {
                head: vec![text("Day"), text("Plan")],
                rows: vec![
                    vec![text("Mon"), vec![Inline::Strong(text("Run"))]],
                    vec![text("Tue"), Vec::new()],
                ],
            }
        );
    }

    #[test]
    fn a_line_with_a_pipe_is_not_a_table() {
        assert!(matches!(
            parse_blocks("this | that\nnext line")[..],
            [Block::Paragraph(_)]
        ));
    }

    #[test]
    fn rejects_unsafe_links_and_preserves_safe_https_links() {
        assert_eq!(
            parse_inlines("[bad](javascript:alert(1)) and [ok](https://example.com)"),
            vec![
                Inline::Text("[bad](javascript:alert(1)) and ".into()),
                Inline::Link {
                    label: "ok".into(),
                    href: "https://example.com".into()
                }
            ]
        );
    }

    #[test]
    fn handles_brackets_before_links_and_bold_italic() {
        assert_eq!(
            parse_inlines("[done] see [report](https://example.com)"),
            vec![
                Inline::Text("[done] see ".into()),
                Inline::Link {
                    label: "report".into(),
                    href: "https://example.com".into()
                }
            ]
        );
        assert_eq!(
            parse_inlines("***bold italic***"),
            vec![Inline::Strong(vec![Inline::Em(vec![Inline::Text(
                "bold italic".into()
            )])])]
        );
    }
}
