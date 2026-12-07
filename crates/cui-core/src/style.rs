//! Small, deterministic `.cuis` style engine.
//!
//! The first version intentionally supports a bounded CSS-like subset rather
//! than browser CSS: type/id/class/attribute selectors, hover/disabled pseudo
//! states, design tokens, and renderer-neutral visual/layout declarations.
use crate::{Align, Color, DeviceClass, Element, Insets, Justify, Widget, WidgetId};
use std::collections::BTreeMap;
use std::fmt;

const MAX_STYLE_BYTES: usize = 1024 * 1024;
const MAX_RULES: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ElementState { pub hovered: bool }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleError { pub offset: usize, pub message: String }
impl fmt::Display for StyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "style error at byte {}: {}", self.offset, self.message) }
}
impl std::error::Error for StyleError {}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SelectorKind { Any, Container, Text, Button, IconButton, Slider, Toggle, TextField, Progress, Divider, Image, Video, Spacer }
#[derive(Clone, Debug, PartialEq, Eq)]
struct Selector { kind: SelectorKind, id: Option<u64>, classes: Vec<String>, attributes: Vec<(String, Option<String>)>, hover: bool, disabled: bool }
#[derive(Clone, Debug, PartialEq, Eq)]
struct Declaration { property: String, value: String, offset: usize }
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule { selector: Selector, declarations: Vec<Declaration>, media: Option<MediaCondition> }

#[derive(Clone, Debug, Default, PartialEq)]
struct MediaCondition { min_width: Option<f32>, max_width: Option<f32>, min_height: Option<f32>, max_height: Option<f32>, device: Option<DeviceClass> }
// Media bounds are parsed through `parse_number`, which rejects NaN and infinities.
impl Eq for MediaCondition {}
impl MediaCondition { fn matches(&self, env: StyleEnvironment) -> bool { self.min_width.map_or(true, |v| env.width >= v) && self.max_width.map_or(true, |v| env.width <= v) && self.min_height.map_or(true, |v| env.height >= v) && self.max_height.map_or(true, |v| env.height <= v) && self.device.map_or(true, |v| env.device == v) } }

/// Explicit viewport/device inputs for responsive stylesheet evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleEnvironment { pub width: f32, pub height: f32, pub device: DeviceClass }
impl Default for StyleEnvironment { fn default() -> Self { Self { width: 1280.0, height: 800.0, device: DeviceClass::Desktop } } }

/// Parsed stylesheet. Tokens are resolved at application time and may be
/// overridden by later `:tokens` blocks in the same sheet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyleSheet { tokens: BTreeMap<String, String>, rules: Vec<Rule> }

/// Per-element selector metadata kept outside `Element` to preserve its public struct layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyleContext { nodes: BTreeMap<WidgetId, StyleNode> }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyleNode { pub classes: Vec<String>, pub attributes: BTreeMap<String, String> }

impl StyleContext {
    pub fn set_classes(&mut self, id: WidgetId, classes: impl IntoIterator<Item = impl Into<String>>) { self.nodes.entry(id).or_default().classes = classes.into_iter().map(Into::into).collect(); }
    pub fn set_attribute(&mut self, id: WidgetId, name: impl Into<String>, value: impl Into<String>) { self.nodes.entry(id).or_default().attributes.insert(name.into(), value.into()); }
    pub fn node(&self, id: WidgetId) -> Option<&StyleNode> { self.nodes.get(&id) }
}

impl StyleSheet {
    pub fn parse(source: &str) -> Result<Self, StyleError> {
        if source.len() > MAX_STYLE_BYTES { return Err(err(0, "stylesheet exceeds 1 MiB")); }
        let mut sheet = Self::default();
        parse_blocks(source, 0, None, &mut sheet)?;
        Ok(sheet)
    }

    pub fn token(&self, name: &str) -> Option<&str> { self.tokens.get(name).map(String::as_str) }
    pub fn rule_count(&self) -> usize { self.rules.len() }

    /// Apply matching rules using the deterministic specificity/source-order
    /// cascade. The selector model is intentionally bounded and has no hidden
    /// browser state or implicit filesystem/window-system dependencies.
    pub fn apply(&self, root: &mut Element, state: ElementState) -> Result<(), StyleError> {
        self.apply_with_environment(root, state, &StyleContext::default(), StyleEnvironment::default())
    }

