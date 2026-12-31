//! What mails count on and the engine doesn't do by itself: room beside words
//! that ask for it, and lines between the rows of a table.

use blitz_dom::node::{Attribute, NodeData};
use blitz_dom::{BaseDocument, CopyStyleGetters, NodeId, local_name};
use style::color::ColorSpace;
use style::computed_values::border_collapse::T as BorderCollapse;
use style::properties::ComputedValues;
use style::values::computed::{BorderSideWidth, BorderStyle};
use style::values::specified::box_::{DisplayInside, DisplayOutside};

/// Longer text than this isn't a button, and has to go on over several lines.
const LONGEST_BUTTON: usize = 60;

/// Whether the page is one that browsers show by their oldest rules, in which a
/// table doesn't take over how the text around it is aligned.
pub fn is_old(html: &str) -> bool {
    let start: String = html.chars().take(600).collect::<String>().to_ascii_lowercase();
    let Some(at) = start.find("<!doctype") else { return true };
    let doctype = start[at..].split('>').next().unwrap_or_default();
    let names_rules = doctype.contains("http");
    doctype.contains("html 3")
        || doctype.contains("html 2")
        || doctype.contains("dtd html 4.0 ")
        || ((doctype.contains("html 4.01 transitional") || doctype.contains("html 4.01 frameset")) && !names_rules)
}

/// The fonts that have signs in colour, on every system.
const COLOURED: &str = "font-family:'Noto Color Emoji','Segoe UI Emoji','Apple Color Emoji'";
/// More of them than this in one mail keep the font of their text.
const MOST_SIGNS: usize = 300;

