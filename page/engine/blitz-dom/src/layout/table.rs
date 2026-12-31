use blitz_traits::node_id::NodeId;
use std::{range, sync::Arc};
use style::logical_geometry::WritingMode;
use style::properties::ComputedValues;
use stylo_taffy::CopyStyleGetters;

use atomic_refcell::AtomicRefCell;
use markup5ever::local_name;
use style::properties::style_structs::Border;
use style::servo_arc::Arc as ServoArc;
use style::typed_om::NumericBaseType;
use style::values::computed::calc::CalcPercentageLeaf;
use style::values::computed::length_percentage::{
    CalcLengthPercentage, CalcNode, ComputedLeaf, Unpacked as UnpackedLengthPercentage,
};
use style::values::computed::{Length, LengthPercentage};
use style::values::generics::Optional;
use style::values::specified::box_::{DisplayInside, DisplayOutside};
use style::{
    Atom, computed_values::border_collapse::T as BorderCollapse,
    computed_values::table_layout::T as TableLayout, values::computed::BorderStyle,
};
use style_traits::values::specified::AllowedNumericType;
use taffy::{
    CalcHandle, DetailedGridInfo, LayoutPartialTree as _, ResolveOrZero, TrackSizingFunction,
    style_helpers,
};

use crate::BaseDocument;
use crate::layout::LayoutPassState;

use super::damage::{CONSTRUCT_BOX, CONSTRUCT_DESCENDENT, CONSTRUCT_FC};
use super::resolve_calc_value;

pub struct TableTreeWrapper<'a, 'doc> {
    pub(crate) doc: &'a mut LayoutPassState<'doc>,
    pub(crate) ctx: Arc<TableContext>,
}

// Deliberately not `Clone`: `style` may hold raw pointers into `calc_values`.
#[derive(Debug)]
pub struct TableContext {
    pub style: taffy::Style<Atom>,
    pub cells: Vec<TableCell>,
    /// Absolutely positioned descendants of the table's row groups and rows (and of the
    /// table itself). They take no part in the table grid.
    pub oof_children: Vec<(NodeId, taffy::Position)>,
    pub rows: Vec<TableRow>,
    pub columns: Vec<TableColumn>,
    pub computed_grid_info: AtomicRefCell<Option<DetailedGridInfo<Atom>>>,
    pub border_style: Option<ServoArc<Border>>,
    pub border_collapse: BorderCollapse,
    /// Backing storage for `calc()` track sizes synthesised by the table layout code.
    /// Taffy stores calc values as raw pointers, so these must outlive the `style`.
    #[allow(dead_code)]
    calc_values: Vec<LengthPercentage>,
}

// #[derive(Debug, Clone, Eq, PartialEq)]
// pub enum TableItemKind {
//     Row,
//     Cell,
// }

#[derive(Debug, Clone)]
pub struct TableCell {
    // kind: TableItemKind,
    pub node_id: NodeId,
    /// Index (into `TableContext::rows`) of the row the cell originates in
    pub row: u16,
    /// Index of the column the cell originates in
    pub column: u16,
    style: taffy::Style<Atom>,
}

/// Local copy: what the cells of one column ask for, over all rows.
#[derive(Debug, Default, Clone, Copy)]
struct Asked {
    /// The widest length, and the largest share of the whole.
    length: f32,
    percent: f32,
    /// The widest box made `display: block`. Its anonymous cell asks for nothing itself.
    block: f32,
    /// A cell that leaves its width open.
    free: bool,
}

/// Tracks the current column position while walking the table's cells, so that
/// cells are assigned the same columns Taffy's dense auto-placement will give them
/// (skipping columns still occupied by rowspan cells from earlier rows).
#[derive(Debug, Default)]
struct ColumnCursor {
    /// The column the next cell in the current row will be placed in
    col: u16,
    /// The total number of columns seen so far
    num_columns: u16,
    /// For each column, the number of further rows it is occupied by a rowspan cell
    rowspans: Vec<u16>,
    /// Local copy: a cell made `display: block` that has real cells beside it. Browsers wrap
    /// each run of such boxes in one anonymous cell, so a single one stays where it is.
    lone_block: Option<NodeId>,
    /// Local copy: what the cells of each column of an automatic table ask for. Columns that
    /// only spanning cells reach stay out of it.
    asked: Vec<Option<Asked>>,
}

impl ColumnCursor {
    fn start_row(&mut self) {
        self.col = 0;
        for remaining in self.rowspans.iter_mut() {
            *remaining = remaining.saturating_sub(1);
        }
    }

    /// Advance past occupied columns, returning the column of the next cell
    fn next_free(&mut self) -> u16 {
        while self.rowspans.get(self.col as usize).is_some_and(|r| *r > 0) && self.col < Self::MOST {
            self.col += 1;
        }
        self.col = self.col.min(Self::MOST);
        self.col
    }

    /// Columns beyond this are laid over the last one, so numbers stay small.
    const MOST: u16 = 2_000;

    fn place(&mut self, colspan: u16, rowspan: u16) {
        self.col = self.col.min(Self::MOST);
        let end = self.col + colspan.clamp(1, 1_000);
        let rowspan = rowspan.max(1);
        if self.rowspans.len() < end as usize {
            self.rowspans.resize(end as usize, 0);
        }
        for remaining in &mut self.rowspans[self.col as usize..end as usize] {
            *remaining = rowspan - 1;
        }
        self.col = end;
        self.num_columns = self.num_columns.max(end);
    }
}