    pub fn apply_with_context(&self, root: &mut Element, state: ElementState, context: &StyleContext) -> Result<(), StyleError> {
        self.apply_with_environment(root, state, context, StyleEnvironment::default())
    }

    pub fn apply_with_environment(&self, root: &mut Element, state: ElementState, context: &StyleContext, environment: StyleEnvironment) -> Result<(), StyleError> {
        if !environment.width.is_finite() || !environment.height.is_finite() || environment.width < 0.0 || environment.height < 0.0 { return Err(err(0, "style environment dimensions must be finite and non-negative")); }
        self.apply_node(root, state, context, environment)
    }

    fn apply_node(&self, node: &mut Element, state: ElementState, context: &StyleContext, environment: StyleEnvironment) -> Result<(), StyleError> {
        // CSS-like cascade: lower-specificity rules are applied first; ties
        // retain source order so the later declaration wins deterministically.
        let mut matching: Vec<(usize, &Rule)> = self.rules.iter().enumerate()
            .filter(|(_, rule)| rule.media.as_ref().map_or(true, |media| media.matches(environment)) && matches(&rule.selector, node, state, context.node(node.id))).collect();
        matching.sort_by_key(|(source_order, rule)| (specificity(&rule.selector), *source_order));
        for (_, rule) in matching {
            for declaration in &rule.declarations {
                let value = resolve_token(&declaration.value, &self.tokens, declaration.offset)?;
                apply_declaration(node, &declaration.property, &value, declaration.offset)?;
            }
        }
        for child in &mut node.children { self.apply_node(child, state, context, environment)?; }
        Ok(())
    }
}

