//! What mails count on and the engine doesn't do by itself: room beside words
//! that ask for it, and lines between the rows of a table.

use blitz_dom::node::Attribute;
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

enum Work {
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
    let mut work = Vec::new();
    let mut stack: Vec<NodeId> = doc.try_root_element().map(|root| root.id).into_iter().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = doc.get_node(id) else { continue };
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