#[derive(Debug, Clone)]
pub struct TableColumn {
    pub node_id: NodeId,
    /// The column group (if any) that contains the column
    pub group: Option<NodeId>,
}

#[derive(Debug, Clone)]
pub struct TableRow {
    // kind: TableItemKind,
    pub node_id: NodeId,
    /// The row group (if any) that contains the row
    pub group: Option<NodeId>,
    /// The row's specified `height`, if it is a length
    pub height: Option<f32>,
    /// Whether the row or any cell originating in it (and spanning only this row) has a
    /// specified length `height`. Such rows do not receive excess table height when there
    /// are unconstrained rows to receive it instead.
    pub is_constrained: bool,
}

/// The used width of one border side: border widths are not adjusted for
/// border-style in computed styles, so a border with `none`/`hidden` style
/// must be treated as zero-width.
/// The writing mode the table's grid runs in (the table's own)
#[cfg_attr(not(feature = "writing-mode"), allow(unused_variables))]
fn table_wm(doc: &BaseDocument, table_root_node_id: NodeId) -> WritingMode {
    #[cfg(feature = "writing-mode")]
    {
        if doc.try_root_element().map(|root| root.id) == Some(table_root_node_id) {
            doc.root_layout_wm(table_root_node_id)
        } else {
            doc.nodes[table_root_node_id].writing_mode()
        }
    }
    #[cfg(not(feature = "writing-mode"))]
    {
        WritingMode::empty()
    }
}

/// Convert a table part's style into the table's writing mode
fn table_taffy_style(style: &ComputedValues, table_wm: WritingMode) -> taffy::Style<Atom> {
    stylo_taffy::to_taffy_style_in(style, table_wm)
}

fn side_width(width: app_units::Au, style: BorderStyle) -> f32 {
    if style.none_or_hidden() {
        0.0
    } else {
        width.to_f32_px()
    }
}

/// Build a `calc(<percent> + <length>)` track sizing function. The calc value is
/// boxed and stored in `calc_values` so that the raw pointer Taffy holds stays valid.
fn percent_plus_length(
    calc_values: &mut Vec<LengthPercentage>,
    percent: f32,
    length: f32,
) -> TrackSizingFunction {
    let node = CalcNode::Sum(
        vec![
            CalcNode::Leaf(ComputedLeaf::Percentage(CalcPercentageLeaf::new(
                percent,
                Optional::Some(NumericBaseType::Length),
            ))),
            CalcNode::Leaf(ComputedLeaf::Length(Length::new(length))),
        ]
        .into(),
    );
    let value = LengthPercentage::new_calc(node, AllowedNumericType::NonNegative);
    let dim = match value.unpack() {
        UnpackedLengthPercentage::Calc(calc) => {
            let ptr = calc as *const CalcLengthPercentage as *const ();
            // SAFETY: the pointer targets the heap allocation owned by `value`, which
            // is kept alive by `calc_values` for as long as the TableContext exists.
            unsafe {
                taffy::Dimension::from_raw(taffy::CompactLength::calc(CalcHandle::from_ptr(ptr)))
            }
        }
        UnpackedLengthPercentage::Length(len) => style_helpers::length(len.px()),
        UnpackedLengthPercentage::Percentage(p) => style_helpers::percent(p.0),
    };
    calc_values.push(value);
    dim.into()
}

