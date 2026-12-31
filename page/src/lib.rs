//! Shows one mail exactly as its sender designed it, without scripts and without any network of its own.

mod clean;
mod interact;
mod measure;
mod mend;
mod parse;
#[cfg(feature = "pdf")]
mod pdf;
mod pictures;
mod quiet;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyrender::{AntiAliasing, ImageRenderer, PaintScene};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::node::{Attribute, ImageData};
use blitz_dom::{
    BaseDocument, CopyStyleGetters, DocumentConfig, NodeId, QualName, UserAgentStylesheet, local_name, ns,
};
use blitz_traits::net::{NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use style::color::ColorSpace;

use crate::parse::{Kind, Tree};

pub use crate::measure::Measured;

#[cfg(feature = "pdf")]
pub use crate::pdf::pdf_picture;

/// How the window wants the page to look.
#[derive(Clone)]
pub struct Look {
    pub width: f32,
    pub scale: f32,
    pub dark: bool,
    pub ink: [u8; 4],
    pub paper: [u8; 4],
    pub link: [u8; 4],
    /// Font for mails without a design.
    pub family: String,
    pub text_size: f32,
}

pub enum Source<'a> {
    Html(&'a str),
    Text(&'a str),
}

/// The window's height as far as `vh` units care.
const VIEW_HEIGHT: f32 = 800.0;
/// Laying out and painting recurse as deep as the mail nests.
const STACK: usize = 32 << 20;
/// Pixels a page keeps decoded before further pictures are made coarser.
const PIXEL_BUDGET: u64 = 8_000_000;
const MAX_HEIGHT: f32 = 200_000.0;

/// The engine asks here for what a page names; nothing is ever fetched. What it waits for is
/// read back from the document instead.
struct Nothing;

impl NetProvider for Nothing {
    fn fetch(&self, _: usize, _: Request, _: Box<dyn NetHandler>) {}
}

/// A picture that was made smaller, kept so it can be decoded again for a larger window.
struct Shrunk {
    bytes: Vec<u8>,
    natural: (u32, u32),
    width: u32,
    nodes: Vec<NodeId>,
}

/// A picture that is unpacked and small enough. Making one takes a while, so it
/// can be done on any thread.
#[derive(Default)]
pub struct Ready(Got);

#[derive(Default)]
enum Got {
    #[default]
    Nothing,
    Drawing(Vec<u8>),
    /// The file, its pixels and its own size.
    Pixels(Vec<u8>, pictures::Raster, (u32, u32)),
}

impl Ready {
    /// `wide` is how many pixels across are worth keeping; see [`Page::room`].
    pub fn unpack(bytes: &[u8], wide: u32) -> Self {
        if pictures::looks_like_svg(bytes) {
            let safe = pictures::safe_svg(bytes);
            return Ready(if safe { Got::Drawing(bytes.to_vec()) } else { Got::Nothing });
        }
        let Some(raster) = pictures::decode(bytes) else { return Ready(Got::Nothing) };
        let natural = (raster.width, raster.height);
        Ready(Got::Pixels(bytes.to_vec(), pictures::shrink(raster, wide.max(64)), natural))
    }
}

/// One laid out mail.
pub struct Page {
    doc: BaseDocument,
    look: Look,
    designed: bool,
    dark_aware: bool,
    deep: bool,
    size: (f32, f32),
    version: u64,
    blocked: u32,
    pixels: u64,
    asked: HashSet<String>,
    shrunk: HashMap<String, Shrunk>,
    folded: Vec<NodeId>,
    wide: Vec<Wide>,
    /// Whether the page was made narrow already.
    narrowed: bool,
    base: Option<UserAgentStylesheet>,
    renderer: Option<(u16, u16, VelloCpuImageRenderer)>,
}

// SAFETY: the document is not `Send` only because its nodes point at each other and at the tree
// that owns them. All of that is owned by the `Page`, moves with it and is never shared: the
// engine's thread-local scratch buffers hold nothing of a document between calls.
unsafe impl Send for Page {}

/// Runs `work` with a stack that holds the deepest page we lay out.
fn on_big_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work);
        match thread.map(|t| t.join()) {
            Ok(Ok(value)) => value,
            Ok(Err(panic)) => std::panic::resume_unwind(panic),
            Err(error) => panic!("no thread for layout: {error}"),
        }
    })
}