fn parse_blocks(source: &str, base: usize, inherited: Option<MediaCondition>, sheet: &mut StyleSheet) -> Result<(), StyleError> {
    let mut cursor = 0;
    while cursor < source.len() {
        cursor = skip_space_and_comments(source, cursor)?;
        if cursor >= source.len() { break; }
        let open = source[cursor..].find('{').map(|n| cursor+n).ok_or_else(|| err(base+cursor, "expected '{'"))?;
        let head = source[cursor..open].trim();
        if head.is_empty() { return Err(err(base+cursor, "empty selector")); }
        let close = matching_brace(source, open)?;
        let body = &source[open+1..close];
        if let Some(query) = head.strip_prefix("@media") {
            let media = merge_media(inherited.clone(), parse_media(query.trim(), base+cursor)?, base+cursor)?;
            parse_blocks(body, base+open+1, Some(media), sheet)?;
        } else if head == ":tokens" {
            if inherited.is_some() { return Err(err(base+cursor, ":tokens cannot be nested inside @media")); }
            for d in parse_declarations(body, base+open+1)? {
                if !d.property.starts_with("--") || d.property.len()<3 { return Err(err(d.offset, "design token names must start with --")); }
                sheet.tokens.insert(d.property, d.value);
            }
        } else {
            let declarations = parse_declarations(body, base+open+1)?;
            validate_declarations(&declarations)?;
            for selector in head.split(',') {
                sheet.rules.push(Rule { selector: parse_selector(selector.trim(), base+cursor)?, declarations: declarations.clone(), media: inherited.clone() });
                if sheet.rules.len()>MAX_RULES { return Err(err(base+cursor, "stylesheet exceeds 4096 rules")); }
            }
        }
        cursor=close+1;
    }
    Ok(())
}
fn matching_brace(source: &str, open: usize) -> Result<usize, StyleError> {
    let b=source.as_bytes(); let mut depth=1usize; let mut i=open+1; let mut comment=false;
    while i<b.len() {
        if comment { if i+1<b.len() && b[i]==b'*' && b[i+1]==b'/' { comment=false; i+=2; continue; } }
        else if i+1<b.len() && b[i]==b'/' && b[i+1]==b'*' { comment=true; i+=2; continue; }
        else if b[i]==b'{' { depth+=1; } else if b[i]==b'}' { depth-=1; if depth==0 { return Ok(i); } }
        i+=1;
    }
    Err(err(open, "unclosed rule block"))
}
fn parse_media(query: &str, offset: usize) -> Result<MediaCondition, StyleError> {
    let mut m=MediaCondition::default();
    for term in query.split("and") {
        let term=term.trim().trim_start_matches('(').trim_end_matches(')').trim();
        let (key,raw)=term.split_once(':').ok_or_else(|| err(offset, "media conditions must use (feature: value)"))?;
        let value=raw.trim().trim_end_matches("px").trim();
        match key.trim() {
            "min-width" => m.min_width=Some(parse_number(value,offset)?), "max-width"=>m.max_width=Some(parse_number(value,offset)?),
            "min-height"=>m.min_height=Some(parse_number(value,offset)?), "max-height"=>m.max_height=Some(parse_number(value,offset)?),
            "device"=>m.device=Some(match value { "desktop"=>DeviceClass::Desktop,"laptop"=>DeviceClass::Laptop,"tablet"=>DeviceClass::Tablet,"phone"=>DeviceClass::Phone,"television"=>DeviceClass::Television,"watch"=>DeviceClass::Watch,"vr"|"vr-headset"=>DeviceClass::VrHeadset,_=>return Err(err(offset,format!("unknown device class '{value}'"))) }),
            other=>return Err(err(offset,format!("unsupported media feature '{other}'"))),
        }
    }
    if m.min_width.zip(m.max_width).is_some_and(|(a,b)|a>b) || m.min_height.zip(m.max_height).is_some_and(|(a,b)|a>b) { return Err(err(offset,"media minimum must not exceed maximum")); }
    Ok(m)
}
fn merge_media(parent: Option<MediaCondition>, child: MediaCondition, offset: usize) -> Result<MediaCondition,StyleError> {
    let Some(mut p)=parent else{return Ok(child)};
    p.min_width=match(p.min_width,child.min_width){(Some(a),Some(b))=>Some(a.max(b)),(a,b)=>a.or(b)};
    p.max_width=match(p.max_width,child.max_width){(Some(a),Some(b))=>Some(a.min(b)),(a,b)=>a.or(b)};
    p.min_height=match(p.min_height,child.min_height){(Some(a),Some(b))=>Some(a.max(b)),(a,b)=>a.or(b)};
    p.max_height=match(p.max_height,child.max_height){(Some(a),Some(b))=>Some(a.min(b)),(a,b)=>a.or(b)};
    if let(Some(a),Some(b))=(p.device,child.device){if a!=b{return Err(err(offset,"nested media device conditions conflict"));}}
    p.device=p.device.or(child.device);
    if p.min_width.zip(p.max_width).is_some_and(|(a,b)|a>b)||p.min_height.zip(p.max_height).is_some_and(|(a,b)|a>b){return Err(err(offset,"nested media conditions have an empty range"));}
    Ok(p)
}