pub(crate) fn build_table_context(
    doc: &mut BaseDocument,
    table_root_node_id: NodeId,
) -> (TableContext, Vec<NodeId>) {
    let mut cells: Vec<TableCell> = Vec::new();
    let mut oof_children: Vec<(NodeId, taffy::Position)> = Vec::new();
    let mut rows: Vec<TableRow> = Vec::new();
    let mut row = 0u16;
    let mut cursor = ColumnCursor::default();

    let wm = table_wm(doc, table_root_node_id);
    let root_node = &mut doc.nodes[table_root_node_id];

    let children = std::mem::take(&mut root_node.children);

    let Some(stylo_styles) = root_node.primary_styles() else {
        panic!("Ignoring table because it has no styles");
    };

    let mut style = table_taffy_style(&stylo_styles, wm);
    style.item_is_table = true;
    // Use `dense` row-flow so that each cell scans the row from its
    // leftmost column for the first free track. Without `dense`,
    // `place_definite_secondary_axis_item` keeps a per-item secondary
    // cursor across rows, which means cells in later rows do not
    // backfill columns freed up by rowspan cells from earlier rows.
    style.grid_auto_flow = taffy::GridAutoFlow::RowDense;
    style.grid_auto_columns = Vec::new();
    style.grid_auto_rows = Vec::new();

    // The fixed table layout algorithm only applies when the table has a non-auto width
    let is_fixed = match stylo_styles.clone_table_layout() {
        TableLayout::Fixed => !style.size.width.is_auto(),
        TableLayout::Auto => false,
    };

    let border_collapse = stylo_styles.clone_border_collapse();
    let border_spacing = stylo_styles.clone_border_spacing().0;

    drop(stylo_styles);

    let mut columns: Vec<TableColumn> = Vec::new();
    let mut column_sizes: Vec<taffy::TrackSizingFunction> = Vec::new();
    for child_id in children.iter().copied() {
        collect_columns(doc, child_id, wm, &mut columns, &mut column_sizes);
    }
    // Percentage column widths only take effect in the fixed table layout algorithm
    if !is_fixed {
        for column in column_sizes.iter_mut() {
            if column.max.into_raw().tag() == taffy::CompactLength::PERCENT_TAG {
                *column = style_helpers::auto();
            }
        }
    }
    let mut first_cell_border: Option<ServoArc<Border>> = None;
    // Percentage widths set on first-row cells: (column index, percentage, padding + border)
    let mut percent_columns: Vec<(u16, f32, f32)> = Vec::new();
    let mut calc_values: Vec<LengthPercentage> = Vec::new();
    // Header row groups are laid out before other rows, and footer row groups after
    let row_group_order = |doc: &BaseDocument, child_id: NodeId| -> u8 {
        let display = doc.nodes[child_id]
            .primary_styles()
            .map(|s| s.clone_display());
        match display.map(|d| d.inside()) {
            Some(DisplayInside::TableHeaderGroup) => 0,
            Some(DisplayInside::TableFooterGroup) => 2,
            _ => 1,
        }
    };
    for order in 0..3 {
        for child_id in children.iter().copied() {
            if row_group_order(doc, child_id) != order {
                continue;
            }
            collect_table_cells(
                doc,
                child_id,
                wm,
                is_fixed,
                border_collapse,
                &mut row,
                &mut cursor,
                &mut cells,
                &mut oof_children,
                &mut rows,
                &mut column_sizes,
                &mut first_cell_border,
                &mut percent_columns,
            );
        }
    }
    let remaining_column = if is_fixed {
        style_helpers::minmax(style_helpers::length(0.0), style_helpers::fr(1.0))
    } else {
        style_helpers::auto()
    };
    // Trailing `<col>` columns which contain no cells and have no definite width
    // (i.e. would be zero-width) are dropped, so they don't add border-spacing.
    while column_sizes.len() > cursor.num_columns as usize
        && column_sizes
            .last()
            .is_some_and(|c| c.min.into_raw().tag() == taffy::CompactLength::AUTO_TAG)
    {
        column_sizes.pop();
        columns.pop();
    }
    let num_columns = cursor.num_columns.max(column_sizes.len() as u16);
    column_sizes.resize(num_columns as usize, remaining_column);
    if is_fixed {
        // In the fixed table layout algorithm, percentage column widths resolve against
        // the table's content width minus the horizontal border-spacing between columns,
        // whereas Taffy resolves percentage tracks against the container's inner width
        // (from which only the outer border-spacing has been removed via padding). Fold
        // the inner border-spacing into the percentage using `calc(N% - N * spacing)`.
        let spacing_x = match border_collapse {
            BorderCollapse::Separate => border_spacing.width.px(),
            BorderCollapse::Collapse => 0.0,
        };
        let inner_spacing = spacing_x * num_columns.saturating_sub(1) as f32;
        let mut percent_track = |percent: f32, extra: f32| -> TrackSizingFunction {
            let extra = extra - percent * inner_spacing;
            if extra == 0.0 {
                style_helpers::percent(percent)
            } else {
                percent_plus_length(&mut calc_values, percent, extra)
            }
        };

        for column in column_sizes.iter_mut() {
            if column.max.is_auto() {
                *column = remaining_column;
            } else if column.max.into_raw().tag() == taffy::CompactLength::PERCENT_TAG {
                *column = percent_track(column.max.into_raw().value(), 0.0);
            }
        }

        // Percentage widths on cells apply to the cell's content box, so the
        // cell's horizontal padding and border must be added to the column width.
        // Local copy: beside columns with a length, shares of the whole take what is left.
        let lengths = column_sizes.iter().any(|c| c.max.into_raw().tag() == taffy::CompactLength::LENGTH_TAG);
        let crowded = lengths && percent_columns.iter().map(|c| c.1).sum::<f32>() > 0.98;
        for (col_idx, percent, extra) in percent_columns {
            if let Some(column) = column_sizes.get_mut(col_idx as usize) {
                if crowded {
                    *column = style_helpers::minmax(style_helpers::length(0.0), style_helpers::fr(percent * 100.0));
                    continue;
                }
                *column = percent_track(percent, extra);
            }
        }
    }

    // Local copy: what the cells of all rows ask for, shared out as browsers do. Upstream looks
    // at the first row only and never widens a column that has a length.
    else {
        let own = |i: usize| cursor.asked.get(i).copied().flatten();
        let some_own = cursor.asked.iter().any(Option::is_some);
        // A `<col>` counts like the cells below it.
        let all: Vec<Option<Asked>> = column_sizes
            .iter()
            .enumerate()
            .map(|(i, column)| {
                let from_col = column.max.into_raw().tag() == taffy::CompactLength::LENGTH_TAG;
                let mut asked = match own(i) {
                    Some(asked) => asked,
                    None if some_own && !from_col => return None,
                    None => Asked { free: true, ..Asked::default() },
                };
                if from_col {
                    asked.length = asked.length.max(column.max.into_raw().value());
                }
                Some(asked)
            })
            .collect();
        let share: f32 = all.iter().flatten().map(|a| a.percent).sum();
        let named = |a: &Asked| a.length > 0.0 || a.percent > 0.0;
        let any_free = all.iter().flatten().any(|a| a.free && !named(a));
        // Boxes that hold two neighbours apart take what nobody else does.
        let spare: f32 = all.iter().flatten().filter(|a| !named(a) && !a.free).map(|a| a.block).sum();
        // A single column of 100% only takes the room when what is in it would, too.
        let several = all.iter().flatten().count() > 1
            || cells.iter().any(|cell| holds_full_table(doc, cell.node_id, 4));
        // A share of the whole makes the table as wide as there is room.
        let asks_for_all = |cell: &TableCell| {
            let own = doc.nodes[cell.node_id].primary_styles().map(|s| stylo_taffy::convert::dimension(s.get_width()));
            own.is_none_or(|w| w.tag() != taffy::CompactLength::LENGTH_TAG) && takes_all_room(doc, cell.node_id, &mut 400)
        };
        if style.size.width.is_auto() && ((several && share > 0.98) || cells.iter().take(50).any(asks_for_all)) {
            style.size.width = style_helpers::percent(1.0);
        }
        let given = !style.size.width.is_auto();
        let least: Vec<f32> = (0..all.len())
            .map(|i| {
                let own = cells.iter().filter(|cell| usize::from(cell.column) == i).take(50);
                // A cell with a width answers with that, however wide what is in it is.
                own.flat_map(|cell| doc.nodes[cell.node_id].children.iter())
                    .map(|id| least_width(doc, *id, 12))
                    .fold(0.0, f32::max)
            })
            .collect();
        for (i, column) in column_sizes.iter_mut().enumerate() {
            let min = style_helpers::min_content();
            *column = match all[i] {
                None => style_helpers::minmax(min, style_helpers::length(0.0)),
                Some(a) if a.percent > 0.0 => {
                    if any_free {
                        style_helpers::minmax(min, style_helpers::percent(a.percent))
                    } else if given {
                        style_helpers::minmax(min, style_helpers::fr(a.percent * 100.0))
                    } else {
                        style_helpers::minmax(min, style_helpers::auto())
                    }
                }
                Some(a) if a.length > 0.0 => {
                    let length = a.length.max(least[i]);
                    if given && !any_free && share == 0.0 && spare == 0.0 {
                        style_helpers::minmax(min, style_helpers::fr(length))
                    } else {
                        style_helpers::minmax(min, style_helpers::length(length))
                    }
                }
                Some(a) if a.free => style_helpers::minmax(min, style_helpers::auto()),
                Some(a) if given && !any_free && share == 0.0 && a.block > 0.0 => {
                    style_helpers::minmax(style_helpers::length(a.block), style_helpers::fr(a.block))
                }
                Some(a) => style_helpers::minmax(min, style_helpers::length(a.block)),
            };
        }
    }

    style.grid_template_columns = column_sizes.into_iter().map(|dim| dim.into()).collect();
    // A row's `height` is a minimum: the row grows to fit the content of its cells.
    // Excess table height is distributed to unconstrained rows (via the stretching of
    // `auto` tracks) if there are any, and to all rows otherwise. So constrained rows
    // use a `max-content` (rather than `auto`) maximum when there are unconstrained rows.
    let has_unconstrained_rows = rows.iter().any(|row| !row.is_constrained);
    style.grid_template_rows = rows
        .iter()
        .map(|row| {
            let min = match row.height {
                Some(height) => style_helpers::length(height),
                None => style_helpers::auto(),
            };
            let max = if row.is_constrained && has_unconstrained_rows {
                style_helpers::max_content()
            } else {
                style_helpers::auto()
            };
            style_helpers::minmax(min, max)
        })
        .collect();

    style.gap = match border_collapse {
        BorderCollapse::Separate => {
            // In the separated borders model, `border-spacing` also applies between
            // the table border and the outermost cells, in addition to between cells.
            let spacing_x = border_spacing.width.px();
            let spacing_y = border_spacing.height.px();
            let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
            style.padding = taffy::Rect {
                left: style_helpers::length(padding.left + spacing_x),
                right: style_helpers::length(padding.right + spacing_x),
                top: style_helpers::length(padding.top + spacing_y),
                bottom: style_helpers::length(padding.bottom + spacing_y),
            };
            taffy::Size {
                width: style_helpers::length(spacing_x),
                height: style_helpers::length(spacing_y),
            }
        }
        // Local copy: each cell keeps its own borders (mails mostly rule rows apart with
        // `border-bottom`), and a line two neighbours would both draw is drawn once.
        BorderCollapse::Collapse => taffy::Size::ZERO.map(style_helpers::length),
    };

    if border_collapse == BorderCollapse::Collapse {
        merge_borders(&mut cells);
        first_cell_border = None;
    }

    let layout_children = cells
        .iter()
        .map(|cell| cell.node_id)
        .chain(oof_children.iter().map(|(node_id, _)| *node_id))
        .collect();
    let root_node = &mut doc.nodes[table_root_node_id];
    root_node.children = children;

    (
        TableContext {
            style,
            cells,
            oof_children,
            rows,
            columns,
            computed_grid_info: AtomicRefCell::new(None),
            border_collapse,
            border_style: first_cell_border,
            calc_values,
        },
        layout_children,
    )
}

