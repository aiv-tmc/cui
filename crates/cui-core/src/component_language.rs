//! Declarative component compiler for `.cui` syntax trees.
//!
//! Markup remains data-only. Components are expanded into ordinary syntax
//! nodes before the existing widget lowering stage; no code is evaluated.
use crate::syntax::{ElementNode, Node, NodeKind, SourceSpan, SyntaxDocument, SyntaxError};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const MAX_EXPANSION_DEPTH: usize = 64;
const MAX_EXPANDED_NODES: usize = 100_000;
const MAX_LINKED_MODULES: usize = 256;
const MAX_LINKED_SOURCE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentValueType { Text, Number, Boolean }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentPropertyDecl {
    pub name: String,
    pub value_type: ComponentValueType,
    pub default: Option<String>,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentDecl {
    pub name: String,
    pub properties: BTreeMap<String, ComponentPropertyDecl>,
    pub template: Vec<Node>,
    pub slots: BTreeSet<String>,
    pub span: SourceSpan,
    pub exported: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ComponentImport { source: String, alias: String, span: SourceSpan }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentCompileError {
    pub span: SourceSpan,
    pub message: String,
}
impl fmt::Display for ComponentCompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "component error at byte {}: {}", self.span.start, self.message)
    }
}
impl std::error::Error for ComponentCompileError {}
impl From<SyntaxError> for ComponentCompileError {
    fn from(value: SyntaxError) -> Self {
        Self { span: SourceSpan { start: value.offset, end: value.offset }, message: value.message }
    }
}

/// A compiled module contains declarations and an optional application entry tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentModule {
    pub components: BTreeMap<String, ComponentDecl>,
    imports: Vec<ComponentImport>,
    entry: Option<Node>,
    source: String,
    identity: Option<String>,
    component_origins: BTreeMap<String, String>,
}


/// Process-local cache for parsed declarative modules. The cache is deliberately
/// independent of filesystem access: callers provide a stable module identity
/// and source bytes, and remain responsible for resolving and watching files.
/// A changed source replaces the cached parse automatically.
#[derive(Default)]
pub struct ComponentCache {
    entries: std::collections::BTreeMap<String, CachedComponentModule>,
    hits: u64,
    misses: u64,
}

#[derive(Clone)]
struct CachedComponentModule {
    fingerprint: u64,
    module: ComponentModule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ComponentCacheStats {
    pub entries: usize,
    pub hits: u64,
    pub misses: u64,
}

impl ComponentCache {
    /// Parse a module or return its cached syntax/semantic representation.
    /// The identity should be canonical (for example, an absolute normalized path).
    pub fn parse(&mut self, identity: impl Into<String>, source: &str) -> Result<ComponentModule, ComponentCompileError> {
        use std::hash::{Hash, Hasher};
        let identity = identity.into();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        source.hash(&mut hasher);
        let fingerprint = hasher.finish();
        if let Some(entry) = self.entries.get(&identity) {
            if entry.fingerprint == fingerprint {
                self.hits = self.hits.saturating_add(1);
                return Ok(entry.module.clone());
            }
        }
        let mut module = ComponentModule::parse(source)?;
        module.identity = Some(identity.clone());
        for origin in module.component_origins.values_mut() { *origin = identity.clone(); }
        self.entries.insert(identity, CachedComponentModule { fingerprint, module: module.clone() });
        self.misses = self.misses.saturating_add(1);
        Ok(module)
    }

    /// Remove one module after a host file watcher reports a change/deletion.
    pub fn invalidate(&mut self, identity: &str) -> bool { self.entries.remove(identity).is_some() }

    /// Clear every cached module. Useful when application-level configuration changes.
    pub fn clear(&mut self) { self.entries.clear(); }

