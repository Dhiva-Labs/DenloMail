//! Reads a mail's html into a small tree of our own, with hard limits, so that everything after
//! this can trust its size and depth.

use std::borrow::Cow;
use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeBuilder, TreeSink};
use html5ever::{Attribute, LocalName, Namespace, QualName, local_name, ns};

/// Bytes of html that are read.
const MAX_HTML: usize = 3_000_000;
/// Open elements beyond this are flattened.
pub const MAX_DEPTH: usize = 200;
/// Elements and texts in one mail.
const MAX_NODES: usize = 60_000;
/// Attributes on one tag; the parser compares each with all earlier ones.
const MAX_ATTRS: usize = 100;
/// Formatting elements left open, which the parser re-creates again and again.
const MAX_LEAKED: usize = 64;

pub enum Kind {
    Root,
    Element { name: QualName, attrs: Vec<Attribute> },
    Text(String),
}

pub struct Node {
    pub parent: usize,
    pub children: Vec<usize>,
    pub kind: Kind,
}

/// The nodes of a mail; index 0 is the root.
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    pub fn new() -> Tree {
        Tree { nodes: vec![Node { parent: 0, children: Vec::new(), kind: Kind::Root }] }
    }

    fn add(&mut self, kind: Kind) -> usize {
        self.nodes.push(Node { parent: usize::MAX, children: Vec::new(), kind });
        self.nodes.len() - 1
    }

    pub fn element(&mut self, parent: usize, name: LocalName, attrs: &[(&str, &str)]) -> usize {
        let attrs = attrs.iter().map(|(k, v)| attribute(k, v)).collect();
        let id = self.add(Kind::Element { name: QualName::new(None, ns!(html), name), attrs });
        self.append(parent, id);
        id
    }

    pub fn text(&mut self, parent: usize, text: &str) {
        let id = self.add(Kind::Text(text.to_string()));
        self.append(parent, id);
    }

    pub fn append(&mut self, parent: usize, child: usize) {
        self.detach(child);
        self.nodes[child].parent = parent;
        self.nodes[parent].children.push(child);
    }

    pub fn detach(&mut self, id: usize) {
        let parent = self.nodes[id].parent;
        if parent != usize::MAX && id != 0 {
            self.nodes[parent].children.retain(|&c| c != id);
            self.nodes[id].parent = usize::MAX;
        }
    }

    pub fn tag(&self, id: usize) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { name, .. } => Some(&name.local),
            _ => None,
        }
    }

    pub fn attr(&self, id: usize, key: &str) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { attrs, .. } => attrs.iter().find(|a| &*a.name.local == key).map(|a| &*a.value),
            _ => None,
        }
    }

    pub fn set_attr(&mut self, id: usize, key: &str, value: &str) {
        if let Kind::Element { attrs, .. } = &mut self.nodes[id].kind {
            attrs.retain(|a| &*a.name.local != key);
            attrs.push(attribute(key, value));
        }
    }

    /// Every node under `from` (itself included) in document order.
    pub fn walk(&self, from: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![from];
        while let Some(id) = stack.pop() {
            out.push(id);
            stack.extend(self.nodes[id].children.iter().rev());
        }
        out
    }

    pub fn find(&self, tag: &str) -> Option<usize> {
        self.walk(0).into_iter().find(|&i| self.tag(i) == Some(tag))
    }

    /// The text under `id`, at most `limit` bytes of it.
    pub fn text_of(&self, id: usize, limit: usize) -> String {
        let mut out = String::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            if let Kind::Text(t) = &self.nodes[id].kind {
                out.push_str(t);
                if out.len() >= limit {
                    break;
                }
            }
            stack.extend(self.nodes[id].children.iter().rev());
        }
        out
    }
}

fn attribute(key: &str, value: &str) -> Attribute {
    Attribute { name: QualName::new(None, ns!(), LocalName::from(key)), value: StrTendril::from(value) }
}

#[derive(Debug)]
struct Name(Namespace, LocalName);

impl html5ever::interface::ElemName for Name {
    fn ns(&self) -> &Namespace {
        &self.0
    }
    fn local_name(&self) -> &LocalName {
        &self.1
    }
}

/// Lets html5ever build into a [`Tree`].
struct Sink(RefCell<Tree>);

impl TreeSink for Sink {
    type Handle = usize;
    type Output = ();
    type ElemName<'a> = Name;