fn css_colour([r, g, b, a]: [u8; 4]) -> String {
    format!("rgba({r},{g},{b},{})", f32::from(a) / 255.0)
}

/// The rules under every mail, and our own look for one without a design.
fn base_css(look: &Look, designed: bool) -> String {
    let mut css = String::from(
        "[data-lm-fold]{display:none!important}\
         *{animation:none!important;transition:none!important}",
    );
    if designed {
        // What browsers do for old attributes, and what mail programs do for endless words.
        css.push_str(
            "body{overflow-wrap:break-word}\
             table[border]:not([border=\"0\"])>*>tr>:is(td,th),table[border]:not([border=\"0\"])>tr>:is(td,th)\
             {border:1px solid gray}\
             :is(img,table)[align=left i]{float:left}:is(img,table)[align=right i]{float:right}",
        );
        return css;
    }
    let family: String = look.family.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect();
    let [r, g, b, _] = look.ink;
    css.push_str(&format!(
        "html{{color:{ink};font-family:\"{family}\",sans-serif;font-size:{size}px;line-height:1.55}}\
         body{{margin:0;padding:2px 0;overflow-wrap:anywhere}}\
         p{{margin:0 0 .8em}}ul,ol{{margin:.4em 0 .8em;padding-inline-start:1.6em}}\
         h1,h2,h3,h4{{font-size:1.15em;line-height:1.3;margin:1em 0 .5em}}\
         a,a:link,a:visited{{color:{link};text-decoration:underline}}\
         blockquote{{margin:.6em 0;padding-inline-start:12px;border-inline-start:2px solid rgba({r},{g},{b},.25);\
         color:rgba({r},{g},{b},.78)}}\
         pre,.lm-text div{{white-space:pre-wrap;overflow-wrap:anywhere;margin:0}}\
         hr{{border:0;border-top:1px solid rgba({r},{g},{b},.2)}}\
         img{{max-width:100%;height:auto}}",
        ink = css_colour(look.ink),
        link = css_colour(look.link),
        size = look.text_size.clamp(6.0, 64.0),
    ));
    css
}

/// Rules for a page that was made for a wider window than there is.
const NARROW: &str = "*{min-width:0!important}\
    :is(table,div,p,center,section,article,header,footer,main){max-width:100%!important}\
    td,th{white-space:normal!important}";
/// For when lines that must not wrap make it too wide.
const WRAP: &str = ":is(div,span,a,p,font,b,strong,h1,h2,h3,h4,li){white-space:normal!important}";
/// For when whole words make it far too wide after all.
const BREAK_WORDS: &str = "*{overflow-wrap:break-word!important}";
/// Widths below this fit everywhere.
const FITS: f32 = 170.0;
/// Widths up to this never have to change.
const NOTED: f32 = 90.0;

/// What becomes of a cell that has no place beside its neighbours.
enum Crowded {
    Below,
    /// Its part of the row, in percent, for a row of pictures.
    Share(f64),
}

/// An element that asks for a width in pixels.
struct Wide {
    id: NodeId,
    pixels: f32,
}

/// The width in pixels that an element asks for, when that is a lot.
fn asked_width(tree: &Tree, at: usize) -> Option<f32> {
    let pixels = |value: &str| value.trim().trim_end_matches("px").parse::<f32>().ok();
    let style = tree.attr(at, "style").unwrap_or("");
    let styled = ["width", "min-width"].into_iter().filter_map(|key| pixels(&clean::style_value(style, key)?));
    let all = styled.chain(tree.attr(at, "width").and_then(pixels));
    all.reduce(f32::max).filter(|w| *w > NOTED)
}

/// Puts our tree into the engine's document, and returns the folded elements
/// and the wide ones.
fn build(doc: &mut BaseDocument, tree: &Tree) -> (Vec<NodeId>, Vec<Wide>) {
    let (mut folded, mut wide) = (Vec::new(), Vec::new());
    let root = doc.root_node().id;
    let mut mutator = doc.mutate();
    let mut stack: Vec<(usize, NodeId, bool)> =
        tree.nodes[0].children.iter().rev().map(|&c| (c, root, false)).collect();
    while let Some((at, parent, in_svg)) = stack.pop() {
        match &tree.nodes[at].kind {
            Kind::Text(text) => {
                if !text.is_empty() {
                    let id = mutator.create_text_node(text);
                    mutator.append_children(parent, &[id]);
                }
            }
            Kind::Element { name, attrs } => {
                let svg = in_svg || name.ns == ns!(svg);
                let attrs =
                    attrs.iter().map(|a| Attribute { name: a.name.clone(), value: a.value.to_string() }).collect();
                let id = mutator.create_element(name.clone(), attrs);
                mutator.append_children(parent, &[id]);
                if tree.attr(at, quiet::FOLD).is_some() {
                    folded.push(id);
                }
                if let Some(pixels) = asked_width(tree, at) {
                    wide.push(Wide { id, pixels });
                }
                stack.extend(tree.nodes[at].children.iter().rev().map(|&c| (c, id, svg)));
            }
            Kind::Root => {}
        }
    }
    drop(mutator);
    (folded, wide)
}