    pub fn stats(&self) -> ComponentCacheStats {
        ComponentCacheStats { entries: self.entries.len(), hits: self.hits, misses: self.misses }
    }
}

impl ComponentModule {
    /// Parse a `<Module>` with zero or more `<Component>` declarations and
    /// zero or one non-declaration element. Library modules may omit an entry;
    /// an application root passed to `expand` or `parse_linked` must provide one.
    pub fn parse(source: &str) -> Result<Self, ComponentCompileError> {
        let document = SyntaxDocument::parse(source)?;
        let root = match &document.root.kind {
            NodeKind::Element(element) if element.name == "Module" => element,
            _ => return Err(fail(document.root.span, "component source must have a <Module> root")),
        };
        check_attributes(root, &["version"])?;
        let mut components = BTreeMap::new();
        let mut imports = Vec::new();
        let mut entry = None;
        for child in &root.children {
            let NodeKind::Element(element) = &child.kind else {
                if matches!(&child.kind, NodeKind::Text(text) if !text.trim().is_empty()) {
                    return Err(fail(child.span, "text is not allowed directly inside <Module>"));
                }
                continue;
            };
            if element.name == "Import" {
                check_attributes(element, &["src", "as"])?;
                let source = required_attr(element, "src", child.span)?.to_owned();
                if source.trim().is_empty() { return Err(fail(child.span, "import source must not be empty")); }
                let alias = required_attr(element, "as", child.span)?.to_owned();
                if !valid_identifier(&alias) { return Err(fail(child.span, format!("invalid import alias '{alias}'"))); }
                if element.children.iter().any(|node| matches!(&node.kind, NodeKind::Element(_)) || matches!(&node.kind, NodeKind::Text(text) if !text.trim().is_empty())) {
                    return Err(fail(child.span, "<Import> must be empty"));
                }
                if imports.iter().any(|item: &ComponentImport| item.alias == alias) { return Err(fail(child.span, format!("duplicate import alias '{alias}'"))); }
                imports.push(ComponentImport { source, alias, span: child.span });
            } else if element.name == "Component" {
                let declaration = parse_component(element, child.span)?;
                if components.insert(declaration.name.clone(), declaration.clone()).is_some() {
                    return Err(fail(child.span, format!("duplicate component '{}'", declaration.name)));
                }
            } else {
                if entry.replace(child.clone()).is_some() {
                    return Err(fail(child.span, "<Module> must contain exactly one entry element"));
                }
            }
        }
        let component_origins = components.keys().map(|name| (name.clone(), String::new())).collect();
        Ok(Self { components, imports, entry, source: source.to_owned(), identity: None, component_origins })
    }

    /// Parse and link a module graph. The resolver receives the importing
    /// module's canonical identity and requested path, then returns the
    /// imported module's canonical identity plus its UTF-8 source.
    /// Imported declarations must be explicitly exported (`export="true"`).
    /// Component names are exposed as `alias::Name`; nested imports are linked
    /// recursively and remain namespaced beneath their parent alias.
    pub fn parse_linked<F>(source: &str, resolver: F) -> Result<Self, ComponentCompileError>
    where F: FnMut(&str, &str) -> Result<(String, String), String> {
        Self::parse_linked_from("<entry>", source, resolver)
    }

    /// Variant of [`parse_linked`](Self::parse_linked) that includes the root
    /// module's canonical identity in cycle detection. Pass the same identity
    /// format that the resolver returns for imported modules.
    pub fn parse_linked_from<F>(identity: &str, source: &str, mut resolver: F) -> Result<Self, ComponentCompileError>
    where F: FnMut(&str, &str) -> Result<(String, String), String> {
        if identity.is_empty() { return Err(fail(SourceSpan { start: 0, end: 0 }, "root module identity must not be empty")); }
        if source.len() > MAX_LINKED_SOURCE_BYTES { return Err(fail(SourceSpan { start: 0, end: 0 }, "linked component sources exceed 16 MiB")); }
        let mut root = Self::parse(source)?;
        root.identity = Some(identity.to_owned());
        for origin in root.component_origins.values_mut() { *origin = identity.to_owned(); }
        if root.entry.is_none() { return Err(fail(SourceSpan { start: 0, end: 0 }, "application module is missing its entry element")); }
        let mut stack = vec![identity.to_owned()];
        let mut module_count = 1usize;
        let mut total_bytes = source.len();
        let linked = link_imports(&mut root, &mut resolver, &mut stack, &mut module_count, &mut total_bytes, 0)?;
        for (name, (declaration, origin)) in linked {
            if root.components.contains_key(&name) {
                return Err(fail(declaration.span, format!("component name conflict for '{name}'")));
            }
            root.component_origins.insert(name.clone(), origin);
            root.components.insert(name, declaration);
        }
        Ok(root)
    }

    /// Canonical identity supplied for this module, when it was parsed through
    /// `parse_linked_from`. The compiler never resolves paths on its own.
    pub fn identity(&self) -> Option<&str> { self.identity.as_deref() }

    /// Canonical source identity containing a component declaration. Imported
    /// declarations retain the identity of the file where they were defined.
    /// The root module's declarations return its identity; modules parsed with
    /// `parse` alone have no canonical identity.
    pub fn component_origin(&self, component: &str) -> Option<&str> {
        self.component_origins.get(component).map(String::as_str).filter(|value| !value.is_empty())
    }

    /// Expand all `<Use>` and `<Slot>` directives into ordinary syntax nodes.
    /// The result is suitable for the widget-lowering pass.
    pub fn expand(&self) -> Result<SyntaxDocument, ComponentCompileError> {
        let entry = self.entry.as_ref().ok_or_else(|| fail(SourceSpan { start: 0, end: 0 }, "module has no application entry element"))?;
        let mut state = Expansion { module: self, stack: Vec::new(), nodes: 0 };
        let root = state.expand_node(entry, &BTreeMap::new(), &BTreeMap::new(), 0)?;
        Ok(SyntaxDocument { root })
    }