fn skip_space_and_comments(s: &str, mut i: usize) -> Result<usize, StyleError> {
    loop {
        while i < s.len() && s.as_bytes()[i].is_ascii_whitespace() { i += 1; }
        if s[i..].starts_with("/*") {
            let end = s[i + 2..].find("*/").ok_or_else(|| err(i, "unclosed comment"))?;
            i += end + 4;
        } else { return Ok(i); }
    }
}
fn parse_selector(s: &str, offset: usize) -> Result<Selector, StyleError> {
    let mut selector = Selector { kind: SelectorKind::Any, id: None, classes: Vec::new(), attributes: Vec::new(), hover: false, disabled: false };
    let first_special = s.find(|c| matches!(c, '#' | '.' | '[' | ':')).unwrap_or(s.len());
    let type_name = s[..first_special].trim();
    selector.kind = match type_name {
        "" | "*" => SelectorKind::Any, "Container" => SelectorKind::Container, "Text" => SelectorKind::Text,
        "Button" => SelectorKind::Button, "IconButton" => SelectorKind::IconButton, "Slider" => SelectorKind::Slider,
        "Toggle" => SelectorKind::Toggle, "TextField" => SelectorKind::TextField, "Progress" => SelectorKind::Progress,
        "Divider" => SelectorKind::Divider, "Image" => SelectorKind::Image, "Video" => SelectorKind::Video,
        "Spacer" => SelectorKind::Spacer, other => return Err(err(offset, format!("unknown widget selector '{other}'"))),
    };
    let mut i = first_special;
    while i < s.len() {
        let rest = &s[i..];
        match s.as_bytes()[i] {
            b'.' => {
                i += 1;
                let begin = i;
                while i < s.len() && (s.as_bytes()[i].is_ascii_alphanumeric() || matches!(s.as_bytes()[i], b'-' | b'_')) { i += 1; }
                if begin == i { return Err(err(offset + begin, "class selector requires a name")); }
                let class = &s[begin..i];
                if selector.classes.iter().any(|v| v == class) { return Err(err(offset + begin, "duplicate class selector")); }
                selector.classes.push(class.to_owned());
            }
            b'#' => {
                if selector.id.is_some() { return Err(err(offset + i, "only one ID selector is allowed")); }
                i += 1;
                let begin = i;
                while i < s.len() && s.as_bytes()[i].is_ascii_digit() { i += 1; }
                if begin == i { return Err(err(offset + begin, "# selector requires a numeric WidgetId")); }
                selector.id = Some(s[begin..i].parse().map_err(|_| err(offset + begin, "invalid WidgetId selector"))?);
            }
            b'[' => {
                let close = rest.find(']').ok_or_else(|| err(offset + i, "unclosed attribute selector"))?;
                let expression = rest[1..close].trim();
                let (name, value) = if let Some((name, value)) = expression.split_once('=') {
                    let value = value.trim().trim_matches('\'').trim_matches('"');
                    if value.is_empty() { return Err(err(offset + i, "attribute selector value cannot be empty")); }
                    (name.trim(), Some(value.to_owned()))
                } else { (expression, None) };
                if name.is_empty() { return Err(err(offset + i, "attribute selector requires a name")); }
                if selector.attributes.iter().any(|(n, _)| n == name) { return Err(err(offset + i, "duplicate attribute selector")); }
                selector.attributes.push((name.to_owned(), value));
                i += close + 1;
            }
            b':' => {
                i += 1;
                let begin = i;
                while i < s.len() && s.as_bytes()[i].is_ascii_alphabetic() { i += 1; }
                match &s[begin..i] { "hover" if !selector.hover => selector.hover = true, "disabled" if !selector.disabled => selector.disabled = true, "hover" | "disabled" => return Err(err(offset + begin, "duplicate pseudo-class")), other => return Err(err(offset + begin - 1, format!("unsupported pseudo-class ':{other}'"))) }
            }
            _ => return Err(err(offset + i, "unexpected selector syntax")),
        }
    }
    Ok(selector)
}
fn parse_declarations(body: &str, base: usize) -> Result<Vec<Declaration>, StyleError> {
    let mut out = Vec::new(); let mut start = 0;
    for (i, part) in body.split(';').enumerate() {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            let colon = part.find(':').ok_or_else(|| err(base + start, "expected property: value"))?;
            let property = part[..colon].trim(); let value = part[colon + 1..].trim();
            if property.is_empty() || value.is_empty() { return Err(err(base + start, "property and value must not be empty")); }
            out.push(Declaration { property: property.to_owned(), value: value.to_owned(), offset: base + start + part.find(property).unwrap_or(0) });
        }
        start += part.len() + 1;
        let _ = i;
    }
    Ok(out)
}
fn validate_declarations(ds: &[Declaration]) -> Result<(), StyleError> {
    for d in ds { if !matches!(d.property.as_str(), "background" | "foreground" | "border" | "border-width" | "radius" | "opacity" | "gap" | "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left" | "align" | "justify") { return Err(err(d.offset, format!("unsupported style property '{}'", d.property))); } }
    Ok(())
}
fn resolve_token(value: &str, tokens: &BTreeMap<String, String>, offset: usize) -> Result<String, StyleError> {
    if let Some(name) = value.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
        tokens.get(name.trim()).cloned().ok_or_else(|| err(offset, format!("undefined design token '{}'; expected :tokens declaration", name.trim())))
    } else { Ok(value.to_owned()) }
}
fn specificity(s: &Selector) -> (u8, u8, u8) {
    (u8::from(s.id.is_some()), u8::from(s.hover) + u8::from(s.disabled) + (s.classes.len() + s.attributes.len()).min(u8::MAX as usize) as u8, u8::from(s.kind != SelectorKind::Any))
}