impl Page {
    pub fn new(source: Source, look: &Look, fonts: parley::FontContext) -> Page {
        on_big_stack(|| Page::build(source, look, fonts))
    }

    fn build(source: Source, look: &Look, fonts: parley::FontContext) -> Page {
        let (mut tree, mut blocked, is_text, is_old) = match source {
            Source::Html(html) => (parse::parse(html), 0, false, mend::is_old(html)),
            Source::Text(text) => (quiet::from_text(text), 0, true, false),
        };
        let mut dark_aware = false;
        let mut designed = false;
        if !is_text {
            dark_aware = tree.walk(0).into_iter().any(|id| match tree.tag(id) {
                Some("meta") => {
                    tree.attr(id, "name").is_some_and(|n| n.ends_with("color-scheme"))
                        && tree.attr(id, "content").is_some_and(|c| c.contains("dark"))
                }
                Some("style") => tree.text_of(id, usize::MAX).contains("prefers-color-scheme"),
                _ => false,
            });
            blocked = clean::clean(&mut tree);
            quiet::fold(&mut tree);
            designed = quiet::designed(&tree);
            if !designed {
                quiet::strip_looks(&mut tree);
            }
            quiet::linkify(&mut tree);
        }
        let deep = {
            let mut depth = vec![0usize; tree.nodes.len()];
            let mut deepest = 0;
            for id in tree.walk(0).into_iter().skip(1) {
                depth[id] = depth[tree.nodes[id].parent] + 1;
                deepest = deepest.max(depth[id]);
            }
            deepest > 40
        };
        let mut doc = BaseDocument::new(DocumentConfig {
            net_provider: Some(Arc::new(Nothing)),
            font_ctx: Some(fonts),
            viewport: Some(viewport(look, designed && !dark_aware)),
            ..Default::default()
        });
        let base = UserAgentStylesheet::parse(&base_css(look, designed));
        doc.add_user_agent_stylesheet(base.clone());
        if designed && is_old {
            doc.add_user_agent_stylesheet(UserAgentStylesheet::parse("table{text-align:initial}"));
        }
        let (folded, wide) = build(&mut doc, &tree);
        let mut page = Page {
            doc,
            look: look.clone(),
            designed,
            dark_aware,
            deep,
            size: (look.width, 0.0),
            version: 1,
            blocked,
            pixels: 0,
            asked: HashSet::new(),
            shrunk: HashMap::new(),
            folded,
            wide,
            narrowed: false,
            base: Some(base),
            renderer: None,
        };
        page.layout();
        if designed && mend::mend(&mut page.doc) {
            page.layout();
        }
        page.give_inline();
        page
    }

    fn layout(&mut self) {
        self.doc.resolve_at_time_origin();
        let Some(root) = self.doc.try_root_element() else { return };
        let scale = self.look.scale.max(0.1);
        let size = root.final_layout().size;
        let overflow = root.scrollable_overflow();
        let mut width = (overflow.x1 as f32 / scale).max(self.look.width);
        if self.designed && width > self.look.width {
            width = width.min(measure::right_edge(&self.doc, scale)).max(self.look.width);
        }
        let height = (overflow.y1 as f32 / scale).max(size.height);
        self.size = (width.min(10_000.0).ceil(), height.clamp(0.0, MAX_HEIGHT).ceil());
        self.version += 1;
    }

    /// Pictures written into the mail itself need no one to fetch them.
    fn give_inline(&mut self) {
        let inline: Vec<String> =
            self.doc.pending_image_urls().filter(|u| u.starts_with("data:")).map(str::to_string).collect();
        for address in inline {
            let bytes = pictures::data_bytes(&address);
            let wide = self.room(&address);
            let ready = bytes.map(|b| Ready::unpack(&b, wide)).unwrap_or_default();
            if let Some(entry) = self.place(&address, ready.0) {
                self.layout();
                self.fit(&address, entry);
            } else {
                self.layout();
            }
        }
    }