/// Takes away the left or top border of a cell whose neighbour already draws that line.
fn merge_borders(cells: &mut [TableCell]) {
    let none = taffy::LengthPercentage::length(0.0);
    // Where a right border ends and where a bottom border ends: (row, column).
    let mut right = std::collections::HashSet::new();
    let mut bottom = std::collections::HashSet::new();
    for cell in cells.iter() {
        if cell.style.border.right != none {
            let rows = match cell.style.grid_row.end {
                taffy::GridPlacement::Span(rows) => rows,
                _ => 1,
            };
            right.extend((0..rows.min(1000)).map(|r| (cell.row.saturating_add(r), cell.column + 1)));
        }
        if cell.style.border.bottom != none {
            bottom.insert((cell.row + 1, cell.column));
        }
    }
    for cell in cells.iter_mut() {
        if right.contains(&(cell.row, cell.column)) {
            cell.style.border.left = none;
        }
        if bottom.contains(&(cell.row, cell.column)) {
            cell.style.border.top = none;
        }
    }
}

/// Collect `<col>` elements (and `display: table-column` elements) along with their
/// widths, which take precedence over cell widths in the fixed table layout algorithm.
/// Columns without a specified width are recorded as `auto`.
fn collect_columns(
    doc: &mut BaseDocument,
    node_id: NodeId,
    wm: WritingMode,
    columns: &mut Vec<TableColumn>,
    column_sizes: &mut Vec<TrackSizingFunction>,
) {
    let node = &doc.nodes[node_id];
    if !node.is_element() {
        return;
    }
    let Some(display) = node.display_style() else {
        return;
    };

    match display.inside() {
        DisplayInside::TableColumnGroup => {
            let first_column = columns.len();
            let children = std::mem::take(&mut doc.nodes[node_id].children);
            for child_id in children.iter().copied() {
                collect_columns(doc, child_id, wm, columns, column_sizes);
            }
            doc.nodes[node_id].children = children;
            for column in &mut columns[first_column..] {
                column.group.get_or_insert(node_id);
            }
        }
        DisplayInside::TableColumn => {
            let style = table_taffy_style(&node.primary_styles().unwrap(), wm);
            let span: u16 = node
                .attr(local_name!("span"))
                .and_then(|val| val.parse::<u16>().ok())
                .map(|v| v.clamp(1, 1_000))
                .unwrap_or(1);
            let column: TrackSizingFunction = match style.size.width.tag() {
                taffy::CompactLength::LENGTH_TAG => {
                    // A definite `max-width` clamps the column width; a zero width is treated as auto
                    let mut width = style.size.width.value();
                    if style.max_size.width.into_raw().tag() == taffy::CompactLength::LENGTH_TAG {
                        width = width.min(style.max_size.width.into_raw().value());
                    }
                    if width > 0.0 {
                        style_helpers::length(width)
                    } else {
                        style_helpers::auto()
                    }
                }
                taffy::CompactLength::PERCENT_TAG => {
                    style_helpers::percent(style.size.width.value())
                }
                // Browsers treat calc() widths on columns as auto
                _ => style_helpers::auto(),
            };
            // A definite `min-width` on a column acts as a floor on its width
            let column = match style.min_size.width.into_raw().tag() {
                taffy::CompactLength::LENGTH_TAG if column.max.is_auto() => style_helpers::minmax(
                    style_helpers::length(style.min_size.width.into_raw().value()),
                    style_helpers::auto(),
                ),
                _ => column,
            };
            for _ in 0..span {
                columns.push(TableColumn {
                    node_id,
                    group: None,
                });
                column_sizes.push(column);
            }
        }
        _ => {}
    }
}

