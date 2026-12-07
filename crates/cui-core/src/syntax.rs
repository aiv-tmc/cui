//! Source-preserving syntax tree for declarative CUI documents.
//!
//! This layer intentionally does not construct runtime widgets. It retains
//! element names, attributes, text, and byte spans so later compiler passes
//! (components, imports, styles) can operate without lossy string rewriting.
use std::collections::BTreeMap;
use std::fmt;

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 128;
const MAX_NODES: usize = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourceSpan { pub start: usize, pub end: usize }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute { pub value: String, pub span: SourceSpan }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind { Element(ElementNode), Text(String) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node { pub kind: NodeKind, pub span: SourceSpan }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElementNode {
    pub name: String,
    pub attributes: BTreeMap<String, Attribute>,
    pub children: Vec<Node>,
    pub open_span: SourceSpan,
    pub close_span: Option<SourceSpan>,
}

impl ElementNode {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.get(name).map(|a| a.value.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxDocument { pub root: Node }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxError { pub offset: usize, pub line: usize, pub column: usize, pub message: String }
impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CUI syntax error at {}:{} (byte {}): {}", self.line, self.column, self.offset, self.message)
    }
}
impl std::error::Error for SyntaxError {}

impl SyntaxDocument {
    /// Parse one source-preserving root node. Unknown element names are allowed
    /// here: semantic passes decide whether a name is a builtin or component.
    pub fn parse(source: &str) -> Result<Self, SyntaxError> {
        if source.len() > MAX_BYTES { return Err(error(source, 0, format!("source exceeds {MAX_BYTES} byte limit"))); }
        let mut p = Parser { source, pos: 0, nodes: 0 };
        p.space_and_comments()?;
        let root = p.node(1)?;
        p.space_and_comments()?;
        if p.pos != source.len() { return Err(p.err("unexpected content after root element")); }
        Ok(Self { root })
    }
}

struct Parser<'a> { source: &'a str, pos: usize, nodes: usize }
impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str { &self.source[self.pos..] }
    fn peek(&self) -> Option<u8> { self.source.as_bytes().get(self.pos).copied() }
    fn err(&self, msg: impl Into<String>) -> SyntaxError { error(self.source, self.pos, msg) }
    fn ws(&mut self) { while self.peek().is_some_and(|b| b.is_ascii_whitespace()) { self.pos += 1; } }
    fn comments(&mut self) -> Result<(), SyntaxError> {
        while self.rest().starts_with("<!--") {
            let Some(end) = self.rest().find("-->") else { return Err(self.err("unterminated comment")); };
            self.pos += end + 3;
        }
        Ok(())
    }
    fn space_and_comments(&mut self) -> Result<(), SyntaxError> {
        loop {
            self.ws();
            if self.rest().starts_with("<!--") { self.comments()?; }
            else { return Ok(()); }
        }
    }
    fn ident(&mut self) -> Result<String, SyntaxError> {
        let start = self.pos;
        while self.peek().is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.')) { self.pos += 1; }
        if start == self.pos { return Err(self.err("expected identifier")); }
        Ok(self.source[start..self.pos].to_owned())
    }
    fn node(&mut self, depth: usize) -> Result<Node, SyntaxError> {
        if depth > MAX_DEPTH { return Err(self.err(format!("nesting exceeds {MAX_DEPTH} levels"))); }
        self.nodes += 1;
        if self.nodes > MAX_NODES { return Err(self.err(format!("source exceeds {MAX_NODES} nodes"))); }
        if self.peek() != Some(b'<') { return Err(self.err("expected element")); }
        let start = self.pos;
        self.pos += 1;
        if self.peek() == Some(b'/') { return Err(self.err("unexpected closing tag")); }
        let name = self.ident()?;
        let mut attrs = BTreeMap::new();
        loop {
            self.ws();
            match self.peek() {
                Some(b'>') => { self.pos += 1; break; }
                Some(b'/') if self.rest().starts_with("/>") => {
                    self.pos += 2;
                    let end = self.pos;
                    return Ok(Node { kind: NodeKind::Element(ElementNode { name, attributes: attrs, children: Vec::new(), open_span: SourceSpan { start, end }, close_span: None }), span: SourceSpan { start, end } });
                }
                None => return Err(self.err("unterminated opening tag")),
                _ => {
                    let attr_start = self.pos;
                    let key = self.ident()?;
                    self.ws();
                    if self.peek() != Some(b'=') { return Err(self.err("expected '=' after attribute name")); }
                    self.pos += 1; self.ws();
                    let quote = self.peek().ok_or_else(|| self.err("expected quoted attribute value"))?;
                    if quote != b'\'' && quote != b'"' { return Err(self.err("attribute values must be quoted")); }
                    self.pos += 1;
                    let value_start = self.pos;
                    while self.peek().is_some_and(|b| b != quote) { self.pos += 1; }
                    if self.peek().is_none() { return Err(self.err("unterminated attribute value")); }
                    let value = decode_entities(self.source, value_start, self.pos)?;
                    self.pos += 1;
                    if attrs.insert(key.clone(), Attribute { value, span: SourceSpan { start: attr_start, end: self.pos } }).is_some() { return Err(self.err(format!("duplicate attribute '{key}'"))); }
                }
            }
        }
        let open_end = self.pos;
        let mut children = Vec::new();
        loop {
            self.comments()?;
            if self.rest().starts_with("</") {
                let close_start = self.pos;
                self.pos += 2;
                let closing = self.ident()?;
                self.ws();
                if self.peek() != Some(b'>') { return Err(self.err("expected '>' after closing tag")); }
                self.pos += 1;
                if closing != name { return Err(self.err(format!("closing tag </{closing}> does not match <{name}>"))); }
                let end = self.pos;
                return Ok(Node { kind: NodeKind::Element(ElementNode { name, attributes: attrs, children, open_span: SourceSpan { start, end: open_end }, close_span: Some(SourceSpan { start: close_start, end }) }), span: SourceSpan { start, end } });
            }
            if self.peek().is_none() { return Err(self.err(format!("missing closing tag for <{name}>"))); }
            if self.peek() == Some(b'<') { children.push(self.node(depth + 1)?); }
            else {
                let text_start = self.pos;
                while self.peek().is_some_and(|b| b != b'<') { self.pos += 1; }
                let value = decode_entities(self.source, text_start, self.pos)?;
                if !value.is_empty() { self.nodes += 1; if self.nodes > MAX_NODES { return Err(self.err("source node limit exceeded")); } children.push(Node { kind: NodeKind::Text(value), span: SourceSpan { start: text_start, end: self.pos } }); }
            }
        }
    }
}