    pub fn set_look(&mut self, look: &Look) {
        on_big_stack(|| {
            let restyle = !self.designed;
            self.look = look.clone();
            if restyle {
                if let Some(old) = self.base.take() {
                    self.doc.remove_user_agent_stylesheet(&old);
                }
                let base = UserAgentStylesheet::parse(&base_css(look, false));
                self.doc.add_user_agent_stylesheet(base.clone());
                self.base = Some(base);
            }
            self.doc.set_viewport(viewport(look, self.designed && !self.dark_aware));
            self.layout();
            self.give_inline();
            self.sharpen();
        });
    }

    /// Has a page that was made for a wider window use the width there is, so
    /// that its words keep their size. Says whether it changed.
    pub fn narrow(&mut self) -> bool {
        if !self.designed || self.size.0 <= self.look.width * 1.02 || self.narrowed {
            return false;
        }
        self.narrowed = true;
        on_big_stack(|| {
            let wide = std::mem::take(&mut self.wide);
            self.doc.add_user_agent_stylesheet(UserAgentStylesheet::parse(NARROW));
            let most = self.look.width * 0.9;
            let large = self.large_pictures();
            let columns = self.named_columns();
            let mut mutator = self.doc.mutate();
            for one in wide.iter().filter(|w| w.pixels >= most) {
                mutator.set_style_property(one.id, "width", "100%");
                mutator.set_style_property(one.id, "box-sizing", "border-box");
            }
            for id in columns {
                mutator.set_style_property(id, "width", "auto");
            }
            for (id, height_follows) in large {
                mutator.set_style_property(id, "max-width", "100%");
                if height_follows {
                    mutator.set_style_property(id, "height", "auto");
                }
            }
            drop(mutator);
            self.layout();
            if self.size.0 > self.look.width * 1.02 {
                self.doc.add_user_agent_stylesheet(UserAgentStylesheet::parse(WRAP));
                self.layout();
            }
            // Columns that don't fit beside each other go below each other.
            for _ in 0..4 {
                let cells = if self.size.0 > self.look.width * 1.02 { self.crowded_cells() } else { Vec::new() };
                if cells.is_empty() {
                    break;
                }
                let inside = self.inside_shares(&cells, &wide);
                let mut mutator = self.doc.mutate();
                for (id, what) in &cells {
                    let width = match what {
                        Crowded::Below => {
                            mutator.set_style_property(*id, "display", "block");
                            100.0
                        }
                        Crowded::Share(percent) => *percent,
                    };
                    mutator.set_style_property(*id, "width", &format!("{width}%"));
                    mutator.set_style_property(*id, "box-sizing", "border-box");
                }
                for (id, is_picture) in inside {
                    mutator.set_style_property(id, "width", "100%");
                    mutator.set_style_property(
                        id,
                        if is_picture { "height" } else { "min-width" },
                        if is_picture { "auto" } else { "0" },
                    );
                }
                drop(mutator);
                self.layout();
            }
            if self.size.0 > self.look.width * 1.4 {
                self.doc.add_user_agent_stylesheet(UserAgentStylesheet::parse(BREAK_WORDS));
                self.layout();
            }
            self.give_inline();
            self.sharpen();
        });
        true
    }

