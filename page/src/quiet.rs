//! What a mail without a design needs: telling it apart, our own look for it, links found in
//! plain text and the quoted history folded away.

use crate::clean::style_value;
use crate::parse::{Kind, Tree, is_html_space, name};

/// Marks what is folded away until asked for.
pub const FOLD: &str = "data-lm-fold";

/// Whether the sender gave the mail a look of its own, leaving the folded history aside.
pub fn designed(tree: &Tree) -> bool {
    let mut stack = vec![0];
    while let Some(id) = stack.pop() {
        if tree.attr(id, FOLD).is_some() {
            continue;
        }
        match tree.tag(id) {
            Some("table" | "img" | "svg" | "center") => return true,
            Some("style") if paints(&tree.text_of(id, usize::MAX)) => return true,
            _ => {}
        }
        let colour = tree.attr(id, "bgcolor").is_some_and(|c| !is_blank(c));
        if colour || tree.attr(id, "background").is_some() || tree.attr(id, "style").is_some_and(paints) {
            return true;
        }
        stack.extend(&tree.nodes[id].children);
    }
    false
}

fn is_blank(colour: &str) -> bool {
    let c: String = colour.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    matches!(
        c.as_str(),
        "" | "white" | "#fff" | "#ffffff" | "transparent" | "none" | "rgb(255,255,255)" | "initial" | "inherit"
    )
}

/// Whether CSS puts a colour or picture behind something.
fn paints(css: &str) -> bool {
    let lower = css.to_ascii_lowercase();
    lower.match_indices("background").any(|(at, _)| {
        // Word writes `mso-...-background` hints of its own.
        if lower[..at].ends_with('-') {
            return false;
        }
        let rest = &lower[at + "background".len()..];
        let rest = rest.strip_prefix("-color").or_else(|| rest.strip_prefix("-image")).unwrap_or(rest);
        let Some(value) = rest.trim_start().strip_prefix(':') else { return false };
        let value = value.split([';', '}']).next().unwrap_or("").replace("!important", "");
        !is_blank(&value)
    })
}

/// Drops everything that styles a mail that has no design, so our look applies.
pub fn strip_looks(tree: &mut Tree) {
    for id in tree.walk(0) {
        if tree.tag(id) == Some("style") {
            tree.detach(id);
            continue;
        }
        let hidden = tree.attr(id, "style").and_then(|s| style_value(s, "display")).is_some_and(|d| d == "none");
        // Word writes each line as a paragraph without space around it.
        let word = tree.attr(id, "class").is_some_and(|c| c.starts_with("Mso"));
        let Kind::Element { name, attrs } = &mut tree.nodes[id].kind else { continue };
        if word && &*name.local == "p" {
            name.local = "div".into();
        }
        if matches!(&*name.local, "font") {
            name.local = "span".into();
        }
        attrs.retain(|a| {
            matches!(&*a.name.local, "href" | "title" | "alt" | "start" | "type" | "dir" | "class" | "id" | FOLD)
        });
        attrs.retain(|a| !matches!(&*a.name.local, "class" | "id"));
        if hidden {
            tree.set_attr(id, "hidden", "");
        }
    }
}

/// Where a link starts in `text`: its byte range and the address it goes to.
pub fn find_link(text: &str) -> Option<(usize, usize, String)> {
    let mut start = 0;
    for word in text.split_inclusive(|c: char| c.is_whitespace() || "<>\"()[]{}".contains(c)) {
        let trimmed = word.trim_end_matches(|c: char| c.is_whitespace() || "<>\"()[]{}.,;:!?'".contains(c));
        let lead = trimmed.len() - trimmed.trim_start_matches(['\'', '*', '_']).len();
        let core = &trimmed[lead..];
        let lower = core.to_ascii_lowercase();
        let address = if ["http://", "https://", "mailto:"]
            .iter()
            .any(|start| lower.starts_with(start) && core.len() > start.len())
        {
            Some(core.to_string())
        } else if lower.starts_with("www.") && core.len() > 6 && core[4..].contains('.') {
            Some(format!("https://{core}"))
        } else if is_mail_address(core) {
            Some(format!("mailto:{core}"))
        } else {
            None
        };
        if let Some(address) = address {
            return Some((start + lead, start + lead + core.len(), address));
        }
        start += word.len();
    }
    None
}

fn is_mail_address(word: &str) -> bool {
    let Some((user, host)) = word.split_once('@') else { return false };
    let ok = |c: char| c.is_alphanumeric() || "._%+-".contains(c);
    !user.is_empty() && user.chars().all(ok) && host.contains('.') && !host.starts_with('.') && host.chars().all(ok)
}