/// About how narrow this box can get: its longest word, or what stands beside each other.
fn least_width(doc: &BaseDocument, id: NodeId, depth: u8) -> f32 {
    let Some(node) = doc.get_node(id) else { return 0.0 };
    if let crate::NodeData::Text(text) = &node.data {
        let style = node.parent.and_then(|id| doc.get_node(id)).and_then(|n| n.primary_styles());
        let size = style.map_or(16.0, |s| s.get_font().slow_clone_font_size().used_size().px());
        let longest = text.content.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0);
        // An endless address may be broken, a word may not.
        return (longest as f32 * size * 0.52).min(140.0);
    }
    let Some(style) = node.primary_styles() else { return 0.0 };
    if style.clone_display().is_none() || depth == 0 {
        return 0.0;
    }
    let width = stylo_taffy::convert::dimension(style.get_width());
    let given = if width.tag() == taffy::CompactLength::LENGTH_TAG { width.value() } else { 0.0 };
    let inside = node.children.iter().map(|id| least_width(doc, *id, depth - 1));
    let inside =
        if style.clone_display().inside() == DisplayInside::TableRow { inside.sum() } else { inside.fold(0.0, f32::max) };
    given.max(inside)
}

/// Whether something inside asks for all the room there is: a row with a cell of 100% and
/// others beside it. A width in pixels on the way there puts an end to that.
fn takes_all_room(doc: &BaseDocument, id: NodeId, left: &mut u32) -> bool {
    let Some(node) = doc.get_node(id) else { return false };
    let width = |id: &NodeId| {
        let style = doc.get_node(*id)?.primary_styles()?;
        Some(stylo_taffy::convert::dimension(style.get_width()))
    };
    if node.display_style().is_some_and(|d| d.inside() == DisplayInside::TableRow) {
        let cells = node.children.iter().filter(|c| is_real_cell(doc, **c).is_some());
        let full = |id: &NodeId| {
            width(id).is_some_and(|w| w.tag() == taffy::CompactLength::PERCENT_TAG && w.value() > 0.98)
        };
        if cells.clone().count() > 1 && cells.clone().any(full) {
            return true;
        }
    }
    node.children.iter().any(|child| {
        if *left == 0 || width(child).is_some_and(|w| w.tag() == taffy::CompactLength::LENGTH_TAG) {
            return false;
        }
        *left -= 1;
        takes_all_room(doc, *child, left)
    })
}