    fn finish(self) {}
    fn parse_error(&self, _: Cow<'static, str>) {}
    fn get_document(&self) -> usize {
        0
    }
    fn elem_name<'a>(&'a self, target: &'a usize) -> Name {
        match &self.0.borrow().nodes[*target].kind {
            Kind::Element { name, .. } => Name(name.ns.clone(), name.local.clone()),
            // The parser only asks for names of elements.
            _ => Name(ns!(), local_name!("")),
        }
    }
    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _: ElementFlags) -> usize {
        self.0.borrow_mut().add(Kind::Element { name, attrs })
    }
    fn create_comment(&self, _: StrTendril) -> usize {
        self.0.borrow_mut().add(Kind::Text(String::new()))
    }
    fn create_pi(&self, _: StrTendril, _: StrTendril) -> usize {
        self.0.borrow_mut().add(Kind::Text(String::new()))
    }
    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        let mut tree = self.0.borrow_mut();
        match child {
            NodeOrText::AppendNode(id) => tree.append(*parent, id),
            NodeOrText::AppendText(text) => {
                if let Some(&last) = tree.nodes[*parent].children.last()
                    && let Kind::Text(t) = &mut tree.nodes[last].kind
                    && !t.is_empty()
                {
                    t.push_str(&text);
                    return;
                }
                tree.text(*parent, &text);
            }
        }
    }
    fn append_before_sibling(&self, sibling: &usize, new: NodeOrText<usize>) {
        let mut tree = self.0.borrow_mut();
        let id = match new {
            NodeOrText::AppendNode(id) => id,
            NodeOrText::AppendText(text) => tree.add(Kind::Text(text.to_string())),
        };
        tree.detach(id);
        let parent = tree.nodes[*sibling].parent;
        if parent == usize::MAX {
            return;
        }
        let at = tree.nodes[parent].children.iter().position(|c| c == sibling).unwrap_or(0);
        tree.nodes[parent].children.insert(at, id);
        tree.nodes[id].parent = parent;
    }
    fn append_based_on_parent_node(&self, element: &usize, prev: &usize, child: NodeOrText<usize>) {
        let has_parent = self.0.borrow().nodes[*element].parent != usize::MAX;
        if has_parent { self.append_before_sibling(element, child) } else { self.append(prev, child) }
    }
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    fn get_template_contents(&self, target: &usize) -> usize {
        // Templates are dropped whole by the cleaner, so their contents may stay inside.
        *target
    }
    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn add_attrs_if_missing(&self, target: &usize, add: Vec<Attribute>) {
        if let Kind::Element { attrs, .. } = &mut self.0.borrow_mut().nodes[*target].kind {
            for a in add {
                if attrs.len() < MAX_ATTRS && !attrs.iter().any(|x| x.name == a.name) {
                    attrs.push(a);
                }
            }
        }
    }
    fn remove_from_parent(&self, target: &usize) {
        self.0.borrow_mut().detach(*target);
    }
    fn reparent_children(&self, old: &usize, new: &usize) {
        let mut tree = self.0.borrow_mut();
        let children = std::mem::take(&mut tree.nodes[*old].children);
        for &c in &children {
            tree.nodes[c].parent = *new;
        }
        tree.nodes[*new].children.extend(children);
    }
}

/// Stands between tokenizer and tree builder and holds back what would make the builder slow.
struct Limit {
    builder: TreeBuilder<usize, Sink>,
    open: RefCell<Open>,
}

#[derive(Default)]
struct Open {
    tags: Vec<LocalName>,
    leaked: usize,
    full: bool,
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
            | "param"
    )
}

fn is_raw(name: &str) -> bool {
    matches!(
        name,
        "script"
            | "style"
            | "textarea"
            | "title"
            | "xmp"
            | "iframe"
            | "noembed"
            | "noframes"
            | "plaintext"
            | "html"
            | "head"
            | "body"
    )
}

fn is_formatting(name: &str) -> bool {
    matches!(
        name,
        "a" | "b" | "big" | "code" | "em" | "font" | "i" | "nobr" | "s" | "small" | "strike" | "strong" | "tt" | "u"
    )
}