fn error(source: &str, offset: usize, message: impl Into<String>) -> SyntaxError {
    let requested = offset.min(source.len());
    let safe = if source.is_char_boundary(requested) {
        requested
    } else {
        source.char_indices().map(|(i, _)| i).take_while(|i| *i < requested).last().unwrap_or(0)
    };
    let prefix = &source[..safe];
    SyntaxError { offset, line: prefix.bytes().filter(|b| *b == b'\n').count() + 1, column: prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1, message: message.into() }
}

fn decode_entities(source: &str, base: usize, end: usize) -> Result<String, SyntaxError> {
    let input = &source[base..end];
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(relative) = input[cursor..].find('&') {
        let amp = cursor + relative;
        out.push_str(&input[cursor..amp]);
        let entity = &input[amp..];
        let Some(end) = entity.find(';') else { return Err(error(source, base + amp, "unterminated entity reference")); };
        let token = &entity[1..end];
        let decoded = match token {
            "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'',
            _ if token.starts_with("#x") => u32::from_str_radix(&token[2..], 16).ok().and_then(char::from_u32)
                .ok_or_else(|| error(source, base + amp, format!("invalid character entity '&{token};'")))?,
            _ if token.starts_with('#') => token[1..].parse::<u32>().ok().and_then(char::from_u32)
                .ok_or_else(|| error(source, base + amp, format!("invalid character entity '&{token};'")))?,
            _ => return Err(error(source, base + amp, format!("unknown entity '&{token};'"))),
        };
        out.push(decoded);
        cursor = amp + end + 1;
    }
    out.push_str(&input[cursor..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_unknown_component_syntax_and_spans() {
        let source = "<Component name='Card'><Text>Hi &#x1F44B;</Text></Component>";
        let doc = SyntaxDocument::parse(source).unwrap();
        let NodeKind::Element(root) = doc.root.kind else { panic!() };
        assert_eq!(root.name, "Component");
        assert_eq!(root.attribute("name"), Some("Card"));
        assert_eq!(&source[root.open_span.start..root.open_span.end], "<Component name='Card'>");
        let NodeKind::Element(text) = &root.children[0].kind else { panic!() };
        assert!(matches!(&text.children[0].kind, NodeKind::Text(s) if s == "Hi 👋"));
    }
    #[test]
    fn rejects_unknown_entities_and_mismatched_tags() {
        assert!(SyntaxDocument::parse("<Text>&bogus;</Text>").is_err());
        assert!(SyntaxDocument::parse("<A></B>").is_err());
    }
    #[test]
    fn retains_unicode_source_coordinates() {
        let e = SyntaxDocument::parse("<A>λ</Wrong>").unwrap_err();
        assert_eq!(e.line, 1);
        assert!(e.column > 1);
    }
}