    /// The cells of the innermost rows that are wider than the page and hold more
    /// than one thing of some size.
    fn crowded_cells(&self) -> Vec<(NodeId, Crowded)> {
        let width = f64::from(self.look.width);
        let mut out = Vec::new();
        let mut rows = Vec::new();
        let mut stack: Vec<NodeId> = self.doc.try_root_element().map(|root| root.id).into_iter().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = self.doc.get_node(id) else { continue };
            stack.extend(node.children.iter().copied());
            if node.element_data().is_some_and(|e| e.name.local == local_name!("tr")) {
                let boxes = node.children.iter().filter_map(|c| {
                    let cell = self.doc.get_node(*c)?.element_data()?;
                    if !matches!(&*cell.name.local, "td" | "th") {
                        return None;
                    }
                    self.doc.get_client_bounding_rect(*c).filter(|at| at.width > 0.0).map(|at| (*c, at))
                });
                let boxes: Vec<_> = boxes.collect();
                let beside = boxes.windows(2).any(|two| two[1].1.x > two[0].1.x + 1.0);
                let all: f64 = boxes.iter().map(|(_, at)| at.width).sum();
                let large = boxes.iter().filter(|(_, at)| at.width > width * 0.27).count();
                let words =
                    |least| boxes.iter().filter(|(c, _)| measure::words_in(&self.doc, *c, least) >= least).count();
                let told = words(3);
                // Pictures alone stay beside each other, only smaller.
                let share = words(1) == 0 && width / boxes.len().max(1) as f64 > 64.0;
                if beside && large > 1 && all > width * if told > 1 || share { 1.02 } else { 1.5 } {
                    let cells = boxes.iter().map(|(c, at)| {
                        (*c, if share { Crowded::Share(at.width / all * 100.0) } else { Crowded::Below })
                    });
                    rows.push((id, cells.collect::<Vec<_>>()));
                }
            }
        }
        let holds_another: Vec<bool> = rows
            .iter()
            .map(|(row, _)| rows.iter().any(|(other, _)| other != row && self.is_within(*other, *row)))
            .collect();
        for ((_, cells), holds_another) in rows.into_iter().zip(holds_another) {
            if !holds_another {
                out.extend(cells);
            }
        }
        out
    }

    fn is_within(&self, inner: NodeId, outer: NodeId) -> bool {
        let mut at = Some(inner);
        while let Some(id) = at.filter(|id| *id != outer) {
            at = self.doc.get_node(id).and_then(|n| n.parent);
        }
        at.is_some()
    }

    /// What has to get smaller with the cells that hold it, and whether it is a picture.
    fn inside_shares(&self, cells: &[(NodeId, Crowded)], wide: &[Wide]) -> Vec<(NodeId, bool)> {
        let mut out = Vec::new();
        for (cell, what) in cells {
            let Crowded::Share(percent) = what else { continue };
            let room = self.look.width * *percent as f32 / 100.0;
            let boxes = wide.iter().filter(|w| w.pixels > room && w.id != *cell && self.is_within(w.id, *cell));
            out.extend(boxes.map(|w| (w.id, false)));
            let mut stack = vec![*cell];
            while let Some(id) = stack.pop() {
                let Some(node) = self.doc.get_node(id) else { continue };
                stack.extend(node.children.iter().copied());
                let is_picture = node.element_data().is_some_and(|e| e.name.local == local_name!("img"));
                let too_wide = |id| self.doc.get_client_bounding_rect(id).is_some_and(|at| at.width as f32 > room);
                if is_picture && too_wide(id) {
                    out.push((id, true));
                }
            }
        }
        out
    }

    /// The `<col>`s, whose widths were meant for the whole page.
    fn named_columns(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.doc.try_root_element().map(|root| root.id).into_iter().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = self.doc.get_node(id) else { continue };
            stack.extend(node.children.iter().copied());
            if node.element_data().is_some_and(|e| e.name.local == local_name!("col")) {
                out.push(id);
            }
        }
        out
    }

    /// Pictures that are too wide for a narrow page, or may turn out to be, and
    /// whether their height has to follow.
    fn large_pictures(&self) -> Vec<(NodeId, bool)> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.doc.try_root_element().map(|root| root.id).into_iter().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = self.doc.get_node(id) else { continue };
            stack.extend(node.children.iter().copied());
            let Some(element) = node.element_data().filter(|e| e.name.local == local_name!("img")) else { continue };
            let said = |key: &str, name| {
                let styled = element.attr(local_name!("style")).and_then(|s| clean::style_value(s, key));
                styled.or_else(|| element.attr(name).map(str::to_string))
            };
            let pixels = |value: &String| value.trim().trim_end_matches("px").parse::<f32>().ok();
            match said("width", local_name!("width")).filter(|w| !w.trim().is_empty()) {
                // A share of the room there is fits by itself.
                Some(width) => {
                    if pixels(&width).is_some_and(|w| w > FITS) {
                        out.push((id, true));
                    }
                }
                None => {
                    let height = said("height", local_name!("height")).as_ref().and_then(pixels);
                    out.push((id, height.is_none()));
                }
            }
        }
        out
    }

    pub fn size(&self) -> (f32, f32) {
        self.size
    }

    pub fn designed(&self) -> bool {
        self.designed
    }

    pub fn backdrop(&self) -> [u8; 4] {
        if !self.designed {
            return self.look.paper;
        }
        let colour = |tag| {
            let node =
                if tag == local_name!("body") { self.doc.find_body_node()? } else { self.doc.try_root_element()? };
            let styles = node.primary_styles()?;
            let colour = styles.get_background_color().resolve_to_absolute(&styles.clone_color());
            let srgb = colour.to_color_space(ColorSpace::Srgb);
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            (srgb.alpha > 0.0)
                .then(|| [byte(srgb.components.0), byte(srgb.components.1), byte(srgb.components.2), byte(srgb.alpha)])
        };
        let plain = if self.dark_aware && self.look.dark { [28, 28, 30, 255] } else { [255; 4] };
        colour(local_name!("body")).or_else(|| colour(local_name!("html"))).unwrap_or(plain)
    }

    /// Addresses of pictures to fetch, each only once.
    pub fn wanted(&mut self) -> Vec<String> {
        let pending: Vec<String> = self
            .doc
            .pending_image_urls()
            .filter(|u| !self.asked.contains(*u))
            .filter(|u| ["http:", "https:", "cid:"].iter().any(|s| u.starts_with(s)))
            .map(str::to_string)
            .collect();
        let mut wanted = Vec::new();
        for address in pending {
            let nodes = self.doc.pending_image_nodes(&address);
            if !nodes.iter().any(|&id| interact::visible(&self.doc, id)) {
                continue;
            }
            // Trackers hidden as backgrounds.
            let sized =
                nodes.iter().any(|&id| self.doc.get_node(id).is_some_and(|n| n.attr(local_name!("width")).is_some()));
            self.asked.insert(address.clone());
            if clean::is_tracker(&address) && !sized {
                self.blocked += 1;
                self.doc.provide_image(&address, None);
                continue;
            }
            wanted.push(address);
        }
        wanted.sort();
        wanted
    }

    /// A picture came (or never will). True when the height changed.
    pub fn give(&mut self, address: &str, bytes: Option<&[u8]>) -> bool {
        let ready = bytes.map(|b| Ready::unpack(b, self.room(address)));
        self.give_all(vec![(address.to_string(), ready.unwrap_or_default())])
    }

    /// How many pixels across a picture is worth having, as far as is known
    /// before it is here.
    pub fn room(&self, address: &str) -> u32 {
        let most = (self.size.0 * self.look.scale).ceil() as u32;
        let nodes = self.doc.pending_image_nodes(address);
        let widest = nodes.iter().map(|id| self.box_of(*id).0 * self.look.scale).fold(0.0f32, f32::max);
        if widest >= 24.0 { (widest.ceil() as u32).min(most) } else { most }.max(64)
    }

    /// The same as `give` for several pictures that were unpacked on another
    /// thread. The mail is laid out once for all of them.
    pub fn give_all(&mut self, pictures: Vec<(String, Ready)>) -> bool {
        let wanted: Vec<(String, Ready)> =
            pictures.into_iter().filter(|(a, _)| !self.doc.pending_image_nodes(a).is_empty()).collect();
        if wanted.is_empty() {
            return false;
        }
        let height = self.size.1;
        on_big_stack(|| {
            let mut placed = Vec::new();
            for (address, ready) in wanted {
                if let Some(entry) = self.place(&address, ready.0) {
                    placed.push((address, entry));
                }
            }
            self.layout();
            for (address, entry) in placed {
                self.fit(&address, entry);
            }
        });
        self.size.1 != height
    }

    fn box_of(&self, id: NodeId) -> (f32, f32) {
        self.doc.get_node(id).map_or((0.0, 0.0), |n| {
            let layout = n.final_layout();
            (layout.content_box_width(), layout.content_box_height())
        })
    }

    /// Puts it into the mail, which has to be laid out after that.
    fn place(&mut self, address: &str, got: Got) -> Option<Shrunk> {
        let nodes = self.doc.pending_image_nodes(address);
        let (bytes, raster, natural) = match got {
            Got::Drawing(bytes) => {
                if let Some(image) = self.doc.svg_picture(&bytes) {
                    self.doc.provide_image(address, Some(image));
                    return None;
                }
                self.doc.provide_image(address, None);
                self.layout();
                self.show_missing(&nodes);
                return None;
            }
            Got::Nothing => {
                self.doc.provide_image(address, None);
                self.layout();
                self.show_missing(&nodes);
                return None;
            }
            Got::Pixels(bytes, raster, natural) => (bytes, raster, natural),
        };
        if natural.0 <= 2 && natural.1 <= 2 {
            self.blocked += 1;
            self.doc.provide_image(address, None);
            let mut mutator = self.doc.mutate();
            for &id in &nodes {
                if mutator.element_name(id).is_some_and(|n| n.local == local_name!("img")) {
                    mutator.remove_and_drop_node(id);
                }
            }
            return None;
        }
        // No picture is shown wider than the page.
        let mut cap = (self.size.0 * self.look.scale).ceil() as u32;
        if self.pixels > PIXEL_BUDGET {
            cap /= 3;
        }
        let raster = pictures::shrink(raster, cap.max(64));
        let width = raster.width;
        self.pixels += u64::from(raster.width) * u64::from(raster.height);
        self.doc.provide_image(address, Some(ImageData::Raster(pictures::image_data(raster, natural))));
        (width < natural.0 || width > 256).then_some(Shrunk { bytes, natural, width, nodes })
    }

    /// The pixels a picture needs across, from the elements that show it as `img`.
    fn needed(&self, entry: &Shrunk) -> Option<u32> {
        let mut need = 0.0f32;
        for &id in &entry.nodes {
            let element = self.doc.get_node(id)?.element_data()?;
            if element.name.local != local_name!("img") {
                return None;
            }
            need = need.max(self.box_of(id).0);
        }
        (need > 0.0).then_some(((need * self.look.scale).ceil() as u32).min(entry.natural.0))
    }

    /// Makes a freshly placed picture as small as it is shown.
    fn fit(&mut self, address: &str, mut entry: Shrunk) {
        let Some(need) = self.needed(&entry) else { return };
        // Too many pixels cost memory, too few look soft.
        let few = entry.width < entry.natural.0 && u64::from(need) * 4 > u64::from(entry.width) * 5;
        if (few || u64::from(need) * 2 < u64::from(entry.width))
            && let Some(raster) = pictures::decode(&entry.bytes)
        {
            entry.width = need;
            let data = pictures::image_data(pictures::shrink(raster, need), entry.natural);
            self.doc.replace_image_pixels(address, &data);
        }
        if entry.width < entry.natural.0 {
            self.shrunk.insert(address.to_string(), entry);
        }
    }

    /// Decodes again the pictures that a larger window shows with too few pixels.
    fn sharpen(&mut self) {
        let coarse: Vec<(String, u32)> = self
            .shrunk
            .iter()
            .filter_map(|(address, e)| Some((address.clone(), self.needed(e)?, e.width)))
            .filter(|&(_, need, width)| u64::from(need) * 4 > u64::from(width) * 5)
            .map(|(address, need, _)| (address, need))
            .collect();
        for (address, need) in coarse {
            let Some(entry) = self.shrunk.get_mut(&address) else { continue };
            let Some(raster) = pictures::decode(&entry.bytes) else { continue };
            entry.width = need;
            let data = pictures::image_data(pictures::shrink(raster, need), entry.natural);
            self.doc.replace_image_pixels(&address, &data);
        }
    }

    fn show_missing(&mut self, nodes: &[NodeId]) {
        let mut tiles = Vec::new();
        for &id in nodes {
            let Some(element) = self.doc.get_node(id).and_then(|n| n.element_data()) else { continue };
            if element.name.local != local_name!("img") {
                continue;
            }
            let alt = element.attr(local_name!("alt")).unwrap_or("").to_string();
            let (mut w, mut h) = self.box_of(id);
            // Without a known size the tile is just big enough for its words.
            if w < 16.0 || h < 16.0 {
                w = w.max((alt.chars().count() as f32 * 7.0 + 16.0).clamp(24.0, 240.0));
                h = h.max(24.0);
            }
            let svg = pictures::missing_tile(w, h, &alt, &self.look.family);
            if let Some(image) = self.doc.svg_picture(svg.as_bytes()) {
                tiles.push((id, image));
            }
        }
        if !tiles.is_empty() {
            for (id, image) in tiles {
                self.doc.set_node_image(id, image);
            }
            self.layout();
        }
    }

    /// How well it is laid out, in numbers.
    pub fn measure(&self) -> Measured {
        measure::measure(&self.doc, self.size, self.look.scale)
    }

    /// Tracking pictures left out.
    pub fn blocked(&self) -> u32 {
        self.blocked
    }

    /// Draws the part of the page whose top left corner is (`x`, `y`) in physical pixels.
    pub fn paint(&mut self, target: &mut [u8], width: u16, height: u16, x: f32, y: f32) {
        if width == 0 || height == 0 || target.len() != usize::from(width) * usize::from(height) * 4 {
            return;
        }
        if self.deep {
            on_big_stack(|| self.draw(target, width, height, x, y));
        } else {
            self.draw(target, width, height, x, y);
        }
    }

    fn draw(&mut self, target: &mut [u8], width: u16, height: u16, x: f32, y: f32) {
        let [r, g, b, a] = self.backdrop();
        let (w, h) = (u32::from(width), u32::from(height));
        let (_, _, renderer) = match &mut self.renderer {
            Some(cached) if (cached.0, cached.1) == (width, height) => cached,
            slot => slot.insert((width, height, VelloCpuImageRenderer::new(w, h))),
        };
        renderer.reset();
        let doc = &self.doc;
        renderer.render(
            |scene| {
                let all = kurbo::Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
                let colour = peniko::Color::from_rgba8(r, g, b, a);
                scene.fill(peniko::Fill::NonZero, kurbo::Affine::IDENTITY, colour, None, &all, AntiAliasing::Enabled);
                blitz_paint::paint_part(scene, doc, w, h, f64::from(x), f64::from(y));
            },
            target,
        );
    }

    /// Changes whenever a repaint would look different.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn link_at(&self, x: f32, y: f32) -> Option<String> {
        interact::link_at(&self.doc, x, y)
    }

    pub fn picture_at(&self, x: f32, y: f32) -> Option<String> {
        interact::picture_at(&self.doc, x, y)
    }

    pub fn text_at(&self, x: f32, y: f32) -> bool {
        self.doc.hit(x, y).is_some_and(|hit| hit.is_text)
    }

    pub fn select(&mut self, from: (f32, f32), to: (f32, f32)) {
        interact::select(&mut self.doc, from, to);
        self.version += 1;
    }

    pub fn select_word(&mut self, at: (f32, f32)) {
        interact::select_word(&mut self.doc, at);
        self.version += 1;
    }

    pub fn select_all(&mut self) {
        interact::select_all(&mut self.doc);
        self.version += 1;
    }

    pub fn clear_selection(&mut self) {
        self.doc.clear_text_selection();
        self.version += 1;
    }

    pub fn selected(&self) -> Option<String> {
        self.doc.get_selected_text()
    }

    /// Whether quoted history is folded away.
    pub fn folded(&self) -> bool {
        !self.folded.is_empty()
    }

    pub fn unfold(&mut self) {
        on_big_stack(|| {
            let mut mutator = self.doc.mutate();
            for id in self.folded.drain(..) {
                mutator.clear_attribute(id, QualName::new(None, ns!(), quiet::FOLD.into()));
            }
            drop(mutator);
            self.layout();
            self.give_inline();
        });
    }

    /// All visible text, for screen readers.
    pub fn text(&self) -> String {
        on_big_stack_ref(self, |page| interact::text(&page.doc))
    }
}

