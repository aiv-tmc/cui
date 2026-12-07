//! Declarative CUI document parser.
//!
//! CUI documents are deliberately markup-only: they describe structure and
//! presentation, while applications retain ownership of state and side effects.
//! Hosts may read `.cui` files and pass their UTF-8 contents to `UiDocument::parse`;
//! the core itself performs no filesystem or network I/O.

use std::collections::BTreeMap;
use std::fmt;

use crate::{AccessibilityRole, Align, Axis, Color, Element, ImageFit, Insets, Justify, Layout,
    Semantics, Style, Ui, Widget, WidgetId};
use crate::style::StyleContext;

const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;
const MAX_DOCUMENT_DEPTH: usize = 128;
const MAX_DOCUMENT_NODES: u64 = 100_000;

#[derive(Clone, Debug)]
pub struct UiDocument {
    pub root: Element,
    /// Optional stable names declared with `key="..."`.
    pub keys: BTreeMap<String, WidgetId>,
    /// Host/application action names declared with `on-click="..."`.
    pub actions: BTreeMap<WidgetId, String>,
    /// Original syntax span for each runtime widget produced by AST lowering.
    pub source_map: BTreeMap<WidgetId, crate::syntax::SourceSpan>,
}

impl UiDocument {
    /// Parses one root element from a UTF-8 CUI markup document.
    pub fn parse(source: &str) -> Result<Self, DocumentError> {
        Self::parse_with_style_context(source).map(|(document, _)| document)
    }

    /// Parses a document and extracts selector metadata (`class` and `data-*`)
    /// without adding fields to the public `UiDocument` representation.
    pub fn parse_with_style_context(source: &str) -> Result<(Self, StyleContext), DocumentError> {
        if source.len() > MAX_DOCUMENT_BYTES {
            return Err(DocumentError::at(source, 0, format!("document exceeds the {} byte limit", MAX_DOCUMENT_BYTES)));
        }
        let mut parser = Parser { source, offset: 0, next_id: 1, keys: BTreeMap::new(), actions: BTreeMap::new(), style_context: StyleContext::default() };
        parser.skip_space_and_comments()?;
        let root = parser.element(1)?;
        parser.skip_space_and_comments()?;
        if parser.offset != source.len() {
            return Err(parser.error("unexpected content after the root element"));
        }
        let context = parser.style_context;
        Ok((Self { root, keys: parser.keys, actions: parser.actions, source_map: BTreeMap::new() }, context))
    }

    /// Lowers a source-preserving syntax tree directly into the runtime element model.
    /// This avoids serializing expanded component trees back into markup and reparsing them.
    pub(crate) fn from_syntax(document: &crate::syntax::SyntaxDocument, source_text: &str) -> Result<Self, DocumentError> {
        fn lower(node: &crate::syntax::Node, parser: &mut Parser<'_>, source_map: &mut BTreeMap<WidgetId, crate::syntax::SourceSpan>, depth: usize) -> Result<Element, DocumentError> {
            if depth > MAX_DOCUMENT_DEPTH {
                return Err(DocumentError::at(parser.source, node.span.start, format!("document nesting exceeds the {MAX_DOCUMENT_DEPTH} level limit")));
            }
            if parser.next_id > MAX_DOCUMENT_NODES {
                return Err(DocumentError::at(parser.source, node.span.start, format!("document exceeds the {MAX_DOCUMENT_NODES} element limit")));
            }
            let crate::syntax::NodeKind::Element(source) = &node.kind else {
                return Err(DocumentError::at(parser.source, node.span.start, "text node cannot be used as the document root"));
            };
            let id = WidgetId(parser.next_id);
            parser.next_id = parser.next_id.saturating_add(1);
            let attrs: BTreeMap<String, String> = source.attributes.iter()
                .map(|(key, value)| (key.clone(), value.value.clone())).collect();
            if let Some(key) = attrs.get("key") {
                if key.trim().is_empty() { return Err(DocumentError::at(parser.source, node.span.start, "key cannot be empty")); }
                if parser.keys.insert(key.clone(), id).is_some() {
                    return Err(DocumentError::at(parser.source, node.span.start, format!("duplicate key '{key}'")));
                }
            }
            if let Some(action) = attrs.get("on-click") {
                if action.trim().is_empty() { return Err(DocumentError::at(parser.source, node.span.start, "on-click cannot be empty")); }
                parser.actions.insert(id, action.clone());
            }
            let mut text = String::new();
            let mut children = Vec::new();
            for child in &source.children {
                match &child.kind {
                    crate::syntax::NodeKind::Text(value) => text.push_str(value),
                    crate::syntax::NodeKind::Element(_) => children.push(lower(child, parser, source_map, depth + 1)?),
                }
            }
            let tag = ParsedTag { name: source.name.clone(), attrs, self_closing: source.children.is_empty() };
            source_map.insert(id, node.span);
            parser.offset = node.span.start;
            parser.build_element(tag, id, text, children)
        }
        let mut parser = Parser { source: source_text, offset: 0, next_id: 1, keys: BTreeMap::new(), actions: BTreeMap::new(), style_context: StyleContext::default() };
        let mut source_map = BTreeMap::new();
        let root = lower(&document.root, &mut parser, &mut source_map, 1)?;
        Ok(Self { root, keys: parser.keys, actions: parser.actions, source_map })
    }