/// Whether a table that is as wide as there is room lies in this box.
fn holds_full_table(doc: &BaseDocument, id: NodeId, depth: u8) -> bool {
    let Some(node) = doc.get_node(id) else { return false };
    node.children.iter().any(|child| {
        let Some(node) = doc.get_node(*child) else { return false };
        let full = node.display_style().is_some_and(|d| d.inside() == DisplayInside::Table)
            && node.primary_styles().is_some_and(|s| {
                let width = stylo_taffy::convert::dimension(s.get_width());
                width.tag() == taffy::CompactLength::PERCENT_TAG && width.value() > 0.98
            });
        full || (depth > 0 && holds_full_table(doc, *child, depth - 1))
    })
}

/// Whether a child of a row is a table cell (true) or another box that takes part in the row
/// (false). `None` for what doesn't: text, comments, and what is hidden or out of the flow.
fn is_real_cell(doc: &BaseDocument, id: NodeId) -> Option<bool> {
    let node = doc.get_node(id)?;
    let display = node.is_element().then(|| node.display_style())??;
    if display.outside() == DisplayOutside::None
        || node.primary_styles()?.clone_position().is_absolutely_positioned()
    {
        return None;
    }
    match display.inside() {
        DisplayInside::TableCell => Some(true),
        DisplayInside::Flow | DisplayInside::FlowRoot | DisplayInside::Flex | DisplayInside::Grid => Some(false),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_table_cells(
    doc: &mut BaseDocument,
    node_id: NodeId,
    wm: WritingMode,
    is_fixed: bool,
    border_collapse: BorderCollapse,
    row: &mut u16,
    cursor: &mut ColumnCursor,
    cells: &mut Vec<TableCell>,
    oof_children: &mut Vec<(NodeId, taffy::Position)>,
    rows: &mut Vec<TableRow>,
    columns: &mut Vec<TrackSizingFunction>,
    first_cell_border: &mut Option<ServoArc<Border>>,
    percent_columns: &mut Vec<(u16, f32, f32)>,
) {
    let node = &mut doc.nodes[node_id];

    if !node.is_element() {
        return;
    }

    let Some(display) = node.display_style() else {
        #[cfg(feature = "tracing")]
        tracing::info!("Ignoring table descendent because it has no styles");
        return;
    };

    if display.outside() == DisplayOutside::None {
        node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
        return;
    }

    // Absolutely positioned boxes are out-of-flow: they are laid out by their containing
    // block rather than as part of the table grid.
    let position = node.primary_styles().unwrap().clone_position();
    if position.is_absolutely_positioned() {
        oof_children.push((node_id, stylo_taffy::convert::position(position)));
        return;
    }

    let inside =
        if cursor.lone_block == Some(node_id) { DisplayInside::TableCell } else { display.inside() };
    match inside {
        DisplayInside::TableRowGroup
        | DisplayInside::TableHeaderGroup
        | DisplayInside::TableFooterGroup
        | DisplayInside::Contents => {
            let first_row = rows.len();
            let children = std::mem::take(&mut doc.nodes[node_id].children);
            for child_id in children.iter().copied() {
                doc.nodes[child_id]
                    .remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
                collect_table_cells(
                    doc,
                    child_id,
                    wm,
                    is_fixed,
                    border_collapse,
                    row,
                    cursor,
                    cells,
                    oof_children,
                    rows,
                    columns,
                    first_cell_border,
                    percent_columns,
                );
            }
            doc.nodes[node_id].children = children;
            if display.inside() != DisplayInside::Contents {
                for row in &mut rows[first_row..] {
                    row.group.get_or_insert(node_id);
                }
            }
        }
        DisplayInside::TableRow => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            *row += 1;
            cursor.start_row();

            let height = node.primary_styles().and_then(|style| {
                let height = stylo_taffy::convert::dimension(style.get_height());
                (height.tag() == taffy::CompactLength::LENGTH_TAG).then(|| height.value())
            });
            rows.push(TableRow {
                node_id,
                group: None,
                height,
                is_constrained: height.is_some(),
            });

            let children = std::mem::take(&mut doc.nodes[node_id].children);
            let boxes: Vec<(NodeId, bool)> = children
                .iter()
                .filter_map(|id| Some((*id, is_real_cell(doc, *id)?)))
                .collect();
            let mixed = boxes.iter().any(|(_, real)| *real);
            for child_id in children.iter().copied() {
                let at = boxes.iter().position(|(id, _)| *id == child_id);
                let block = |i: usize| boxes.get(i).is_some_and(|(_, real)| !real);
                let lone = at.is_some_and(|i| block(i) && !block(i + 1) && (i == 0 || !block(i - 1)));
                cursor.lone_block = (mixed && lone).then_some(child_id);
                collect_table_cells(
                    doc,
                    child_id,
                    wm,
                    is_fixed,
                    border_collapse,
                    row,
                    cursor,
                    cells,
                    oof_children,
                    rows,
                    columns,
                    first_cell_border,
                    percent_columns,
                );
            }
            cursor.lone_block = None;
            doc.nodes[node_id].children = children;
        }
        DisplayInside::TableCell => {
            // node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            let stylo_style = &node.primary_styles().unwrap();
            let colspan: u16 = node
                .attr(local_name!("colspan"))
                .and_then(|val| val.parse::<u16>().ok())
                .map(|v| v.clamp(1, 1_000))
                .unwrap_or(1);
            let rowspan: u16 = node
                .attr(local_name!("rowspan"))
                .and_then(|val| val.parse::<u16>().ok())
                .map(|v| v.clamp(1, 65534))
                .unwrap_or(1);
            let mut style = table_taffy_style(stylo_style, wm);
            let col = cursor.next_free();

            if first_cell_border.is_none() {
                *first_cell_border = Some(stylo_style.clone_border());
            }

            // In the fixed table layout algorithm the widths of columns are not
            // affected by cell contents, so cells must not impose a min-content
            // floor on their tracks.
            if is_fixed {
                style.min_size.width = style_helpers::length(0.0);
            }

            if !is_fixed && colspan == 1 {
                let is_block = cursor.lone_block == Some(node_id);
                let col = col as usize;
                if cursor.asked.len() <= col {
                    cursor.asked.resize(col + 1, None);
                }
                let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
                let border = style.border.resolve_or_zero(None, resolve_calc_value);
                let around = match style.box_sizing {
                    taffy::BoxSizing::ContentBox => {
                        padding.left + padding.right + border.left + border.right
                    }
                    taffy::BoxSizing::BorderBox => 0.0,
                };
                let asked = cursor.asked[col].get_or_insert_default();
                match style.size.width.tag() {
                    taffy::CompactLength::LENGTH_TAG => {
                        let width = style.size.width.value() + around;
                        let kept = if is_block { &mut asked.block } else { &mut asked.length };
                        *kept = kept.max(width);
                    }
                    taffy::CompactLength::PERCENT_TAG => {
                        asked.percent = asked.percent.max(style.size.width.value());
                    }
                    _ => asked.free = true,
                }
            }

            // Column widths from `<col>` elements take precedence over cell widths
            let col_needs_width =
                (col as usize) >= columns.len() || columns[col as usize].max.is_auto();
            if *row == 1 && col_needs_width {
                let column: TrackSizingFunction = match style.size.width.tag() {
                    taffy::CompactLength::LENGTH_TAG => {
                        let len = style.size.width.value();
                        let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
                        let border = style.border.resolve_or_zero(None, resolve_calc_value);
                        match style.box_sizing {
                            taffy::BoxSizing::ContentBox => style_helpers::length(
                                len + padding.left + padding.right + border.left + border.right,
                            ),
                            taffy::BoxSizing::BorderBox => style_helpers::length(len),
                        }
                    }
                    taffy::CompactLength::PERCENT_TAG => {
                        if !is_fixed {
                            percent_columns.push((col, style.size.width.value(), 0.0));
                        }
                        if is_fixed {
                            let extra = match style.box_sizing {
                                taffy::BoxSizing::ContentBox => {
                                    let padding =
                                        style.padding.resolve_or_zero(None, resolve_calc_value);
                                    let border =
                                        style.border.resolve_or_zero(None, resolve_calc_value);
                                    padding.left + padding.right + border.left + border.right
                                }
                                taffy::BoxSizing::BorderBox => 0.0,
                            };
                            // Resolved in `build_table_context` once the column count is known
                            percent_columns.push((col, style.size.width.value(), extra));
                            style_helpers::percent(style.size.width.value())
                        } else {
                            style_helpers::auto()
                        }
                    }
                    taffy::CompactLength::AUTO_TAG => style_helpers::auto(),
                    // Dimension values are always length, percentage, auto or calc(),
                    // so any other tag is a calc() value. Pass it through so that
                    // Taffy resolves it against the table's inner width.
                    _ => style.size.width.into(),
                };
                if (col as usize) < columns.len() {
                    if !column.max.is_auto() {
                        columns[col as usize] = column;
                    }
                } else {
                    columns.resize(col as usize, style_helpers::auto());
                    columns.push(column);
                }
            }

            // The margin properties do not apply to table-internal elements
            style.margin = taffy::Rect::ZERO.map(style_helpers::length);

            // Let Taffy auto-place the column. Combined with
            // `grid_auto_flow: RowDense` set on the table root, each cell
            // scans from the first track in its row for a free position,
            // which makes cells automatically skip columns occupied by
            // rowspan cells from earlier rows.
            style.grid_column = taffy::Line {
                start: style_helpers::auto(),
                end: style_helpers::span(colspan),
            };
            style.grid_row = taffy::Line {
                start: style_helpers::line(*row as i16),
                end: style_helpers::span(rowspan),
            };
            if rowspan == 1 && style.size.height.tag() == taffy::CompactLength::LENGTH_TAG {
                if let Some(row) = rows.last_mut() {
                    row.is_constrained = true;
                }
            }

            style.size.width = style_helpers::auto();
            cells.push(TableCell {
                node_id,
                row: row.saturating_sub(1),
                column: col,
                style,
            });

            cursor.place(colspan, rowspan);
        }
        // Local copy: a cell or row made `display: block` (the usual way to stack columns on
        // a phone) gets a full-width grid row of its own, as browsers' anonymous cell does.
        DisplayInside::Flow | DisplayInside::FlowRoot | DisplayInside::Flex | DisplayInside::Grid
            if display.outside() != DisplayOutside::TableCaption =>
        {
            let style = table_taffy_style(&node.primary_styles().unwrap(), wm);
            *row += 1;
            cursor.start_row();
            // What lies behind the row is the row's, not the box's own background again.
            let behind = node.parent.unwrap_or(node_id);
            rows.push(TableRow { node_id: behind, group: None, height: None, is_constrained: false });
            let mut style = style;
            style.grid_column = taffy::Line { start: style_helpers::line(1), end: style_helpers::line(-1) };
            style.grid_row = taffy::Line { start: style_helpers::line(*row as i16), end: style_helpers::span(1) };
            cells.push(TableCell { node_id, row: row.saturating_sub(1), column: 0, style });
            cursor.num_columns = cursor.num_columns.max(1);
        }
        DisplayInside::Flow
        | DisplayInside::FlowRoot
        | DisplayInside::Flex
        | DisplayInside::Grid
        | DisplayInside::GridLanes
        | DisplayInside::Ruby
        | DisplayInside::RubyBase
        | DisplayInside::RubyBaseContainer
        | DisplayInside::RubyText
        | DisplayInside::RubyTextContainer
        | DisplayInside::WebkitBox => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Probably a table caption: ignore
            // println!(
            //     "Warning: ignoring non-table typed descendent of table ({:?})",
            //     display.inside()
            // );
        }
        DisplayInside::TableColumnGroup | DisplayInside::TableColumn | DisplayInside::Table => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            //Ignore
        }
        DisplayInside::Math => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Ignore unsupported MathML layout.
        }
        DisplayInside::None => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Ignore
        }
    }
}