/// Appends `text` under `parent`, with its addresses as links.
fn linked_text(tree: &mut Tree, parent: usize, text: &str) {
    let mut rest = text;
    let mut left = 500;
    while let Some((from, to, address)) = find_link(rest) {
        if from > 0 {
            tree.text(parent, &rest[..from]);
        }
        let a = tree.element(parent, name("a"), &[("href", &address)]);
        tree.text(a, &rest[from..to]);
        rest = &rest[to..];
        left -= 1;
        if left == 0 {
            break;
        }
    }
    if !rest.is_empty() {
        tree.text(parent, rest);
    }
}

/// Turns the addresses written out in a mail's text into links.
pub fn linkify(tree: &mut Tree) {
    let mut stack = vec![0];
    let mut found = Vec::new();
    while let Some(id) = stack.pop() {
        if matches!(tree.tag(id), Some("a" | "style" | "svg" | "title")) {
            continue;
        }
        match &tree.nodes[id].kind {
            Kind::Text(t) if find_link(t).is_some() => found.push(id),
            _ => stack.extend(&tree.nodes[id].children),
        }
    }
    for id in found {
        let parent = tree.nodes[id].parent;
        let after: Vec<usize> = {
            let siblings = &tree.nodes[parent].children;
            let at = siblings.iter().position(|&c| c == id).unwrap_or(0);
            siblings[at + 1..].to_vec()
        };
        let Kind::Text(text) = std::mem::replace(&mut tree.nodes[id].kind, Kind::Text(String::new())) else { continue };
        tree.detach(id);
        for &s in &after {
            tree.detach(s);
        }
        linked_text(tree, parent, &text);
        for s in after {
            tree.append(parent, s);
        }
    }
}

/// Whether a line is the header a mail program writes above what it quotes.
fn opens_history(line: &str, following: &str) -> bool {
    let line = line.trim();
    (line.starts_with("-----") && line.to_ascii_lowercase().contains("original message"))
        || (line.starts_with("From:") && following.contains("Sent:"))
        || (line.starts_with("On ") && line.ends_with("wrote:"))
}

/// Builds the tree of a plain text mail.
pub fn from_text(text: &str) -> Tree {
    let mut tree = Tree::new();
    let html = tree.element(0, name("html"), &[]);
    let body = tree.element(html, name("body"), &[]);
    let top = tree.element(body, name("div"), &[("class", "lm-text")]);
    let lines: Vec<&str> = text.lines().take(20_000).collect();
    let parsed: Vec<(usize, &str)> = lines
        .iter()
        .map(|line| {
            let mut rest = *line;
            let mut depth = 0;
            while let Some(after) = rest.strip_prefix('>') {
                rest = after.strip_prefix(' ').unwrap_or(after);
                depth += 1;
            }
            (depth.min(8), rest)
        })
        .collect();
    let fold_from = history_start(&parsed);
    let mut stack = vec![top];
    let mut chunk = String::new();
    for (i, &(depth, line)) in parsed.iter().enumerate() {
        if Some(i) == fold_from {
            flush(&mut tree, stack[stack.len() - 1], &mut chunk);
            let folded = tree.element(top, name("div"), &[(FOLD, "")]);
            stack = vec![folded];
        }
        let base = stack.len() - 1;
        if base != depth {
            flush(&mut tree, stack[base], &mut chunk);
            stack.truncate(depth + 1);
            while stack.len() <= depth {
                let quote = tree.element(stack[stack.len() - 1], name("blockquote"), &[]);
                stack.push(quote);
            }
        }
        chunk.push_str(line);
        chunk.push('\n');
    }
    flush(&mut tree, stack[stack.len() - 1], &mut chunk);
    tree
}

fn flush(tree: &mut Tree, parent: usize, chunk: &mut String) {
    // A block already ends its line.
    let text = chunk.strip_suffix('\n').unwrap_or(chunk);
    if !text.is_empty() {
        let block = tree.element(parent, name("div"), &[]);
        linked_text(tree, block, text);
    }
    chunk.clear();
}

/// The first line of the history at the end of a plain text mail, when there is something before it.
fn history_start(lines: &[(usize, &str)]) -> Option<usize> {
    let header = (0..lines.len()).find(|&i| {
        let (depth, line) = lines[i];
        let next: String = lines[i + 1..].iter().take(4).map(|l| l.1).collect::<Vec<_>>().join("\n");
        if depth != 0 || !opens_history(line, &next) {
            return false;
        }
        // "On ... wrote:" only opens history when nothing unquoted follows it.
        !line.starts_with("On ") || lines[i + 1..].iter().all(|&(d, l)| d > 0 || l.trim().is_empty())
    });
    let start = header.or_else(|| {
        let mut at = lines.len();
        while at > 0 && (lines[at - 1].0 > 0 || lines[at - 1].1.trim().is_empty()) {
            at -= 1;
        }
        lines[at..].iter().position(|l| l.0 > 0).map(|p| p + at)
    })?;
    lines[..start].iter().any(|l| !l.1.trim().is_empty()).then_some(start)
}