    /// Creates a document from a programmatically constructed element tree.
    /// Both declarative and embedded interfaces therefore enter the same `Ui` runtime.
    pub fn from_element(root: Element) -> Self {
        Self { root, keys: BTreeMap::new(), actions: BTreeMap::new(), source_map: BTreeMap::new() }
    }

    pub fn into_ui(self) -> Ui { Ui::new(self.root) }

    /// Creates the complete declarative runtime, preserving named event handlers.
    pub fn into_runtime(self) -> DocumentRuntime {
        DocumentRuntime { ui: Ui::new(self.root), keys: self.keys, actions: self.actions, source_map: self.source_map, source_identity: None, source_index: None }
    }

    /// Creates a runtime whose source map is qualified by a host-provided canonical file identity.
    /// `source` must be the exact UTF-8 text used to compile this document.
    pub fn into_runtime_with_source(self, identity: impl Into<String>, source: &str) -> DocumentRuntime {
        DocumentRuntime {
            ui: Ui::new(self.root), keys: self.keys, actions: self.actions, source_map: self.source_map,
            source_identity: Some(identity.into()), source_index: Some(crate::source::SourceIndex::new(source)),
        }
    }

    pub fn action_for(&self, id: WidgetId) -> Option<&str> {
        self.actions.get(&id).map(String::as_str)
    }

    pub fn widget_id(&self, key: &str) -> Option<WidgetId> { self.keys.get(key).copied() }
}

/// Event produced by the shared CUI interaction engine, optionally associated
/// with a declarative handler name for the application to execute.
#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeAction {
    pub action: crate::Action,
    pub handler: Option<String>,
}

/// Runtime shared by file-based and embedded interfaces.
#[derive(Clone, Debug)]
pub struct DocumentRuntime {
    pub ui: Ui,
    keys: BTreeMap<String, WidgetId>,
    actions: BTreeMap<WidgetId, String>,
    source_map: BTreeMap<WidgetId, crate::syntax::SourceSpan>,
    source_identity: Option<String>,
    source_index: Option<crate::source::SourceIndex>,
}
impl DocumentRuntime {
    pub fn layout(&mut self, bounds: crate::Rect) -> crate::DrawList { self.ui.layout(bounds) }
    pub fn dispatch(&mut self, event: crate::InputEvent) -> Vec<RuntimeAction> {
        self.ui.dispatch(event).into_iter().map(|action| {
            // `on-click` is the only declarative event in this first parser slice.
            // Value-change and focus actions remain visible to the app but do not
            // accidentally invoke a click handler.
            let id = match &action { crate::Action::Clicked(id) => Some(*id), _ => None };
            RuntimeAction { handler: id.and_then(|id| self.actions.get(&id).cloned()), action }
        }).collect()
    }
    pub fn widget_id(&self, key: &str) -> Option<WidgetId> { self.keys.get(key).copied() }
    pub fn handler(&self, id: WidgetId) -> Option<&str> { self.actions.get(&id).map(String::as_str) }
    /// Returns the source byte span associated with a declaratively compiled widget.
    /// Documents built with `UiDocument::parse` or `from_element` may not have spans.
    pub fn source_span(&self, id: WidgetId) -> Option<crate::syntax::SourceSpan> { self.source_map.get(&id).copied() }
    /// Returns the canonical source identity attached by `into_runtime_with_source`.
    pub fn source_identity(&self) -> Option<&str> { self.source_identity.as_deref() }