enum Work {
    /// Text with signs in it that are shown in colour: the parts, and whether each is one.
    Signs(Vec<(bool, String)>),
    /// Room before and after what is inside.
    Gaps(f32, f32),
    /// Its colour and its room make it a button, so it is shown as one box.
    Box,
    /// A table shown as a plain block would lose its rows.
    Table,
    /// The cells of a row draw its lines: which side, and how.
    Lines(Vec<(&'static str, String)>),
}

/// Says whether anything was changed. The page has to be laid out before and
/// after that.
pub fn mend(doc: &mut BaseDocument) -> bool {
    let (mut work, mut signs) = (Vec::new(), 0);
    let mut stack: Vec<NodeId> = doc.try_root_element().map(|root| root.id).into_iter().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = doc.get_node(id) else { continue };
        if let NodeData::Text(text) = &node.data {
            if signs < MOST_SIGNS
                && let Some(parts) = parts_of(&text.content)
            {
                signs += parts.iter().filter(|(sign, _)| *sign).count();
                work.push((id, Work::Signs(parts)));
            }
            continue;
        }
        stack.extend(node.children.iter().copied());
        let (Some(element), Some(style)) = (node.element_data(), node.primary_styles()) else { continue };
        let display = style.clone_display();
        if display.inside() == DisplayInside::TableRow {
            if style.clone_border_collapse() == BorderCollapse::Collapse {
                let lines = lines_of(&style);
                if !lines.is_empty() {
                    work.push((id, Work::Lines(lines)));
                }
            }
            continue;
        }
        if element.name.local == local_name!("table") && display.inside() == DisplayInside::Flow {
            work.push((id, Work::Table));
            continue;
        }
        let in_line = display.outside() == DisplayOutside::Inline && display.inside() == DisplayInside::Flow;
        let alone = [local_name!("img"), local_name!("br"), local_name!("svg")].contains(&element.name.local);
        if !in_line || alone || node.children.is_empty() {
            continue;
        }
        let border = style.get_border();
        // A width stays there even when no line is drawn.
        let edge = |width: &BorderSideWidth, line: BorderStyle| {
            if line.none_or_hidden() { 0.0 } else { width.0.to_f32_px() }
        };
        let left_edge = edge(&border.border_left_width, border.border_left_style);
        let right_edge = edge(&border.border_right_width, border.border_right_style);
        let pad = |p: &style::values::computed::NonNegativeLengthPercentage| p.0.to_length().map_or(0.0, |l| l.px());
        let padding = style.get_padding();
        let (left, right) = (pad(&padding.padding_left), pad(&padding.padding_right));
        let above = pad(&padding.padding_top) + pad(&padding.padding_bottom);
        let edges = left_edge + edge(&border.border_top_width, border.border_top_style);
        let filled = alpha(&style) > 0.0 || edges > 0.0;
        if filled && left + right + above > 4.0 && is_short(doc, id) {
            work.push((id, Work::Box));
            continue;
        }
        let margin = |m: &style::values::computed::Margin| match m {
            style::values::generics::length::GenericMargin::LengthPercentage(l) => {
                l.to_length().map_or(0.0, |l| l.px())
            }
            _ => 0.0,
        };
        let margins = style.get_margin();
        let before = left + left_edge + margin(&margins.margin_left);
        let after = right + right_edge + margin(&margins.margin_right);
        if before > 0.5 || after > 0.5 {
            work.push((id, Work::Gaps(before, after)));
        }
    }
    if work.is_empty() {
        return false;
    }
    let cells: Vec<(NodeId, &'static str, String)> = work
        .iter()
        .filter_map(|(row, work)| if let Work::Lines(lines) = work { Some((*row, lines)) } else { None })
        .flat_map(|(row, lines)| {
            let children = doc.get_node(row).map(|n| n.children.clone()).unwrap_or_default();
            let mut out = Vec::new();
            for cell in children {
                let Some(style) = doc.get_node(cell).filter(|n| n.is_element()).and_then(|n| n.primary_styles()) else {
                    continue;
                };
                let own = lines_of(&style);
                for (side, line) in lines {
                    if !own.iter().any(|(s, _)| s == side) {
                        out.push((cell, *side, line.clone()));
                    }
                }
            }
            out
        })
        .collect();
    let own_style: std::collections::HashMap<NodeId, String> = work
        .iter()
        .filter(|(_, work)| matches!(work, Work::Table))
        .filter_map(|(id, _)| Some((*id, doc.get_node(*id)?.attr(local_name!("style"))?.to_string())))
        .collect();
    let mut mutator = doc.mutate();
    for (id, work) in work {
        match work {
            Work::Lines(_) => {}
            Work::Signs(parts) => {
                let nodes: Vec<NodeId> = parts
                    .iter()
                    .map(|(sign, text)| {
                        let text = mutator.create_text_node(text);
                        if !sign {
                            return text;
                        }
                        // A name of its own, so that no rule of the mail is about it.
                        let style = blitz_dom::QualName::new(None, blitz_dom::ns!(), local_name!("style"));
                        let name = blitz_dom::QualName::new(None, blitz_dom::ns!(html), crate::parse::name("x-sign"));
                        let look = Attribute { name: style, value: COLOURED.to_string() };
                        let sign = mutator.create_element(name, vec![look]);
                        mutator.append_children(sign, &[text]);
                        sign
                    })
                    .collect();
                mutator.replace_node_with(id, &nodes);
            }
            Work::Box => mutator.set_style_property(id, "display", "inline-block"),
            // Stronger than the rule that made it a block.
            Work::Table => {
                let style = blitz_dom::QualName::new(None, blitz_dom::ns!(), local_name!("style"));
                let own = own_style.get(&id).cloned().unwrap_or_default();
                mutator.set_attribute(id, style, &format!("{own};display:table!important"));
            }
            Work::Gaps(before, after) => {
                let mut gap = |width: f32| {
                    let look = format!("display:inline-block;width:{width}px;height:1px;font-size:1px;line-height:1px");
                    let name = crate::parse::name("span");
                    let style = blitz_dom::QualName::new(None, blitz_dom::ns!(), local_name!("style"));
                    let attributes = vec![Attribute { name: style, value: look }];
                    mutator.create_element(blitz_dom::QualName::new(None, blitz_dom::ns!(html), name), attributes)
                };
                let (first, last) = ((before > 0.5).then(|| gap(before)), (after > 0.5).then(|| gap(after)));
                if let Some(first) = first {
                    mutator.prepend_nodes(id, &[first]);
                }
                if let Some(last) = last {
                    mutator.append_children(id, &[last]);
                }
            }
        }
    }
    for (cell, side, line) in cells {
        mutator.set_style_property(cell, side, &line);
    }
    true
}

/// Whether a letter is a sign that is shown in colour unless it is asked not to be.
fn is_sign(c: char) -> bool {
    matches!(c,
        '\u{1f000}'..='\u{1f0ff}' | '\u{1f18e}' | '\u{1f191}'..='\u{1f19a}' | '\u{1f1e6}'..='\u{1f1ff}'
        | '\u{1f201}'..='\u{1f251}' | '\u{1f300}'..='\u{1f6ff}' | '\u{1f7e0}'..='\u{1f7eb}'
        | '\u{1f90c}'..='\u{1f9ff}' | '\u{1fa70}'..='\u{1faff}'
        | '\u{231a}' | '\u{231b}' | '\u{23e9}'..='\u{23ec}' | '\u{23f0}' | '\u{23f3}' | '\u{25fd}' | '\u{25fe}'
        | '\u{2614}' | '\u{2615}' | '\u{2648}'..='\u{2653}' | '\u{267f}' | '\u{2693}' | '\u{26a1}' | '\u{26aa}'
        | '\u{26ab}' | '\u{26bd}' | '\u{26be}' | '\u{26c4}' | '\u{26c5}' | '\u{26ce}' | '\u{26d4}' | '\u{26ea}'
        | '\u{26f2}' | '\u{26f3}' | '\u{26f5}' | '\u{26fa}' | '\u{26fd}' | '\u{2705}' | '\u{270a}' | '\u{270b}'
        | '\u{2728}' | '\u{274c}' | '\u{274e}' | '\u{2753}'..='\u{2755}' | '\u{2757}' | '\u{2795}'..='\u{2797}'
        | '\u{27b0}' | '\u{27bf}' | '\u{2b1b}' | '\u{2b1c}' | '\u{2b50}' | '\u{2b55}')
}

/// Text taken apart into signs in colour and the rest, if there are any.
fn parts_of(text: &str) -> Option<Vec<(bool, String)>> {
    let mut parts: Vec<(bool, String)> = Vec::new();
    let mut letters = text.chars().peekable();
    let mut joined = false;
    while let Some(c) = letters.next() {
        let next = letters.peek().copied();
        let goes_on = matches!(c, '\u{fe0f}' | '\u{200d}' | '\u{20e3}' | '\u{e0020}'..='\u{e007f}');
        let after_sign = parts.last().is_some_and(|(sign, _)| *sign);
        let sign = (after_sign && (goes_on || joined))
            || (next == Some('\u{fe0f}') && !c.is_whitespace())
            || (is_sign(c) && next != Some('\u{fe0e}'));
        joined = sign && c == '\u{200d}';
        match parts.last_mut() {
            Some((last, part)) if *last == sign => part.push(c),
            _ => parts.push((sign, c.into())),
        }
    }
    parts.iter().any(|(sign, _)| *sign).then_some(parts)
}

fn alpha(style: &ComputedValues) -> f32 {
    style.get_background().background_color.resolve_to_absolute(&style.clone_color()).alpha
}

fn is_short(doc: &BaseDocument, id: NodeId) -> bool {
    let (mut left, mut stack) = (LONGEST_BUTTON, vec![id]);
    while let Some(id) = stack.pop() {
        let Some(node) = doc.get_node(id) else { continue };
        if node.element_data().is_some_and(|e| e.name.local == local_name!("br")) {
            return false;
        }
        if let blitz_dom::node::NodeData::Text(text) = &node.data {
            match left.checked_sub(text.content.trim().chars().count()) {
                Some(rest) => left = rest,
                None => return false,
            }
        }
        stack.extend(node.children.iter().copied());
    }
    left < LONGEST_BUTTON
}

/// The lines above and below something, as CSS.
fn lines_of(style: &ComputedValues) -> Vec<(&'static str, String)> {
    let border = style.get_border();
    let colour = |c: &style::values::computed::Color| {
        let c = c.resolve_to_absolute(&style.clone_color()).to_color_space(ColorSpace::Srgb);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("rgba({},{},{},{})", byte(c.components.0), byte(c.components.1), byte(c.components.2), c.alpha)
    };
    let sides = [
        ("border-top", border.border_top_width.0.to_f32_px(), border.border_top_style, &border.border_top_color),
        (
            "border-bottom",
            border.border_bottom_width.0.to_f32_px(),
            border.border_bottom_style,
            &border.border_bottom_color,
        ),
    ];
    sides
        .into_iter()
        .filter(|(_, width, look, _)| *width > 0.0 && !look.none_or_hidden())
        .map(|(side, width, _, c)| (side, format!("{width}px solid {}", colour(c))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_are_told_from_letters() {
        assert_eq!(parts_of("Hello 12 \u{2713} \u{2605}"), None);
        let parts = parts_of("Hi \u{1f44d}\u{1f3fd} ok \u{2764}\u{fe0f}!").unwrap();
        let signs: Vec<&str> = parts.iter().filter(|(sign, _)| *sign).map(|(_, part)| part.as_str()).collect();
        assert_eq!(signs, ["\u{1f44d}\u{1f3fd}", "\u{2764}\u{fe0f}"]);
        assert_eq!(
            parts.iter().map(|(_, part)| part.as_str()).collect::<String>(),
            "Hi \u{1f44d}\u{1f3fd} ok \u{2764}\u{fe0f}!"
        );
        let family = "\u{1f468}\u{200d}\u{2764}\u{fe0f}\u{200d}\u{1f468}";
        assert_eq!(parts_of(family), Some(vec![(true, family.to_string())]));
        assert_eq!(parts_of("\u{2705}\u{fe0e} done"), None);
    }
}