/// As [`on_big_stack`], for work that only reads the page.
fn on_big_stack_ref<T: Send>(page: &Page, work: impl FnOnce(&Page) -> T + Send) -> T {
    struct Lent<'a>(&'a Page);
    // SAFETY: the calling thread waits for the other one, so only one of them uses the page.
    unsafe impl Send for Lent<'_> {}
    impl<'a> Lent<'a> {
        fn get(self) -> &'a Page {
            self.0
        }
    }
    let lent = Lent(page);
    on_big_stack(move || work(lent.get()))
}

fn viewport(look: &Look, keep_light: bool) -> Viewport {
    let scale = look.scale.clamp(0.1, 8.0);
    let width = (look.width.clamp(50.0, 8000.0) * scale) as u32;
    let scheme = if look.dark && !keep_light { ColorScheme::Dark } else { ColorScheme::Light };
    Viewport::new(width, (VIEW_HEIGHT * scale) as u32, scale, scheme)
}

/// Safe html for quoting a mail in an answer: no scripts, forms or loads of style, no event
/// handlers, styles left inline.
pub fn clean(html: &str) -> String {
    let mut tree = parse::parse(html);
    clean::clean(&mut tree);
    let mut out = String::new();
    clean::write(&tree, 0, &mut out);
    out
}