fn matches(s: &Selector, e: &Element, state: ElementState, metadata: Option<&StyleNode>) -> bool {
    let kind = match &e.widget {
        Widget::Container => SelectorKind::Container, Widget::Text { .. } => SelectorKind::Text,
        Widget::Button { .. } => SelectorKind::Button, Widget::IconButton { .. } => SelectorKind::IconButton,
        Widget::Slider { .. } => SelectorKind::Slider, Widget::Toggle { .. } => SelectorKind::Toggle,
        Widget::TextField { .. } => SelectorKind::TextField, Widget::Progress { .. } => SelectorKind::Progress,
        Widget::Divider => SelectorKind::Divider, Widget::Image { .. } => SelectorKind::Image,
        Widget::Video { .. } => SelectorKind::Video, Widget::Spacer => SelectorKind::Spacer,
        Widget::Selection { .. } => SelectorKind::Any,
    };
    let disabled = match &e.widget { Widget::Button { enabled, .. } | Widget::IconButton { enabled, .. } => !enabled, Widget::TextField { editable, .. } => !editable, _ => e.semantics.disabled };
    let class_matches = s.classes.iter().all(|class| metadata.map_or(false, |m| m.classes.iter().any(|item| item == class)));
    let attribute_matches = s.attributes.iter().all(|(name, expected)| metadata.and_then(|m| m.attributes.get(name)).map_or(false, |actual| expected.as_ref().map_or(true, |value| value == actual)));
    (s.kind == SelectorKind::Any || s.kind == kind) && s.id.map_or(true, |id| id == e.id.0) && class_matches && attribute_matches && (!s.hover || state.hovered) && (!s.disabled || disabled)
}
fn apply_declaration(e: &mut Element, property: &str, value: &str, offset: usize) -> Result<(), StyleError> {
    match property {
        "background" => e.style.background = parse_color(value, offset)?,
        "foreground" => e.style.foreground = parse_color(value, offset)?,
        "border" => e.style.border = parse_color(value, offset)?,
        "border-width" => e.style.border_width = parse_number(value, offset)?,
        "radius" => e.style.radius = parse_number(value, offset)?,
        "opacity" => { let n = parse_number(value, offset)?; if !(0.0..=1.0).contains(&n) { return Err(err(offset, "opacity must be between 0 and 1")); } e.style.opacity = n; },
        "gap" => e.layout.gap = parse_number(value, offset)?,
        "padding" => { let values: Vec<f32> = value.split_whitespace().map(|v| parse_number(v, offset)).collect::<Result<_, _>>()?; e.layout.padding = match values.as_slice() { [a] => Insets::all(*a), [v, h] => Insets::symmetric(*h, *v), [t, r, b, l] => Insets { top: *t, right: *r, bottom: *b, left: *l }, _ => return Err(err(offset, "padding expects 1, 2, or 4 non-negative numbers")) }; },
        "padding-top" => e.layout.padding.top = parse_number(value, offset)?,
        "padding-right" => e.layout.padding.right = parse_number(value, offset)?,
        "padding-bottom" => e.layout.padding.bottom = parse_number(value, offset)?,
        "padding-left" => e.layout.padding.left = parse_number(value, offset)?,
        "align" => e.layout.align = match value { "start" => Align::Start, "center" => Align::Center, "end" => Align::End, "stretch" => Align::Stretch, _ => return Err(err(offset, "align expects start, center, end, or stretch")) },
        "justify" => e.layout.justify = match value { "start" => Justify::Start, "center" => Justify::Center, "end" => Justify::End, "space-between" => Justify::SpaceBetween, _ => return Err(err(offset, "justify expects start, center, end, or space-between")) },
        _ => return Err(err(offset, format!("unsupported style property '{property}'"))),
    }
    Ok(())
}
fn parse_number(s: &str, offset: usize) -> Result<f32, StyleError> { let n: f32 = s.parse().map_err(|_| err(offset, format!("invalid number '{s}'")))?; if !n.is_finite() || n < 0.0 { return Err(err(offset, "numeric style values must be finite and non-negative")); } Ok(n) }
fn parse_color(s: &str, offset: usize) -> Result<Color, StyleError> {
    let hex = s.strip_prefix('#').ok_or_else(|| err(offset, "colors must use #RGB, #RRGGBB, or #RRGGBBAA"))?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(err(offset, format!("invalid color '{s}'"))); }
    let expand = |c: char| c.to_digit(16).map(|v| (v * 17) as u8);
    let pair = |v: &str| u8::from_str_radix(v, 16).map_err(|_| err(offset, format!("invalid color '{s}'")));
    match hex.len() {
        3 => { let mut it = hex.chars(); Ok(Color::rgb(expand(it.next().unwrap()).ok_or_else(|| err(offset, "invalid hex color"))?, expand(it.next().unwrap()).ok_or_else(|| err(offset, "invalid hex color"))?, expand(it.next().unwrap()).ok_or_else(|| err(offset, "invalid hex color"))?)) }
        6 => Ok(Color::rgb(pair(&hex[0..2])?, pair(&hex[2..4])?, pair(&hex[4..6])?)),
        8 => Ok(Color::rgba(pair(&hex[0..2])?, pair(&hex[2..4])?, pair(&hex[4..6])?, pair(&hex[6..8])?)),
        _ => Err(err(offset, "colors must use #RGB, #RRGGBB, or #RRGGBBAA")),
    }
}
fn err(offset: usize, message: impl Into<String>) -> StyleError { StyleError { offset, message: message.into() } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WidgetId, Widget};
    #[test]
    fn parses_tokens_and_applies_type_and_hover_rules() {
        let sheet = StyleSheet::parse(":tokens { --accent: #3366CC; } Button { background: var(--accent); radius: 8; } Button:hover { opacity: 0.8; }").unwrap();
        let mut button = Element::new(WidgetId(7), Widget::Button { label: "OK".into(), enabled: true });
        sheet.apply(&mut button, ElementState { hovered: true }).unwrap();
        assert_eq!(button.style.background, Color::rgb(51, 102, 204));
        assert_eq!(button.style.radius, 8.0);
        assert_eq!(button.style.opacity, 0.8);
    }
    #[test]
    fn cascade_uses_specificity_before_source_order() {
        let sheet = StyleSheet::parse("Button#7 { radius: 11; } Button { radius: 3; } * { radius: 1; }").unwrap();
        let mut button = Element::new(WidgetId(7), Widget::Button { label: "OK".into(), enabled: true });
        sheet.apply(&mut button, ElementState::default()).unwrap();
        assert_eq!(button.style.radius, 11.0);
    }

    #[test]
    fn later_rule_wins_when_specificity_is_equal() {
        let sheet = StyleSheet::parse("Button { radius: 3; } Button { radius: 9; }").unwrap();
        let mut button = Element::new(WidgetId(7), Widget::Button { label: "OK".into(), enabled: true });
        sheet.apply(&mut button, ElementState::default()).unwrap();
        assert_eq!(button.style.radius, 9.0);
    }

    #[test]
    fn class_and_attribute_selectors_use_external_context() {
        let sheet = StyleSheet::parse(r#"Button.primary { radius: 8; } Button[variant="danger"] { opacity: 0.5; }"#).unwrap();
        let mut button = Element::new(WidgetId(42), Widget::Button { label: "Delete".into(), enabled: true });
        let mut context = StyleContext::default();
        context.set_classes(WidgetId(42), ["primary"]);
        context.set_attribute(WidgetId(42), "variant", "danger");
        sheet.apply_with_context(&mut button, ElementState::default(), &context).unwrap();
        assert_eq!(button.style.radius, 8.0);
        assert_eq!(button.style.opacity, 0.5);
    }

    #[test]
    fn compound_selectors_require_all_classes_and_attributes() {
        let sheet = StyleSheet::parse(r#"Button.primary.compact[variant="danger"][role] { radius: 19; } Button.primary { opacity: 0.5; }"#).unwrap();
        let mut button = Element::new(WidgetId(5), Widget::Button { label: "Delete".into(), enabled: true });
        let mut context = StyleContext::default();
        context.set_classes(WidgetId(5), ["primary", "compact"]);
        context.set_attribute(WidgetId(5), "variant", "danger");
        context.set_attribute(WidgetId(5), "role", "destructive");
        sheet.apply_with_context(&mut button, ElementState::default(), &context).unwrap();
        assert_eq!(button.style.radius, 19.0);
        assert_eq!(button.style.opacity, 0.5);

        let mut incomplete = Element::new(WidgetId(6), Widget::Button { label: "Delete".into(), enabled: true });
        let mut incomplete_context = StyleContext::default();
        incomplete_context.set_classes(WidgetId(6), ["primary"]);
        incomplete_context.set_attribute(WidgetId(6), "variant", "danger");
        incomplete_context.set_attribute(WidgetId(6), "role", "destructive");
        sheet.apply_with_context(&mut incomplete, ElementState::default(), &incomplete_context).unwrap();
        assert_eq!(incomplete.style.radius, 0.0);
        assert_eq!(incomplete.style.opacity, 0.5);
    }

    #[test]
    fn layout_properties_are_applied() {
        let sheet = StyleSheet::parse("Container { gap: 12; padding: 4 8; align: center; justify: space-between; }").unwrap();
        let mut root = Element::new(WidgetId(1), Widget::Container);
        sheet.apply(&mut root, ElementState::default()).unwrap();
        assert_eq!(root.layout.gap, 12.0);
        assert_eq!(root.layout.padding, Insets::symmetric(8.0, 4.0));
        assert_eq!(root.layout.align, Align::Center);
        assert_eq!(root.layout.justify, Justify::SpaceBetween);
    }

    #[test]
    fn rejects_unknown_tokens_and_unsafe_values() {
        let sheet = StyleSheet::parse("Button { opacity: var(--missing); }").unwrap();
        let mut button = Element::new(WidgetId(1), Widget::Button { label: "x".into(), enabled: true });
        assert!(sheet.apply(&mut button, ElementState::default()).is_err());
        assert!(StyleSheet::parse("Button { display: none; }").is_err());
    }
    #[test]
    fn responsive_media_queries_match_explicit_environment() {
        let sheet=StyleSheet::parse("Button { radius: 4; } @media (max-width: 600px) { Button { radius: 12; } } @media (min-width: 900px) and (device: desktop) { Button { radius: 20; } }").unwrap();
        let mut phone=Element::new(WidgetId(1),Widget::Button{label:"OK".into(),enabled:true});
        sheet.apply_with_environment(&mut phone,ElementState::default(),&StyleContext::default(),StyleEnvironment{width:390.0,height:844.0,device:DeviceClass::Phone}).unwrap();
        assert_eq!(phone.style.radius,12.0);
        let mut desktop=Element::new(WidgetId(1),Widget::Button{label:"OK".into(),enabled:true});
        sheet.apply_with_environment(&mut desktop,ElementState::default(),&StyleContext::default(),StyleEnvironment{width:1440.0,height:900.0,device:DeviceClass::Desktop}).unwrap();
        assert_eq!(desktop.style.radius,20.0);
    }
    #[test]
    fn nested_media_conditions_intersect_and_comments_do_not_break_blocks() {
        let sheet = StyleSheet::parse("@media (min-width: 300px) { /* brace } in comment */ @media (max-width: 700px) { Button { radius: 17; } } }").unwrap();
        let mut inside = Element::new(WidgetId(1), Widget::Button { label: "OK".into(), enabled: true });
        sheet.apply_with_environment(&mut inside, ElementState::default(), &StyleContext::default(), StyleEnvironment { width: 500.0, height: 700.0, device: DeviceClass::Tablet }).unwrap();
        assert_eq!(inside.style.radius, 17.0);
        let mut outside = Element::new(WidgetId(1), Widget::Button { label: "OK".into(), enabled: true });
        sheet.apply_with_environment(&mut outside, ElementState::default(), &StyleContext::default(), StyleEnvironment { width: 800.0, height: 700.0, device: DeviceClass::Tablet }).unwrap();
        assert_eq!(outside.style.radius, 0.0);
    }

    #[test]
    fn rejects_invalid_media_queries_and_dimensions() {
        assert!(StyleSheet::parse("@media (orientation: portrait) { Button { radius: 2; } }").is_err());
        let sheet=StyleSheet::parse("Button { radius: 2; }").unwrap();
        let mut button=Element::new(WidgetId(1),Widget::Button{label:"OK".into(),enabled:true});
        assert!(sheet.apply_with_environment(&mut button,ElementState::default(),&StyleContext::default(),StyleEnvironment{width:f32::NAN,height:1.0,device:DeviceClass::Phone}).is_err());
    }

}
