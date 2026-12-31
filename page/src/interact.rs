//! What the reader does with a laid out page: pointing, selecting and reading it aloud.

use blitz_dom::node::NodeData;
use blitz_dom::{BaseDocument, CopyStyleGetters, Node, NodeId, local_name};
use style::values::specified::box_::{DisplayInside, DisplayOutside};

use crate::clean::is_safe_link;

/// Whether the element and all it is in are on show.
pub fn visible(doc: &BaseDocument, id: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(node) = at.and_then(|id| doc.get_node(id)) {
        if node.is_element() {
            let Some(styles) = node.primary_styles() else { return false };
            if styles.clone_display().is_none() || styles.get_effects().opacity == 0.0 {
                return false;
            }
        }
        at = node.parent;
    }
    doc.get_node(id)
        .and_then(Node::primary_styles)
        .is_none_or(|s| format!("{:?}", s.get_inherited_box().visibility) == "Visible")
}

fn up<T>(doc: &BaseDocument, from: NodeId, find: impl Fn(&Node) -> Option<T>) -> Option<T> {
    let mut at = Some(from);
    while let Some(node) = at.and_then(|id| doc.get_node(id)) {
        if let Some(found) = find(node) {
            return Some(found);
        }
        at = node.parent.or_else(|| node.layout_parent.get());
    }
    None
}

pub fn link_at(doc: &BaseDocument, x: f32, y: f32) -> Option<String> {
    let hit = doc.hit(x, y)?;
    up(doc, hit.node_id, |node| {
        let element = node.element_data()?;
        let href = element.attr(local_name!("href"))?.trim();
        is_safe_link(href).then(|| href.to_string())
    })
}

pub fn picture_at(doc: &BaseDocument, x: f32, y: f32) -> Option<String> {
    let hit = doc.hit(x, y)?;
    let element = doc.get_node(hit.node_id)?.element_data()?;
    if element.name.local != local_name!("img") {
        return None;
    }
    element.attr(local_name!("src")).map(str::to_string)
}

/// The elements that lay out lines of text, in document order.
pub fn text_blocks(doc: &BaseDocument) -> Vec<NodeId> {
    let mut out = Vec::new();
    let Some(root) = doc.try_root_element() else { return out };
    let mut stack = vec![root.id];
    while let Some(id) = stack.pop() {
        let Some(node) = doc.get_node(id) else { continue };
        if node.element_data().is_some_and(|e| e.inline_layout_data.as_ref().is_some_and(|l| !l.text.is_empty())) {
            out.push(id);
        }
        if let Some(children) = node.layout_children.borrow().as_ref() {
            stack.extend(children.iter().rev().copied());
        }
    }
    out
}

/// The text place at a point, or the nearest one.
fn place(doc: &BaseDocument, (x, y): (f32, f32)) -> Option<(NodeId, usize)> {
    if let Some(found) = doc.find_text_position(x, y) {
        return Some(found);
    }
    let (id, rect) = text_blocks(doc)
        .into_iter()
        .filter_map(|id| Some((id, doc.get_client_bounding_rect(id)?)))
        .min_by(|a, b| {
            let distance = |r: &blitz_dom::BoundingRect| {
                let dx = (r.x - f64::from(x)).max(f64::from(x) - r.x - r.width).max(0.0);
                let dy = (r.y - f64::from(y)).max(f64::from(y) - r.y - r.height).max(0.0);
                dy * 1000.0 + dx
            };
            distance(&a.1).total_cmp(&distance(&b.1))
        })?;
    let node = doc.get_node(id)?;
    let text_len = node.element_data()?.inline_layout_data.as_ref()?.text.len();
    let (local_x, local_y) = (x - rect.x as f32, y - rect.y as f32);
    if local_y < 0.0 {
        return Some((id, 0));
    }
    if local_y > rect.height as f32 {
        return Some((id, text_len));
    }
    node.text_offset_at_point(local_x.clamp(0.0, rect.width as f32), local_y).map(|o| (id, o))
}

pub fn select(doc: &mut BaseDocument, from: (f32, f32), to: (f32, f32)) {
    match (place(doc, from), place(doc, to)) {
        (Some(a), Some(b)) => doc.set_text_selection(a.0, a.1, b.0, b.1),
        _ => doc.clear_text_selection(),
    }
}

pub fn select_word(doc: &mut BaseDocument, (x, y): (f32, f32)) {
    let Some((id, offset)) = doc.find_text_position(x, y) else { return };
    let Some(layout) = doc.get_node(id).and_then(|n| n.element_data()).and_then(|e| e.inline_layout_data.as_ref())
    else {
        return;
    };
    let text = &layout.text;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let offset = (0..=offset.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    let start = text[..offset].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(offset, |(i, _)| i);
    let end = offset + text[offset..].chars().take_while(|c| word(*c)).map(char::len_utf8).sum::<usize>();
    doc.set_text_selection(id, start, id, end);
}

pub fn select_all(doc: &mut BaseDocument) {
    let blocks = text_blocks(doc);
    let (Some(&first), Some(&last)) = (blocks.first(), blocks.last()) else { return };
    let len = doc
        .get_node(last)
        .and_then(|n| n.element_data())
        .and_then(|e| e.inline_layout_data.as_ref())
        .map_or(0, |l| l.text.len());
    doc.set_text_selection(first, 0, last, len);
}

/// All text on show, a line for each block.
pub fn text(doc: &BaseDocument) -> String {
    let mut out = String::new();
    if let Some(root) = doc.try_root_element() {
        collect(doc, root.id, &mut out, 0);
    }
    out.trim().to_string()
}

fn newline(out: &mut String) {
    let end = out.trim_end_matches(' ').len();
    out.truncate(end);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn collect(doc: &BaseDocument, id: NodeId, out: &mut String, depth: usize) {
    let Some(node) = doc.get_node(id) else { return };
    match &node.data {
        NodeData::Text(text) => {
            let pre =
                node.parent.and_then(|p| doc.get_node(p)).and_then(Node::primary_styles).is_some_and(|s| {
                    format!("{:?}", s.get_inherited_text().white_space_collapse).starts_with("Preserve")
                });
            if pre {
                out.push_str(&text.content);
                return;
            }
            for c in text.content.chars() {
                if c.is_ascii_whitespace() {
                    if !out.is_empty() && !out.ends_with([' ', '\n']) {
                        out.push(' ');
                    }
                } else if !matches!(c, '\u{200b}'..='\u{200f}' | '\u{34f}' | '\u{ad}' | '\u{feff}') {
                    out.push(c);
                }
            }
        }
        NodeData::Element(element) => {
            let Some(styles) = node.primary_styles() else { return };
            let display = styles.clone_display();
            let name = &element.name.local;
            if display.is_none() || depth > 400 || *name == local_name!("style") || *name == local_name!("svg") {
                return;
            }
            if *name == local_name!("br") {
                out.push('\n');
            }
            if let Some(alt) = element.attr(local_name!("alt")).filter(|a| !a.is_empty()) {
                out.push_str(alt);
                out.push(' ');
            }
            let block =
                matches!(display.outside(), DisplayOutside::Block) || display.inside() == DisplayInside::TableRow;
            if block {
                newline(out);
            }
            for &child in &node.children {
                collect(doc, child, out, depth + 1);
            }
            if block {
                newline(out);
            } else if display.inside() == DisplayInside::TableCell {
                out.push(' ');
            }
        }
        _ => {}
    }
}