fn has_class(tree: &Tree, id: usize, class: &str) -> bool {
    tree.attr(id, "class").is_some_and(|c| c.split_whitespace().any(|c| c == class))
}

fn shows_nothing(tree: &Tree, id: usize) -> bool {
    tree.walk(id).into_iter().all(|i| match &tree.nodes[i].kind {
        Kind::Text(t) => is_html_space(t) || tree.tag(tree.nodes[i].parent) == Some("style"),
        _ => tree.tag(i) != Some("img"),
    })
}

/// Marks the quoted history at the end of an html mail.
pub fn fold(tree: &mut Tree) {
    let Some(body) = tree.find("body") else { return };
    let order = tree.walk(body);
    let start = order.iter().copied().skip(1).find_map(|id| {
        let tag = tree.tag(id)?;
        let outlook = matches!(tree.attr(id, "id"), Some("divRplyFwdMsg" | "appendonsend"))
            || (matches!(tag, "div" | "p") && {
                let text = tree.text_of(id, 400);
                let text = text.trim_start();
                text.starts_with("From:") && text.contains("Sent:") || text.starts_with("-----Original Message")
            });
        if outlook {
            return Some((id, true));
        }
        let quote =
            has_class(tree, id, "gmail_quote") || (tag == "blockquote" && tree.attr(id, "type") == Some("cite"));
        let forwarded = quote && tree.text_of(id, 100).trim_start().starts_with("---------- Forwarded");
        (quote && !forwarded).then_some((id, false))
    });
    let Some((start, takes_rest)) = start else { return };

    // Everything after the start, at every level up to the body.
    let mut after = Vec::new();
    let mut at = start;
    while at != body {
        let parent = tree.nodes[at].parent;
        let siblings = &tree.nodes[parent].children;
        let i = siblings.iter().position(|&c| c == at).unwrap_or(0);
        after.extend_from_slice(&siblings[i + 1..]);
        at = parent;
    }
    // A quote answered below is not history.
    if !takes_rest && !after.iter().all(|&id| shows_nothing(tree, id) || has_class(tree, id, "gmail_signature")) {
        return;
    }
    let mut folded = vec![start];
    folded.extend(after.into_iter().filter(|&id| tree.tag(id).is_some()));
    // The "On ... wrote:" line just above belongs to the quote.
    let siblings = &tree.nodes[tree.nodes[start].parent].children;
    let i = siblings.iter().position(|&c| c == start).unwrap_or(0);
    if let Some(&before) = siblings[..i].iter().rev().find(|&&c| !shows_nothing(tree, c))
        && tree.tag(before).is_some()
        && tree.text_of(before, 400).trim_end().ends_with("wrote:")
    {
        folded.push(before);
    }
    // Only fold when something is left to read.
    let mut stack = vec![body];
    let mut something = false;
    while let Some(id) = stack.pop() {
        if folded.contains(&id) {
            continue;
        }
        match &tree.nodes[id].kind {
            Kind::Text(t) => something |= !is_html_space(t),
            _ => something |= tree.tag(id) == Some("img"),
        }
        stack.extend(&tree.nodes[id].children);
    }
    if something {
        for id in folded {
            tree.set_attr(id, FOLD, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn folded_text(tree: &Tree) -> String {
        tree.walk(0).iter().filter(|&&i| tree.attr(i, FOLD).is_some()).map(|&i| tree.text_of(i, 999)).collect()
    }

    #[test]
    fn links_in_text() {
        assert_eq!(find_link("see www.example.com.").unwrap().2, "https://www.example.com");
        assert_eq!(find_link("(a@example.com)").unwrap().2, "mailto:a@example.com");
        assert_eq!(find_link("no @ here, v1.2"), None);
    }

    #[test]
    fn history_is_folded() {
        let tree = from_text("Sure.\n\nOn Monday Sam wrote:\n> lunch?\n");
        assert!(folded_text(&tree).contains("lunch"));
        assert!(!folded_text(&tree).contains("Sure"));
        let inline = from_text("> lunch?\nYes.\n");
        assert_eq!(folded_text(&inline), "");
        let folded = |html: &str| {
            let mut tree = parse(html);
            fold(&mut tree);
            folded_text(&tree)
        };
        let html = "<div>Yes</div><div>On Monday Sam wrote:</div><blockquote type=cite>lunch?</blockquote>";
        assert!(folded(html).starts_with("On Monday"));
        assert_eq!(folded("<blockquote type=cite>q</blockquote><div>answer</div>"), "");
    }

    #[test]
    fn designed_or_not() {
        assert!(!designed(&parse("<div dir=ltr><b>Hi</b> <a href=x>y</a></div>")));
        assert!(!designed(&parse("<body bgcolor=white><p style='color:red;mso-shading-background:x'>Hi</p>")));
        assert!(designed(&parse("<table><tr><td>x</td></tr></table>")));
        assert!(designed(&parse("<div style='background-color:#eee'>x</div>")));
    }
}