pub struct RangeIter(range::RangeIter<usize>);

impl Iterator for RangeIter {
    type Item = taffy::NodeId;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(taffy::NodeId::from)
    }
}

impl taffy::TraversePartialTree for TableTreeWrapper<'_, '_> {
    type ChildIter<'a>
        = RangeIter
    where
        Self: 'a;

    #[inline(always)]
    fn child_ids(&self, _node_id: taffy::NodeId) -> Self::ChildIter<'_> {
        RangeIter(range::Range::from(0..self.ctx.cells.len()).into_iter())
    }

    #[inline(always)]
    fn child_count(&self, _node_id: taffy::NodeId) -> usize {
        self.ctx.cells.len()
    }

    #[inline(always)]
    fn get_child_id(&self, _node_id: taffy::NodeId, index: usize) -> taffy::NodeId {
        index.into()
    }
}
impl taffy::TraverseTree for TableTreeWrapper<'_, '_> {}

impl taffy::LayoutPartialTree for TableTreeWrapper<'_, '_> {
    type CoreContainerStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    type CustomIdent = Atom;

    fn get_core_container_style(&self, _node_id: taffy::NodeId) -> &taffy::Style<Atom> {
        &self.ctx.style
    }

    fn resolve_calc_value(&self, calc: CalcHandle, parent_size: f32) -> f32 {
        resolve_calc_value(calc, parent_size)
    }