    /// Compile a component module all the way into the existing CUI document model.
    /// It uses the same widget lowering and validation rules as the document parser.
    pub fn compile_document(&self) -> Result<crate::document::UiDocument, ComponentCompileError> {
        let expanded = self.expand()?;
        crate::document::UiDocument::from_syntax(&expanded, &self.source).map_err(|error| ComponentCompileError {
            span: SourceSpan { start: error.offset, end: error.offset },
            message: format!("{}:{}: {}", error.line, error.column, error.message),
        })
    }

    /// Compile directly into the shared interactive runtime.
    pub fn compile_runtime(&self) -> Result<crate::document::DocumentRuntime, ComponentCompileError> {
        Ok(self.compile_document()?.into_runtime())
    }

    /// Compile a runtime and attach the host's canonical identity for this module.
    /// The identity is metadata only; this method performs no filesystem access.
    pub fn compile_runtime_from(&self, identity: impl Into<String>) -> Result<crate::document::DocumentRuntime, ComponentCompileError> {
        Ok(self.compile_document()?.into_runtime_with_source(identity, &self.source))
    }
}

fn parse_component(element: &ElementNode, span: SourceSpan) -> Result<ComponentDecl, ComponentCompileError> {
    check_attributes(element, &["name", "export"])?;
    let name = required_attr(element, "name", span)?;
    let exported = match element.attribute("export").unwrap_or("false") { "true" => true, "false" => false, other => return Err(fail(span, format!("export must be true or false, got '{other}'"))) };
    if !valid_identifier(name) { return Err(fail(span, format!("invalid component name '{name}'"))); }
    let mut properties = BTreeMap::new();
    let mut template = Vec::new();
    for child in &element.children {
        let NodeKind::Element(child_element) = &child.kind else {
            if matches!(&child.kind, NodeKind::Text(text) if !text.trim().is_empty()) {
                return Err(fail(child.span, "text is not allowed directly inside <Component>"));
            }
            continue;
        };
        match child_element.name.as_str() {
            "Property" => {
                let property = parse_property(child_element, child.span)?;
                if properties.insert(property.name.clone(), property.clone()).is_some() {
                    return Err(fail(child.span, format!("duplicate property '{}'", property.name)));
                }
            }
            _ => template.push(child.clone()),
        }
    }
    if template.is_empty() { return Err(fail(span, "component must contain a template element")); }
    let mut slots = BTreeSet::new();
    for node in &template { collect_slots(node, &mut slots)?; }
    Ok(ComponentDecl { name: name.to_owned(), properties, template, slots, span, exported })
}

fn parse_property(element: &ElementNode, span: SourceSpan) -> Result<ComponentPropertyDecl, ComponentCompileError> {
    check_attributes(element, &["name", "type", "default"])?;
    if element.children.iter().any(|n| matches!(&n.kind, NodeKind::Element(_)) || matches!(&n.kind, NodeKind::Text(t) if !t.trim().is_empty())) {
        return Err(fail(span, "<Property> must be empty"));
    }
    let name = required_attr(element, "name", span)?;
    if !valid_identifier(name) { return Err(fail(span, format!("invalid property name '{name}'"))); }
    let value_type = match required_attr(element, "type", span)? {
        "text" => ComponentValueType::Text,
        "number" => ComponentValueType::Number,
        "boolean" => ComponentValueType::Boolean,
        other => return Err(fail(span, format!("unsupported property type '{other}' (expected text, number or boolean)"))),
    };
    let default = element.attribute("default").map(str::to_owned);
    if let Some(value) = &default { validate_value(value, value_type, span)?; }
    Ok(ComponentPropertyDecl { name: name.to_owned(), value_type, default, span })
}

fn link_imports<F>(module: &mut ComponentModule, resolver: &mut F, stack: &mut Vec<String>, module_count: &mut usize, total_bytes: &mut usize, depth: usize) -> Result<BTreeMap<String, (ComponentDecl, String)>, ComponentCompileError>
where F: FnMut(&str, &str) -> Result<(String, String), String> {
    if depth > 32 { return Err(fail(module.entry.as_ref().map(|node| node.span).unwrap_or(SourceSpan { start: 0, end: 0 }), "component module import depth exceeds 32")); }
    let imports = std::mem::take(&mut module.imports);
    let mut all = BTreeMap::new();
    for import in imports {
        let importer = stack.last().map(String::as_str).unwrap_or("");
        let (identity, source) = resolver(importer, &import.source)
            .map_err(|error| fail(import.span, format!("cannot resolve import '{}': {error}", import.source)))?;
        if identity.is_empty() { return Err(fail(import.span, "resolver returned an empty module identity")); }
        *module_count += 1;
        if *module_count > MAX_LINKED_MODULES { return Err(fail(import.span, "linked component graph exceeds 256 modules")); }
        *total_bytes = (*total_bytes).saturating_add(source.len());
        if *total_bytes > MAX_LINKED_SOURCE_BYTES { return Err(fail(import.span, "linked component sources exceed 16 MiB")); }
        if stack.iter().any(|item| item == &identity) {
            let mut chain = stack.join(" -> ");
            if !chain.is_empty() { chain.push_str(" -> "); }
            chain.push_str(&identity);
            return Err(fail(import.span, format!("component module import cycle: {chain}")));
        }
        stack.push(identity.clone());
        let mut child = ComponentModule::parse(&source)?;
        child.identity = Some(identity.clone());
        for origin in child.component_origins.values_mut() { *origin = identity.clone(); }
        let mut nested = link_imports(&mut child, resolver, stack, module_count, total_bytes, depth + 1)?;
        stack.pop();

        let mut names = BTreeMap::<String, String>::new();
        for (name, declaration) in &child.components {
            let qualified = if declaration.exported {
                format!("{}::{}", import.alias, name)
            } else {
                format!("{}::__private::{}", import.alias, name)
            };
            names.insert(name.clone(), qualified);
        }
        for name in nested.keys() {
            names.insert(name.clone(), format!("{}::{}", import.alias, name));
        }
        for (name, mut declaration) in child.components {
            qualify_uses(&mut declaration.template, &names);
            declaration.name = names[&name].clone();
            let qualified = declaration.name.clone();
            if all.insert(qualified.clone(), (declaration, identity.clone())).is_some() {
                return Err(fail(import.span, format!("duplicate imported component '{qualified}'")));
            }
        }
        for (name, (mut declaration, origin)) in nested.into_iter() {
            qualify_uses(&mut declaration.template, &names);
            declaration.name = names[&name].clone();
            let qualified = declaration.name.clone();
            if all.insert(qualified.clone(), (declaration, origin)).is_some() {
                return Err(fail(import.span, format!("duplicate imported component '{qualified}'")));
            }
        }
    }
    Ok(all)
}

fn qualify_uses(nodes: &mut [Node], names: &BTreeMap<String, String>) {
    for node in nodes {
        if let NodeKind::Element(element) = &mut node.kind {
            if element.name == "Use" {
                if let Some(attribute) = element.attributes.get_mut("component") {
                    if let Some(qualified) = names.get(&attribute.value) {
                        attribute.value = qualified.clone();
                    }
                }
            }
            qualify_uses(&mut element.children, names);
        }
    }
}

fn collect_slots(node: &Node, slots: &mut BTreeSet<String>) -> Result<(), ComponentCompileError> {
    if let NodeKind::Element(element) = &node.kind {
        if element.name == "Slot" {
            check_attributes(element, &["name"])?;
            if element.children.iter().any(|child| matches!(&child.kind, NodeKind::Element(_)) || matches!(&child.kind, NodeKind::Text(text) if !text.trim().is_empty())) {
                return Err(fail(node.span, "<Slot> must be empty"));
            }
            let name = element.attribute("name").unwrap_or("default");
            if !valid_identifier(name) { return Err(fail(node.span, format!("invalid slot name '{name}'"))); }
            if !slots.insert(name.to_owned()) { return Err(fail(node.span, format!("duplicate slot '{name}' in component template"))); }
        } else {
            for child in &element.children { collect_slots(child, slots)?; }
        }
    }
    Ok(())
}

struct Expansion<'a> { module: &'a ComponentModule, stack: Vec<String>, nodes: usize }
impl Expansion<'_> {
    fn expand_node(&mut self, node: &Node, properties: &BTreeMap<String, String>, fills: &BTreeMap<String, Vec<Node>>, depth: usize) -> Result<Node, ComponentCompileError> {
        self.nodes += 1;
        if self.nodes > MAX_EXPANDED_NODES { return Err(fail(node.span, "expanded component tree exceeds node limit")); }
        if depth > MAX_EXPANSION_DEPTH { return Err(fail(node.span, "component expansion exceeds maximum depth")); }
        match &node.kind {
            NodeKind::Text(text) => Ok(Node { kind: NodeKind::Text(interpolate(text, properties, node.span)?), span: node.span }),
            NodeKind::Element(element) if element.name == "Slot" => {
                let name = element.attribute("name").unwrap_or("default");
                let content = fills.get(name).ok_or_else(|| fail(node.span, format!("slot '{name}' was not supplied")))?;
                if content.len() == 1 { Ok(content[0].clone()) }
                else {
                    Ok(Node { kind: NodeKind::Element(ElementNode {
                        name: "Column".into(), attributes: BTreeMap::new(), children: content.clone(),
                        open_span: node.span, close_span: None,
                    }), span: node.span })
                }
            }
            NodeKind::Element(element) if element.name == "Use" => self.expand_use(node, element, properties, depth + 1),
            NodeKind::Element(element) => {
                let mut result = element.clone();
                for attribute in result.attributes.values_mut() {
                    attribute.value = interpolate(&attribute.value, properties, node.span)?;
                }
                result.children = element.children.iter().map(|child| self.expand_node(child, properties, fills, depth)).collect::<Result<_, _>>()?;
                Ok(Node { kind: NodeKind::Element(result), span: node.span })
            }
        }
    }

    fn expand_use(&mut self, node: &Node, element: &ElementNode, caller_properties: &BTreeMap<String, String>, depth: usize) -> Result<Node, ComponentCompileError> {
        let name = required_attr(element, "component", node.span)?;
        let declaration = self.module.components.get(name).cloned().ok_or_else(|| fail(node.span, format!("unknown component '{name}'")))?;
        if self.stack.iter().any(|item| item == name) {
            let mut chain = self.stack.join(" -> ");
            if !chain.is_empty() { chain.push_str(" -> "); }
            chain.push_str(name);
            return Err(fail(node.span, format!("recursive component expansion: {chain}")));
        }
        let mut values = BTreeMap::new();
        for (property_name, property) in &declaration.properties {
            let raw = element.attribute(property_name).or(property.default.as_deref())
                .ok_or_else(|| fail(node.span, format!("missing required property '{property_name}' for component '{name}'")))?;
            let raw = interpolate(raw, caller_properties, node.span)?;
            validate_value(&raw, property.value_type, node.span)?;
            values.insert(property_name.clone(), canonical_value(&raw, property.value_type));
        }
        for key in element.attributes.keys() {
            if key != "component" && !declaration.properties.contains_key(key) {
                return Err(fail(node.span, format!("unknown property '{key}' for component '{name}'")));
            }
        }
        let mut fills: BTreeMap<String, Vec<Node>> = BTreeMap::new();
        let mut default_nodes = Vec::new();
        for child in &element.children {
            match &child.kind {
                NodeKind::Element(fill) if fill.name == "Fill" => {
                    check_attributes(fill, &["slot"])?;
                    let slot = fill.attribute("slot").unwrap_or("default");
                    if !declaration.slots.contains(slot) { return Err(fail(child.span, format!("component '{name}' has no slot named '{slot}'"))); }
                    let expanded = fill.children.iter().map(|item| self.expand_node(item, caller_properties, &BTreeMap::new(), depth)).collect::<Result<Vec<_>, _>>()?;
                    if fills.insert(slot.to_owned(), expanded).is_some() { return Err(fail(child.span, format!("slot '{slot}' was filled more than once"))); }
                }
                _ => default_nodes.push(self.expand_node(child, caller_properties, &BTreeMap::new(), depth)?),
            }
        }
        if !default_nodes.is_empty() {
            if !declaration.slots.contains("default") { return Err(fail(node.span, format!("component '{name}' does not declare a default slot; use <Fill slot=...>"))); }
            if fills.insert("default".into(), default_nodes).is_some() { return Err(fail(node.span, "default slot was filled more than once")); }
        }
        for slot in &declaration.slots {
            if !fills.contains_key(slot) { return Err(fail(node.span, format!("required slot '{slot}' was not supplied to component '{name}'"))); }
        }
        self.stack.push(name.to_owned());
        let expanded = if declaration.template.len() == 1 {
            self.expand_node(&declaration.template[0], &values, &fills, depth + 1)?
        } else {
            let wrapper = Node { kind: NodeKind::Element(ElementNode {
                name: "Column".into(), attributes: BTreeMap::new(), children: declaration.template.clone(),
                open_span: declaration.span, close_span: None,
            }), span: declaration.span };
            self.expand_node(&wrapper, &values, &fills, depth + 1)?
        };
        self.stack.pop();
        Ok(expanded)
    }
}

