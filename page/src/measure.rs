//! How well a page is laid out, in numbers. For tests, and for finding faults in
//! mail that nobody else has to read.

use blitz_dom::node::ImageData;
use blitz_dom::{BaseDocument, CopyStyleGetters, NodeId};

use crate::interact::{text_blocks, visible};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Measured {
    pub width: f32,
    pub height: f32,
    pub texts: usize,
    /// Text that begins or ends outside of the page.
    pub outside: usize,
    /// Pairs of texts that lie on each other.
    pub covered: usize,
    /// Text of several words squeezed into a column of about one word.
    pub slivers: usize,
    /// Pictures shown with other proportions than their own.
    pub stretched: usize,
    /// Pictures that are wider than the page.
    pub cut: usize,
    /// The size of the smallest letters of a longer text.
    pub smallest: f32,
    /// The highest part of the page without anything in it.
    pub gap: f32,
}

struct Text {
    id: NodeId,
    /// Left, top, right and bottom of the words themselves.
    at: [f32; 4],
}

pub fn measure(doc: &BaseDocument, (width, height): (f32, f32), scale: f32) -> Measured {
    let mut out = Measured { width, height, smallest: f32::MAX, ..Measured::default() };
    let mut texts: Vec<Text> = Vec::new();
    let mut filled: Vec<(f32, f32)> = Vec::new();
    for id in text_blocks(doc) {
        let Some((node, rect)) = doc.get_node(id).zip(doc.get_client_bounding_rect(id)) else { continue };
        let Some(inline) = node.element_data().and_then(|e| e.inline_layout_data.as_ref()) else { continue };
        let words = inline.text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
        if words == 0 || !visible(doc, id) {
            continue;
        }
        let layout = node.final_layout();
        let left = rect.x as f32 + layout.padding.left + layout.border.left;
        let top = rect.y as f32 + layout.padding.top + layout.border.top;
        let (mut l, mut r, mut lines) = (f32::MAX, f32::MIN, 0);
        for line in inline.layout.lines() {
            let m = line.metrics();
            if m.advance > 0.0 {
                l = l.min(left + m.offset / scale);
                r = r.max(left + (m.offset + m.advance) / scale - 4.0);
                lines += 1;
            }
            for run in line.runs() {
                if words >= 4 {
                    out.smallest = out.smallest.min(run.font_size() / scale);
                }
            }
        }
        if lines == 0 {
            continue;
        }
        let mut at = [l, top, r, top + inline.layout.height() / scale];
        let mut outer = Some(id);
        while let Some(node) = outer.and_then(|id| doc.get_node(id)) {
            outer = node.parent;
            let hides = node.primary_styles().is_some_and(|s| format!("{:?}", s.clone_overflow_x()) != "Visible");
            if hides && let Some(r) = doc.get_client_bounding_rect(node.id) {
                at = [
                    at[0].max(r.x as f32),
                    at[1].max(r.y as f32),
                    at[2].min((r.x + r.width) as f32),
                    at[3].min((r.y + r.height) as f32),
                ];
            }
        }
        if at[2] - at[0] < 1.0 || at[3] - at[1] < 3.0 {
            continue;
        }
        out.texts += 1;
        out.outside += usize::from(at[0] < -2.0 || at[2] > width + 2.0);
        let room = layout.content_box_width();
        out.slivers += usize::from(words >= 3 && lines >= 3 && room < 64.0);
        filled.push((at[1], at[3]));
        texts.push(Text { id, at });
    }
    for (i, a) in texts.iter().enumerate() {
        for b in &texts[i + 1..] {
            let wide = a.at[2].min(b.at[2]) - a.at[0].max(b.at[0]);
            let high = a.at[3].min(b.at[3]) - a.at[1].max(b.at[1]);
            let on = wide > 4.0 && high > 5.0 && !within(doc, a.id, b.id) && !within(doc, b.id, a.id);
            out.covered += usize::from(on);
        }
    }
    let mut stack = vec![doc.root_node().id];
    while let Some(id) = stack.pop() {
        let Some(node) = doc.get_node(id) else { continue };
        stack.extend(node.children.iter().copied());
        let Some(ImageData::Raster(picture)) = node.element_data().and_then(|e| e.image_data()) else { continue };
        let Some(rect) = doc.get_client_bounding_rect(id).filter(|_| visible(doc, id)) else { continue };
        let (w, h) = (rect.width as f32, rect.height as f32);
        if w < 2.0 || h < 2.0 {
            continue;
        }
        let own = picture.natural_width as f32 / picture.natural_height.max(1) as f32;
        let layout = node.final_layout();
        let shown = layout.content_box_width() / layout.content_box_height().max(1.0);
        out.stretched += usize::from((shown / own - 1.0).abs() > 0.15 && w.max(h) > 24.0);
        out.cut += usize::from(rect.x as f32 + w > width + 2.0 || (rect.x as f32) < -2.0);
        filled.push((rect.y as f32, rect.y as f32 + h));
    }
    filled.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut end = 0.0f32;
    for (top, bottom) in filled {
        out.gap = out.gap.max(top - end);
        end = end.max(bottom);
    }
    out
}

fn within(doc: &BaseDocument, inner: NodeId, outer: NodeId) -> bool {
    let mut at = Some(inner);
    while let Some(id) = at {
        if id == outer {
            return true;
        }
        at = doc.get_node(id).and_then(|n| n.parent);
    }
    false
}

/// How far to the right anything really reaches. What the engine keeps for that
/// doesn't always shrink again.
pub fn right_edge(doc: &BaseDocument, scale: f32) -> f32 {
    let mut most = 0.0f32;
    let mut stack: Vec<NodeId> = doc.try_root_element().map(|root| root.id).into_iter().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = doc.get_node(id) else { continue };
        stack.extend(node.children.iter().copied());
        if !node.is_element() {
            continue;
        }
        if let Some(rect) = doc.get_client_bounding_rect(id).filter(|r| r.width > 0.0 && r.height > 0.0) {
            most = most.max((rect.x + rect.width) as f32);
        }
    }
    for id in text_blocks(doc) {
        let Some((node, rect)) = doc.get_node(id).zip(doc.get_client_bounding_rect(id)) else { continue };
        let Some(inline) = node.element_data().and_then(|e| e.inline_layout_data.as_ref()) else { continue };
        let layout = node.final_layout();
        let left = rect.x as f32 + layout.padding.left + layout.border.left;
        for line in inline.layout.lines() {
            let m = line.metrics();
            if m.advance > 0.0 {
                most = most.max(left + (m.offset + m.advance) / scale - 4.0);
            }
        }
    }
    most
}

/// How many words are in something, counted up to `enough`.
pub fn words_in(doc: &BaseDocument, id: NodeId, enough: usize) -> usize {
    let (mut words, mut stack) = (0, vec![id]);
    while let Some(node) = stack.pop().and_then(|id| doc.get_node(id)) {
        if let blitz_dom::node::NodeData::Text(text) = &node.data {
            words += text.content.split_whitespace().take(enough).count();
            if words >= enough {
                break;
            }
        }
        stack.extend(node.children.iter().copied());
    }
    words
}