    /// Resolves a widget's original syntax span to a path-qualified source range.
    /// Returns `None` for legacy runtimes or spans that do not belong to the supplied source.
    pub fn source_origin(&self, id: WidgetId) -> Option<crate::source::SourceOrigin> {
        let path = self.source_identity.as_ref()?;
        let span = self.source_span(id)?;
        let range = self.source_index.as_ref()?.locate_span(span)?;
        Some(crate::source::SourceOrigin { path: path.clone(), range })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentError {
    /// Zero-based UTF-8 byte offset in the original source.
    pub offset: usize,
    /// One-based source line.
    pub line: usize,
    /// One-based Unicode character column.
    pub column: usize,
    pub message: String,
}
impl DocumentError {
    fn at(source: &str, offset: usize, message: impl Into<String>) -> Self {
        let offset = offset.min(source.len());
        let safe_offset = source.char_indices().map(|(i, _)| i).take_while(|i| *i <= offset).last().unwrap_or(0);
        let prefix = &source[..safe_offset];
        let line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
        let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        Self { offset, line, column, message: message.into() }
    }
}
impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CUI document error at {}:{} (byte {}): {}", self.line, self.column, self.offset, self.message)
    }
}
impl std::error::Error for DocumentError {}

#[derive(Debug)]
struct ParsedTag { name: String, attrs: BTreeMap<String, String>, self_closing: bool }
struct Parser<'a> {
    source: &'a str,
    offset: usize,
    next_id: u64,
    keys: BTreeMap<String, WidgetId>,
    actions: BTreeMap<WidgetId, String>,
    style_context: StyleContext,
}
impl<'a> Parser<'a> {
    fn error(&self, message: impl Into<String>) -> DocumentError {
        DocumentError::at(self.source, self.offset, message)
    }
    fn rest(&self) -> &'a str { &self.source[self.offset..] }
    fn peek(&self) -> Option<u8> { self.source.as_bytes().get(self.offset).copied() }
    fn bump(&mut self) -> Option<u8> { let b = self.peek()?; self.offset += 1; Some(b) }
    fn skip_ws(&mut self) { while self.peek().is_some_and(|b| b.is_ascii_whitespace()) { self.offset += 1; } }
    fn skip_space_and_comments(&mut self) -> Result<(), DocumentError> {
        self.skip_ws();
        self.skip_comments()
    }
    fn skip_comments(&mut self) -> Result<(), DocumentError> {
        while self.rest().starts_with("<!--") {
            if let Some(end) = self.rest().find("-->") { self.offset += end + 3; }
            else { return Err(self.error("unterminated comment")); }
            while self.peek().is_some_and(|b| b.is_ascii_whitespace()) { self.offset += 1; }
        }
        Ok(())
    }
    fn identifier(&mut self) -> Result<String, DocumentError> {
        let start = self.offset;
        while self.peek().is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b':') { self.offset += 1; }
        if self.offset == start { return Err(self.error("expected an identifier")); }
        Ok(self.source[start..self.offset].to_owned())
    }
    fn tag(&mut self) -> Result<ParsedTag, DocumentError> {
        if self.bump() != Some(b'<') { return Err(self.error("expected '<'")); }
        if self.peek() == Some(b'/') { return Err(self.error("unexpected closing tag")); }
        let name = self.identifier()?;
        let mut attrs = BTreeMap::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'>') => { self.bump(); return Ok(ParsedTag { name, attrs, self_closing: false }); }
                Some(b'/') => {
                    self.bump();
                    if self.bump() != Some(b'>') { return Err(self.error("expected '/>'")); }
                    return Ok(ParsedTag { name, attrs, self_closing: true });
                }
                None => return Err(self.error("unterminated opening tag")),
                _ => {
                    let key = self.identifier()?;
                    self.skip_ws();
                    if self.bump() != Some(b'=') { return Err(self.error("expected '=' after attribute name")); }
                    self.skip_ws();
                    let quote = self.bump().ok_or_else(|| self.error("expected quoted attribute value"))?;
                    if quote != b'\'' && quote != b'"' { return Err(self.error("attribute values must be quoted")); }
                    let start = self.offset;
                    while self.peek().is_some_and(|b| b != quote) { self.offset += 1; }
                    if self.peek().is_none() { return Err(self.error("unterminated attribute value")); }
                    let value = decode_entities(&self.source[start..self.offset]);
                    self.bump();
                    if attrs.insert(key.clone(), value).is_some() { return Err(self.error(format!("duplicate attribute '{key}'"))); }
                }
            }
        }
    }
    fn element(&mut self, depth: usize) -> Result<Element, DocumentError> {
        if depth > MAX_DOCUMENT_DEPTH { return Err(self.error(format!("document nesting exceeds the {MAX_DOCUMENT_DEPTH} level limit"))); }
        if self.next_id > MAX_DOCUMENT_NODES { return Err(self.error(format!("document exceeds the {MAX_DOCUMENT_NODES} element limit"))); }
        self.skip_space_and_comments()?;
        let tag = self.tag()?;
        let id = WidgetId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        if let Some(key) = tag.attrs.get("key") {
            if key.trim().is_empty() { return Err(self.error("key cannot be empty")); }
            if self.keys.insert(key.clone(), id).is_some() { return Err(self.error(format!("duplicate key '{key}'"))); }
        }
        if let Some(action) = tag.attrs.get("on-click") {
            if action.trim().is_empty() { return Err(self.error("on-click cannot be empty")); }
            self.actions.insert(id, action.clone());
        }
        let mut text = String::new();
        let mut children = Vec::new();
        if !tag.self_closing {
            loop {
                self.skip_comments()?;
                if self.rest().starts_with("</") {
                    self.offset += 2;
                    let closing = self.identifier()?;
                    self.skip_ws();
                    if self.bump() != Some(b'>') { return Err(self.error("expected '>' after closing tag")); }
                    if closing != tag.name { return Err(self.error(format!("closing tag </{closing}> does not match <{}>", tag.name))); }
                    break;
                }
                if self.peek().is_none() { return Err(self.error(format!("missing closing tag for <{}>", tag.name))); }
                if self.peek() == Some(b'<') { children.push(self.element(depth + 1)?); }
                else {
                    let start = self.offset;
                    while self.peek().is_some_and(|b| b != b'<') { self.offset += 1; }
                    text.push_str(&decode_entities(&self.source[start..self.offset]));
                }
            }
        }
        self.build_element(tag, id, text, children)
    }
    fn build_element(&mut self, tag: ParsedTag, id: WidgetId, text: String, children: Vec<Element>) -> Result<Element, DocumentError> {
        let a = &tag.attrs;
        if let Some(classes) = a.get("class") {
            self.style_context.set_classes(id, classes.split_ascii_whitespace().filter(|name| !name.is_empty()));
        }
        for (name, value) in a.iter().filter(|(name, _)| name.starts_with("data-") && name.len() > 5) {
            self.style_context.set_attribute(id, &name[5..], value);
        }
        let common = ["key", "on-click", "class", "gap", "padding", "width", "height", "flex", "align", "justify", "axis", "background", "foreground", "border", "border-width", "radius", "opacity", "accessibility-label", "accessibility-description"];
        let specific: &[&str] = match tag.name.as_str() {
            "View" | "Container" | "Column" | "Row" | "Divider" | "Spacer" => &[],
            "Text" | "Label" => &["value", "label", "size", "color"],
            "Button" => &["value", "label", "enabled"],
            "IconButton" => &["value", "label", "enabled", "icon"],
            "Toggle" => &["value", "label", "checked"],
            "TextField" => &["value", "placeholder", "editable"],
            "Slider" => &["value", "min", "max", "step"],
            "Progress" => &["value"],
            "Image" => &["source", "fit"],
            "Video" => &["source"],
            _ => &[],
        };
        for key in a.keys() {
            if !common.contains(&key.as_str()) && !specific.contains(&key.as_str()) && !(key.starts_with("data-") && key.len() > 5) {
                return Err(self.error(format!("unknown attribute '{key}' on <{}>", tag.name)));
            }
        }
        let content = a.get("value").or_else(|| a.get("label")).cloned().unwrap_or_else(|| text.trim().to_owned());
        let widget = match tag.name.as_str() {
            "View" | "Container" | "Column" | "Row" => Widget::Container,
            "Text" | "Label" => Widget::Text { value: content, size: number(a, "size", 16.0, self)?, color: color(a.get("color"), Color::WHITE, self)? },
            "Button" => Widget::Button { label: content, enabled: boolean(a, "enabled", true, self)? },
            "IconButton" => Widget::IconButton { icon: a.get("icon").cloned().unwrap_or_default(), label: content, enabled: boolean(a, "enabled", true, self)? },
            "Toggle" => Widget::Toggle { checked: boolean(a, "checked", false, self)?, label: content },
            "TextField" => Widget::TextField { value: a.get("value").cloned().unwrap_or_default(), placeholder: a.get("placeholder").cloned().unwrap_or_default(), editable: boolean(a, "editable", true, self)? },
            "Slider" => {
                let min = number(a, "min", 0.0, self)?;
                let max = number(a, "max", 1.0, self)?;
                let step = number(a, "step", 0.01, self)?;
                let value = number(a, "value", min, self)?;
                if max <= min { return Err(self.error("slider max must be greater than min")); }
                if step <= 0.0 { return Err(self.error("slider step must be greater than zero")); }
                Widget::Slider { value: value.clamp(min, max), min, max, step }
            },
            "Progress" => Widget::Progress { value: number(a, "value", 0.0, self)?.clamp(0.0, 1.0) },
            "Divider" => Widget::Divider,
            "Image" => Widget::Image { source: a.get("source").cloned().unwrap_or_default(), fit: match a.get("fit").map(String::as_str).unwrap_or("contain") { "cover" => ImageFit::Cover, "fill" => ImageFit::Fill, "contain" => ImageFit::Contain, other => return Err(self.error(format!("unknown image fit '{other}'"))) } },
            "Video" => Widget::Video { source: a.get("source").cloned().unwrap_or_default() },
            "Spacer" => Widget::Spacer,
            other => return Err(self.error(format!("unknown element <{other}>"))),
        };
        let mut element = Element::new(id, widget);
        element.children = children;
        element.layout = Layout {
            axis: match tag.name.as_str() { "Row" => Axis::Horizontal, _ => match a.get("axis").map(String::as_str).unwrap_or("vertical") { "horizontal" => Axis::Horizontal, "vertical" => Axis::Vertical, other => return Err(self.error(format!("unknown axis '{other}'"))) } },
            gap: number(a, "gap", 0.0, self)?,
            padding: insets(a.get("padding"), self)?,
            align: match a.get("align").map(String::as_str).unwrap_or("stretch") { "start" => Align::Start, "center" => Align::Center, "end" => Align::End, "stretch" => Align::Stretch, other => return Err(self.error(format!("unknown align '{other}'"))) },
            justify: match a.get("justify").map(String::as_str).unwrap_or("start") { "start" => Justify::Start, "center" => Justify::Center, "end" => Justify::End, "space-between" => Justify::SpaceBetween, other => return Err(self.error(format!("unknown justify '{other}'"))) },
            width: optional_number(a, "width", self)?, height: optional_number(a, "height", self)?, flex: number(a, "flex", 0.0, self)?,
            offset: crate::Point::default(), scroll: false,
        };
        element.style = Style {
            background: color(a.get("background"), Color::TRANSPARENT, self)?,
            foreground: color(a.get("foreground"), Color::WHITE, self)?,
            border: color(a.get("border"), Color::TRANSPARENT, self)?,
            radius: number(a, "radius", 0.0, self)?,
            border_width: number(a, "border-width", 0.0, self)?,
            opacity: number(a, "opacity", 1.0, self)?.clamp(0.0, 1.0),
            ..Style::default()
        };
        let role = match tag.name.as_str() { "Text" | "Label" => AccessibilityRole::Text, "Button" | "IconButton" => AccessibilityRole::Button, "Toggle" => AccessibilityRole::Checkbox, "Slider" => AccessibilityRole::Slider, "TextField" => AccessibilityRole::TextField, "Image" => AccessibilityRole::Image, "Progress" => AccessibilityRole::Progress, "View" | "Container" | "Column" | "Row" => AccessibilityRole::Group, _ => AccessibilityRole::Generic };
        element.semantics = Semantics { role, label: a.get("accessibility-label").cloned().unwrap_or_else(|| content_label(&element.widget)), description: a.get("accessibility-description").cloned().unwrap_or_default(), disabled: a.get("enabled").is_some_and(|v| v.as_str() == "false") };
        Ok(element)
    }
}