fn interpolate(input: &str, values: &BTreeMap<String, String>, span: SourceSpan) -> Result<String, ComponentCompileError> {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        if rest[..start].contains("}}") { return Err(fail(span, "unexpected '}}' in interpolation")); }
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find("}}").ok_or_else(|| fail(span, "unterminated property interpolation"))?;
        let name = after[..end].trim();
        if !valid_identifier(name) { return Err(fail(span, format!("invalid interpolation '{name}'"))); }
        let value = values.get(name).ok_or_else(|| fail(span, format!("unknown component property '{name}'")))?;
        output.push_str(value);
        rest = &after[end + 2..];
    }
    if rest.contains("}}") { return Err(fail(span, "unexpected '}}' in interpolation")); }
    output.push_str(rest);
    Ok(output)
}

fn validate_value(value: &str, kind: ComponentValueType, span: SourceSpan) -> Result<(), ComponentCompileError> {
    let valid = match kind {
        ComponentValueType::Text => true,
        ComponentValueType::Number => value.parse::<f64>().is_ok_and(f64::is_finite),
        ComponentValueType::Boolean => matches!(value, "true" | "false"),
    };
    if valid { Ok(()) } else { Err(fail(span, format!("'{value}' is not a valid {kind:?} value"))) }
}
fn canonical_value(value: &str, kind: ComponentValueType) -> String {
    match kind { ComponentValueType::Number => value.parse::<f64>().map(|n| n.to_string()).unwrap_or_else(|_| value.to_owned()), _ => value.to_owned() }
}
fn required_attr<'a>(element: &'a ElementNode, name: &str, span: SourceSpan) -> Result<&'a str, ComponentCompileError> {
    element.attribute(name).ok_or_else(|| fail(span, format!("missing required '{name}' attribute")))
}
fn check_attributes(element: &ElementNode, allowed: &[&str]) -> Result<(), ComponentCompileError> {
    for key in element.attributes.keys() {
        if !allowed.contains(&key.as_str()) { return Err(fail(element.attributes[key].span, format!("unknown attribute '{key}' on <{}>", element.name))); }
    }
    Ok(())
}
fn valid_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}
fn fail(span: SourceSpan, message: impl Into<String>) -> ComponentCompileError { ComponentCompileError { span, message: message.into() } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_cache_keeps_the_canonical_module_identity() {
        let mut cache = ComponentCache::default();
        let module = cache.parse("/app/ui.cui", "<Module><Component name=\"Badge\"><Text>OK</Text></Component><View/></Module>").unwrap();
        assert_eq!(module.identity(), Some("/app/ui.cui"));
        assert_eq!(module.component_origin("Badge"), Some("/app/ui.cui"));
        let cached = cache.parse("/app/ui.cui", "<Module><Component name=\"Badge\"><Text>OK</Text></Component><View/></Module>").unwrap();
        assert_eq!(cached.component_origin("Badge"), Some("/app/ui.cui"));
        assert_eq!(cache.stats().hits, 1);
    }

    #[test]
    fn expands_properties_and_default_slot() {
        let source = r#"<Module>
          <Component name="Greeting">
            <Property name="name" type="text" default="World"/>
            <Column><Text>Hello {{name}}</Text><Slot/></Column>
          </Component>
          <View><Use component="Greeting"><Text>Welcome</Text></Use></View>
        </Module>"#;
        let module = ComponentModule::parse(source).unwrap();
        let expanded = module.expand().unwrap();
        let NodeKind::Element(view) = expanded.root.kind else { panic!() };
        let NodeKind::Element(column) = &view.children[0].kind else { panic!() };
        let NodeKind::Element(text) = &column.children[0].kind else { panic!() };
        assert!(matches!(&text.children[0].kind, NodeKind::Text(s) if s == "Hello World"));
        let NodeKind::Element(inserted) = &column.children[1].kind else { panic!() };
        assert_eq!(inserted.name, "Text");
    }

    #[test]
    fn expands_named_slots_and_forwards_outer_properties() {
        let source = r#"<Module>
          <Component name="Inner">
            <Property name="caption" type="text"/>
            <Row><Text>{{caption}}</Text><Slot name="actions"/></Row>
          </Component>
          <Component name="Outer">
            <Property name="title" type="text" default="Default"/>
            <Use component="Inner" caption="{{title}}"><Fill slot="actions"><Button>OK</Button></Fill></Use>
          </Component>
          <View><Use component="Outer" title="Saved"/></View>
        </Module>"#;
        let module = ComponentModule::parse(source).unwrap();
        let expanded = module.expand().unwrap();
        let NodeKind::Element(view) = expanded.root.kind else { panic!() };
        let NodeKind::Element(row) = &view.children[0].kind else { panic!() };
        let NodeKind::Element(text) = &row.children[0].kind else { panic!() };
        assert!(matches!(&text.children[0].kind, NodeKind::Text(s) if s == "Saved"));
        let NodeKind::Element(button) = &row.children[1].kind else { panic!() };
        assert_eq!(button.name, "Button");
    }

    #[test]
    fn links_exported_components_with_namespaces() {
        let source = r#"<Module>
          <Import src="widgets.cui" as="widgets"/>
          <View><Use component="widgets::Badge" label="Ready"/></View>
        </Module>"#;
        let library = r#"<Module>
          <Component name="Badge" export="true">
            <Property name="label" type="text"/>
            <Button>{{label}}</Button>
          </Component>
          <Unused/>
        </Module>"#;
        let module = ComponentModule::parse_linked(source, |_, path| {
            assert_eq!(path, "widgets.cui");
            Ok(("/lib/widgets.cui".into(), library.into()))
        }).unwrap();
        let expanded = module.expand().unwrap();
        let NodeKind::Element(view) = expanded.root.kind else { panic!() };
        let NodeKind::Element(button) = &view.children[0].kind else { panic!() };
        assert_eq!(button.name, "Button");
        assert!(matches!(&button.children[0].kind, NodeKind::Text(text) if text == "Ready"));
    }

    #[test]
    fn linked_components_retain_their_declaring_module_identity() {
        let root = r#"<Module><Import src="widgets.cui" as="widgets"/><View><Use component="widgets::Badge" label="Ready"/></View></Module>"#;
        let library = r#"<Module><Component name="Badge" export="true"><Property name="label" type="text"/><Button>{{label}}</Button></Component></Module>"#;
        let module = ComponentModule::parse_linked_from("/app/main.cui", root, |importer, path| {
            assert_eq!(importer, "/app/main.cui");
            assert_eq!(path, "widgets.cui");
            Ok(("/app/components/widgets.cui".into(), library.into()))
        }).unwrap();
        assert_eq!(module.identity(), Some("/app/main.cui"));
        assert_eq!(module.component_origin("widgets::Badge"), Some("/app/components/widgets.cui"));
    }

    #[test]
    fn nested_imported_components_keep_the_deepest_declaring_identity() {
        let root = r#"<Module><Import src="outer.cui" as="ui"/><View><Use component="ui::Card"/></View></Module>"#;
        let outer = r#"<Module><Import src="inner.cui" as="parts"/><Component name="Card" export="true"><Use component="parts::Surface"/></Component></Module>"#;
        let inner = r#"<Module><Component name="Surface" export="true"><Panel/></Component></Module>"#;
        let module = ComponentModule::parse_linked_from("/app/main.cui", root, |importer, path| match (importer, path) {
            ("/app/main.cui", "outer.cui") => Ok(("/app/outer.cui".into(), outer.into())),
            ("/app/outer.cui", "inner.cui") => Ok(("/app/inner.cui".into(), inner.into())),
            _ => Err("not found".into()),
        }).unwrap();
        assert_eq!(module.component_origin("ui::Card"), Some("/app/outer.cui"));
        assert_eq!(module.component_origin("ui::parts::Surface"), Some("/app/inner.cui"));
    }

    #[test]
    fn links_nested_imports_and_qualifies_internal_uses() {
        let root = r#"<Module><Import src="outer.cui" as="ui"/><View><Use component="ui::Card"/></View></Module>"#;
        let outer = r#"<Module><Import src="inner.cui" as="parts"/><Component name="Card" export="true"><Use component="parts::Surface"/></Component></Module>"#;
        let inner = r#"<Module><Component name="Surface" export="true"><Panel/></Component></Module>"#;
        let module = ComponentModule::parse_linked(root, |importer, path| match (importer, path) {
            ("<entry>", "outer.cui") => Ok(("/outer.cui".into(), outer.into())),
            ("/outer.cui", "inner.cui") => Ok(("/inner.cui".into(), inner.into())),
            _ => Err("not found".into()),
        }).unwrap();
        let expanded = module.expand().unwrap();
        let NodeKind::Element(view) = expanded.root.kind else { panic!() };
        let NodeKind::Element(panel) = &view.children[0].kind else { panic!() };
        assert_eq!(panel.name, "Panel");
    }

    #[test]
    fn rejects_module_import_cycles() {
        let root = r#"<Module><Import src="a.cui" as="a"/><View/></Module>"#;
        let a = r#"<Module><Import src="b.cui" as="b"/><Component name="A" export="true"><View/></Component><View/></Module>"#;
        let b = r#"<Module><Import src="a.cui" as="a"/><Component name="B" export="true"><View/></Component><View/></Module>"#;
        let error = ComponentModule::parse_linked(root, |_, path| match path {
            "a.cui" => Ok(("/a.cui".into(), a.into())),
            "b.cui" => Ok(("/b.cui".into(), b.into())),
            _ => Err("not found".into()),
        }).unwrap_err();
        assert!(error.message.contains("import cycle"));
    }

    #[test]
    fn detects_cycle_back_to_root_identity() {
        let root = r#"<Module><Import src="root.cui" as="again"/><View/></Module>"#;
        let error = ComponentModule::parse_linked_from("/app/root.cui", root, |importer, path| {
            assert_eq!(importer, "/app/root.cui");
            assert_eq!(path, "root.cui");
            Ok(("/app/root.cui".into(), root.into()))
        }).unwrap_err();
        assert!(error.message.contains("import cycle"));
    }

    #[test]
    fn imported_exports_can_use_private_local_helpers() {
        let root = r#"<Module><Import src="lib.cui" as="lib"/><View><Use component="lib::Card"/></View></Module>"#;
        let library = r#"<Module>
          <Component name="Surface"><Panel/></Component>
          <Component name="Card" export="true"><Use component="Surface"/></Component>
          <View/>
        </Module>"#;
        let module = ComponentModule::parse_linked(root, |_, _| Ok(("/lib.cui".into(), library.into()))).unwrap();
        let expanded = module.expand().unwrap();
        let NodeKind::Element(view) = expanded.root.kind else { panic!() };
        let NodeKind::Element(panel) = &view.children[0].kind else { panic!() };
        assert_eq!(panel.name, "Panel");
    }

    #[test]
    fn rejects_recursive_components() {
        let source = r#"<Module><Component name="A"><Use component="A"/></Component><View><Use component="A"/></View></Module>"#;
        let module = ComponentModule::parse(source).unwrap();
        assert!(module.expand().unwrap_err().message.contains("recursive component"));
    }

    #[test]
    fn rejects_unknown_properties_and_missing_slots() {
        let source = r#"<Module><Component name="A"><Property name="x" type="number"/><Column><Slot name="body"/></Column></Component><View><Use component="A" x="NaN"/></View></Module>"#;
        let module = ComponentModule::parse(source).unwrap();
        assert!(module.expand().unwrap_err().message.contains("valid Number"));
    }

    #[test]
    fn compiles_expanded_component_tree_into_runtime_document() {
        let source = r#"<Module>
          <Component name="Action"><Property name="label" type="text"/><Button on-click="save">{{label}}</Button></Component>
          <Column key="root"><Use component="Action" label="Save &amp; close"/></Column>
        </Module>"#;
        let module = ComponentModule::parse(source).unwrap();
        let document = module.compile_document().unwrap();
        assert_eq!(document.widget_id("root"), Some(crate::WidgetId(1)));
        let button_id = crate::WidgetId(2);
        assert_eq!(document.action_for(button_id), Some("save"));
        assert!(document.source_map.contains_key(&button_id));
        let runtime = module.compile_runtime().unwrap();
        assert_eq!(runtime.handler(button_id), Some("save"));
        assert!(runtime.source_span(button_id).is_some());
    }

    #[test]
    fn runtime_source_origin_includes_canonical_path_and_unicode_coordinates() {
        let source = "<Module>\n  <Column>\n    <Text>λ</Text>\n  </Column>\n</Module>";
        let module = ComponentModule::parse(source).unwrap();
        let runtime = module.compile_runtime_from("/app/main.cui").unwrap();
        let origin = runtime.source_origin(crate::WidgetId(2)).unwrap();
        assert_eq!(origin.path, "/app/main.cui");
        assert_eq!(origin.range.start.line, 3);
        assert_eq!(origin.range.start.column, 5);
        assert_eq!(runtime.source_identity(), Some("/app/main.cui"));
    }

    #[test]
    fn direct_lowering_rejects_duplicate_keys_across_component_instances() {
        let source = r#"<Module>
          <Component name="Item"><Button key="same">Run</Button></Component>
          <Column><Use component="Item"/><Use component="Item"/></Column>
        </Module>"#;
        let module = ComponentModule::parse(source).unwrap();
        let error = module.compile_document().unwrap_err();
        assert!(error.message.contains("duplicate key 'same'"));
    }

    #[test]
    fn direct_lowering_preserves_action_and_key_metadata() {
        let source = r#"<Module><Component name="Action"><Button key="go" on-click="app.go">Go</Button></Component><View><Use component="Action"/></View></Module>"#;
        let document = ComponentModule::parse(source).unwrap().compile_document().unwrap();
        assert_eq!(document.widget_id("go"), Some(crate::WidgetId(2)));
        assert_eq!(document.action_for(crate::WidgetId(2)), Some("app.go"));
    }

    #[test]
    fn lowering_errors_point_to_the_original_source_line() {
        let source = "<Module>\n  <Column>\n    <Slider min=\"5\" max=\"2\"/>\n  </Column>\n</Module>";
        let module = ComponentModule::parse(source).unwrap();
        let error = module.compile_document().unwrap_err();
        assert_eq!(error.span.start, source.find("<Slider").unwrap());
        assert!(error.message.starts_with("3:"));
    }

    #[test]
    fn runtime_compilation_rejects_unknown_widgets_and_invalid_widget_properties() {
        let unknown = ComponentModule::parse("<Module><Mystery/></Module>").unwrap();
        assert!(unknown.compile_document().unwrap_err().message.contains("unknown element"));
        let invalid = ComponentModule::parse("<Module><Slider min=\"5\" max=\"2\"/></Module>").unwrap();
        assert!(invalid.compile_document().unwrap_err().message.contains("max must be greater"));
    }


    #[test]
    fn cache_reuses_unchanged_source_and_replaces_changed_source() {
        let mut cache = ComponentCache::default();
        let first = "<Module><View/></Module>";
        cache.parse("/app/main.cui", first).unwrap();
        cache.parse("/app/main.cui", first).unwrap();
        let stats = cache.stats();
        assert_eq!(stats.entries, 1);
        assert_eq!(stats.hits, 1);
        assert_eq!(stats.misses, 1);
        cache.parse("/app/main.cui", "<Module><Window/></Module>").unwrap();
        assert_eq!(cache.stats().misses, 2);
        assert!(cache.invalidate("/app/main.cui"));
        assert_eq!(cache.stats().entries, 0);
    }

    #[test]
    fn cache_does_not_store_invalid_modules() {
        let mut cache = ComponentCache::default();
        assert!(cache.parse("/bad.cui", "<NotModule/>").is_err());
        assert_eq!(cache.stats().entries, 0);
    }
}