    fn set_unrounded_layout(&mut self, node_id: taffy::NodeId, layout: &taffy::Layout) {
        let node_id = crate::taffy_node_id(self.ctx.cells[usize::from(node_id)].node_id);
        self.doc.set_unrounded_layout(node_id, layout)
    }

    fn compute_child_layout(
        &mut self,
        node_id: taffy::NodeId,
        inputs: taffy::tree::LayoutInput,
    ) -> taffy::LayoutOutput {
        let cell = &self.ctx.cells[usize::from(node_id)];
        let node_id = crate::taffy_node_id(cell.node_id);
        self.doc.compute_child_layout(node_id, inputs)
    }
}

impl taffy::LayoutGridContainer for TableTreeWrapper<'_, '_> {
    type GridContainerStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    type GridItemStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    fn get_grid_container_style(&self, node_id: taffy::NodeId) -> Self::GridContainerStyle<'_> {
        self.get_core_container_style(node_id)
    }

    fn get_grid_child_style(&self, child_node_id: taffy::NodeId) -> Self::GridItemStyle<'_> {
        &self.ctx.cells[usize::from(child_node_id)].style
    }

    fn set_detailed_grid_info(
        &mut self,
        _node_id: taffy::NodeId,
        detailed_grid_info: DetailedGridInfo<Atom>,
    ) {
        *self.ctx.computed_grid_info.borrow_mut() = Some(detailed_grid_info);
    }
}