impl Limit {
    /// Whether the builder should see this token.
    fn admit(&self, token: &Token) -> bool {
        let mut open = self.open.borrow_mut();
        if open.full {
            return matches!(token, Token::EOFToken);
        }
        let Token::TagToken(tag) = token else { return true };
        let name = &tag.name;
        match tag.kind {
            TagKind::StartTag => {
                if is_raw(name) || is_void(name) || tag.self_closing {
                    return true;
                }
                // Tags that close their own kind don't nest.
                if matches!(&**name, "p" | "li" | "tr" | "td" | "th" | "option" | "dt" | "dd")
                    && open.tags.last() == Some(name)
                {
                    open.tags.pop();
                }
                if open.tags.len() >= MAX_DEPTH || (open.leaked > MAX_LEAKED && is_formatting(name)) {
                    return false;
                }
                open.tags.push(name.clone());
                true
            }
            TagKind::EndTag => {
                if let Some(at) = open.tags.iter().rposition(|t| t == name) {
                    open.leaked += open.tags[at + 1..].iter().filter(|t| is_formatting(t)).count();
                    open.tags.truncate(at);
                }
                true
            }
        }
    }
}

impl TokenSink for Limit {
    type Handle = usize;

    fn process_token(&self, token: Token, line: u64) -> TokenSinkResult<usize> {
        if !self.admit(&token) {
            return TokenSinkResult::Continue;
        }
        let result = self.builder.process_token(token, line);
        if self.builder.sink.0.borrow().nodes.len() >= MAX_NODES {
            self.open.borrow_mut().full = true;
        }
        result
    }
    fn end(&self) {
        self.builder.end();
    }
    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.builder.adjusted_current_node_present_but_not_in_html_namespace()
    }
}

/// Cuts tags with absurdly many attributes short, before the tokenizer sees them.
fn trim_tags(html: &str) -> Cow<'_, str> {
    let bytes = html.as_bytes();
    let mut out = String::new();
    let (mut copied, mut i) = (0, 0);
    while i + 1 < bytes.len() {
        if bytes[i] != b'<' || !bytes[i + 1].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let (mut words, mut quote, mut j, mut cut) = (0, 0u8, i + 1, None);
        while j < bytes.len() {
            let b = bytes[j];
            if quote != 0 {
                if b == quote {
                    quote = 0;
                    words += 1;
                }
            } else if b == b'>' {
                break;
            } else if (b == b'"' || b == b'\'') && bytes[j - 1] == b'=' {
                quote = b;
            } else if (b.is_ascii_whitespace() || b == b'/') && !bytes[j - 1].is_ascii_whitespace() {
                words += 1;
            }
            if words > MAX_ATTRS && cut.is_none() && quote == 0 && b.is_ascii() {
                cut = Some(j);
            }
            j += 1;
        }
        if let Some(cut) = cut {
            out.push_str(&html[copied..cut]);
            copied = j;
        }
        i = j;
    }
    if copied == 0 {
        return Cow::Borrowed(html);
    }
    out.push_str(&html[copied..]);
    Cow::Owned(out)
}

fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub fn parse(html: &str) -> Tree {
    let html = trim_tags(cut(html, MAX_HTML));
    let options =
        html5ever::tree_builder::TreeBuilderOpts { scripting_enabled: false, drop_doctype: true, ..Default::default() };
    let builder = TreeBuilder::new(Sink(RefCell::new(Tree::new())), options);
    let tokenizer = Tokenizer::new(Limit { builder, open: Default::default() }, Default::default());
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(&*html));
    // The tokenizer pauses at each script end tag; go on until the input is used up.
    while !input.is_empty() {
        let _ = tokenizer.feed(&input);
    }
    tokenizer.end();
    let mut tree = tokenizer.sink.builder.sink.0.into_inner();
    flatten(&mut tree);
    tree
}

/// The parser can still nest deeper than the tokens said (foster parenting, re-opened tags).
fn flatten(tree: &mut Tree) {
    let mut stack = vec![(0, 0)];
    while let Some((id, depth)) = stack.pop() {
        if depth == MAX_DEPTH {
            let below: Vec<usize> = tree.walk(id).into_iter().skip(1).collect();
            tree.nodes[id].children.clear();
            for child in below {
                tree.nodes[child].children.clear();
                tree.nodes[child].parent = id;
                tree.nodes[id].children.push(child);
            }
            continue;
        }
        stack.extend(tree.nodes[id].children.iter().map(|&c| (c, depth + 1)));
    }
}

pub fn is_html_space(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_whitespace() || c == '\u{a0}' || c == '\u{200c}' || c == '\u{34f}')
}

/// The html namespace's local name for a tag written out in our own code.
pub fn name(tag: &str) -> LocalName {
    match tag {
        "div" => local_name!("div"),
        "a" => local_name!("a"),
        "br" => local_name!("br"),
        "blockquote" => local_name!("blockquote"),
        other => LocalName::from(other),
    }
}