fn content_label(widget: &Widget) -> String {
    match widget { Widget::Text { value, .. } => value.clone(), Widget::Button { label, .. } | Widget::Toggle { label, .. } | Widget::TextField { placeholder: label, .. } => label.clone(), Widget::IconButton { label, .. } => label.clone(), _ => String::new() }
}
fn number(a: &BTreeMap<String, String>, key: &str, default: f32, p: &Parser<'_>) -> Result<f32, DocumentError> {
    match a.get(key) { None => Ok(default), Some(v) => v.parse::<f32>().ok().filter(|n| n.is_finite()).ok_or_else(|| p.error(format!("attribute '{key}' must be a finite number"))) }
}
fn optional_number(a: &BTreeMap<String, String>, key: &str, p: &Parser<'_>) -> Result<Option<f32>, DocumentError> {
    a.get(key).map(|v| v.parse::<f32>().ok().filter(|n| n.is_finite()).ok_or_else(|| p.error(format!("attribute '{key}' must be a finite number")))).transpose()
}
fn boolean(a: &BTreeMap<String, String>, key: &str, default: bool, p: &Parser<'_>) -> Result<bool, DocumentError> {
    match a.get(key).map(String::as_str) { None => Ok(default), Some("true") => Ok(true), Some("false") => Ok(false), Some(_) => Err(p.error(format!("attribute '{key}' must be true or false"))) }
}
fn color(value: Option<&String>, default: Color, p: &Parser<'_>) -> Result<Color, DocumentError> {
    let Some(value) = value else { return Ok(default); };
    let hex = value.strip_prefix('#').ok_or_else(|| p.error("colors must use #RRGGBB or #RRGGBBAA"))?;
    if (hex.len() != 6 && hex.len() != 8) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(p.error("colors must use #RRGGBB or #RRGGBBAA"));
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).map_err(|_| p.error("invalid hexadecimal color"));
    Ok(Color::rgba(channel(0..2)?, channel(2..4)?, channel(4..6)?, if hex.len() == 8 { channel(6..8)? } else { 255 }))
}
fn insets(value: Option<&String>, p: &Parser<'_>) -> Result<Insets, DocumentError> {
    let Some(value) = value else { return Ok(Insets::default()); };
    let values: Result<Vec<f32>, _> = value.split_whitespace().map(str::parse::<f32>).collect();
    let values = values.map_err(|_| p.error("padding must contain one, two, or four finite numbers"))?;
    if values.iter().any(|v| !v.is_finite()) { return Err(p.error("padding values must be finite")); }
    match values.as_slice() { [all] => Ok(Insets::all(*all)), [vertical, horizontal] => Ok(Insets::symmetric(*horizontal, *vertical)), [top, right, bottom, left] => Ok(Insets { top: *top, right: *right, bottom: *bottom, left: *left }), _ => Err(p.error("padding must contain one, two, or four numbers")) }
}
fn decode_entities(input: &str) -> String {
    input.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_nested_document_and_action_bindings() {
        let doc = UiDocument::parse(r##"<Column key="root" gap="8" padding="16"><Text size="24" color="#ffffff">Hello &amp; welcome</Text><Button key="save" on-click="save">Save</Button></Column>"##).unwrap();
        assert_eq!(doc.root.children.len(), 2);
        assert_eq!(doc.widget_id("save"), Some(WidgetId(3)));
        assert_eq!(doc.action_for(WidgetId(3)), Some("save"));
        assert!(matches!(&doc.root.children[0].widget, Widget::Text { value, .. } if value == "Hello & welcome"));
    }
    #[test]
    fn parses_class_and_data_attributes_into_style_context() {
        let (doc, context) = UiDocument::parse_with_style_context(
            "<Column><Button class=\"primary compact\" data-variant=\"danger\" data-role=\"action\">Delete</Button></Column>"
        ).unwrap();
        let button_id = doc.root.children[0].id;
        let node = context.node(button_id).unwrap();
        assert_eq!(node.classes, vec!["primary", "compact"]);
        assert_eq!(node.attributes.get("variant").map(String::as_str), Some("danger"));
        assert_eq!(node.attributes.get("role").map(String::as_str), Some("action"));
    }

    #[test]
    fn rejects_mismatched_tags_and_duplicate_keys() {
        assert!(UiDocument::parse("<Column></Row>").is_err());
        assert!(UiDocument::parse("<Column><Text key=\"x\"/><Text key=\"x\"/></Column>").is_err());
    }
    #[test]
    fn rejects_invalid_numbers_and_unknown_widgets() {
        assert!(UiDocument::parse("<Text size=\"NaN\">x</Text>").is_err());
        assert!(UiDocument::parse("<Canvas/>").is_err());
        assert!(UiDocument::parse(r#"<Slider min="2" max="1"/>"#).is_err());
    }
    #[test]
    fn click_dispatch_resolves_named_handler() {
        let doc = UiDocument::parse("<Button key=\"save\" width=\"120\" height=\"48\" on-click=\"file.save\">Save</Button>").unwrap();
        let mut runtime = doc.into_runtime();
        runtime.layout(crate::Rect::new(0.0, 0.0, 200.0, 100.0));
        runtime.dispatch(crate::InputEvent::PointerDown { position: crate::Point { x: 10.0, y: 10.0 }, button: crate::PointerButton::Primary });
        let actions = runtime.dispatch(crate::InputEvent::PointerUp { position: crate::Point { x: 10.0, y: 10.0 }, button: crate::PointerButton::Primary });
        assert!(actions.iter().any(|event| event.handler.as_deref() == Some("file.save")));
    }


    #[test]
    fn diagnostics_report_one_based_line_and_unicode_column() {
        let error = UiDocument::parse("<Column>\n  <Text>λ</Wrong>\n</Column>").unwrap_err();
        assert_eq!(error.line, 2);
        assert!(error.column > 1);
        assert!(error.to_string().contains("2:"));
    }

    #[test]
    fn rejects_unknown_attributes_with_a_specific_diagnostic() {
        let error = UiDocument::parse("<Button onclick=\"bad\">Run</Button>").unwrap_err();
        assert!(error.message.contains("unknown attribute 'onclick'"));
        assert!(UiDocument::parse("<Button on-click=\"save\">Save</Button>").is_ok());
    }

    #[test]
    fn embedded_and_declarative_trees_share_ui_runtime() {
        let declarative = UiDocument::parse("<Column><Text>hello</Text></Column>").unwrap().into_ui();
        let embedded = UiDocument::from_element(Element::new(WidgetId(1), Widget::Container)).into_ui();
        assert_eq!(declarative.root.children.len(), 1);
        assert!(embedded.root.children.is_empty());
    }
}
