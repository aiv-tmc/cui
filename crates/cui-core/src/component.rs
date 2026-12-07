//! Reusable, data-only component templates for declarative and embedded CUI.
//!
//! Component registration is explicit and host-owned. The core never reads files,
//! resolves paths, or executes code while expanding a component.

use std::collections::BTreeMap;
use std::fmt;

use crate::{Element, Widget, WidgetId};

/// A typed value supplied to a component property.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Text(String),
    Number(f32),
    Boolean(bool),
}

/// Declared type for a component property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyType { Text, Number, Boolean }

impl PropertyType {
    fn accepts(self, value: &PropertyValue) -> bool {
        match (self, value) {
            (Self::Text, PropertyValue::Text(_)) => true,
            (Self::Number, PropertyValue::Number(v)) => v.is_finite(),
            (Self::Boolean, PropertyValue::Boolean(_)) => true,
            _ => false,
        }
    }
}

/// Property declaration with an optional explicit type and default.
/// If no type is supplied, a default value determines the type; a required
/// untyped property accepts any `PropertyValue` for backwards compatibility.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentProperty {
    pub name: String,
    pub default: Option<PropertyValue>,
    pub value_type: Option<PropertyType>,
}

impl ComponentProperty {
    pub fn required(name: impl Into<String>) -> Self {
        Self { name: name.into(), default: None, value_type: None }
    }
    pub fn with_default(name: impl Into<String>, value: PropertyValue) -> Self {
        let value_type = Some(match &value { PropertyValue::Text(_) => PropertyType::Text, PropertyValue::Number(_) => PropertyType::Number, PropertyValue::Boolean(_) => PropertyType::Boolean });
        Self { name: name.into(), default: Some(value), value_type }
    }
    pub fn required_text(name: impl Into<String>) -> Self { Self { name: name.into(), default: None, value_type: Some(PropertyType::Text) } }
    pub fn required_number(name: impl Into<String>) -> Self { Self { name: name.into(), default: None, value_type: Some(PropertyType::Number) } }
    pub fn required_boolean(name: impl Into<String>) -> Self { Self { name: name.into(), default: None, value_type: Some(PropertyType::Boolean) } }
    pub fn typed_default(name: impl Into<String>, value_type: PropertyType, value: PropertyValue) -> Self {
        Self { name: name.into(), default: Some(value), value_type: Some(value_type) }
    }
}

/// Reusable element tree. `slot_path` identifies the child list that receives
/// caller-provided content; an empty path means the component root's children.
#[derive(Clone, Debug)]
pub struct ComponentDefinition {
    pub name: String,
    pub properties: Vec<ComponentProperty>,
    pub root: Element,
    /// Named insertion points. The `default` slot preserves the original API.
    pub slots: BTreeMap<String, Vec<usize>>,
}

impl ComponentDefinition {
    pub fn new(name: impl Into<String>, root: Element) -> Self {
        Self { name: name.into(), properties: Vec::new(), root, slots: BTreeMap::from([("default".into(), Vec::new())]) }
    }
    pub fn property(mut self, property: ComponentProperty) -> Self {
        self.properties.push(property);
        self
    }
    pub fn slot_at(mut self, path: Vec<usize>) -> Self {
        self.slots.insert("default".into(), path);
        self
    }
    /// Declares a named slot at a child-index path relative to the component root.
    pub fn named_slot(mut self, name: impl Into<String>, path: Vec<usize>) -> Self {
        self.slots.insert(name.into(), path);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComponentError {
    InvalidName(String),
    DuplicateComponent(String),
    UnknownComponent(String),
    DuplicateProperty(String),
    UnknownProperty(String),
    MissingProperty(String),
    InvalidPropertyType(String),
    InvalidSlotPath(Vec<usize>),
    DuplicateSlot(String),
    UnknownSlot(String),
    IdOverflow,
}
impl fmt::Display for ComponentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(n) => write!(f, "invalid component name '{n}'"),
            Self::DuplicateComponent(n) => write!(f, "component '{n}' is already registered"),
            Self::UnknownComponent(n) => write!(f, "unknown component '{n}'"),
            Self::DuplicateProperty(n) => write!(f, "duplicate component property '{n}'"),
            Self::UnknownProperty(n) => write!(f, "unknown component property '{n}'"),
            Self::MissingProperty(n) => write!(f, "missing required component property '{n}'"),
            Self::InvalidPropertyType(n) => write!(f, "invalid value for component property '{n}'"),
            Self::InvalidSlotPath(p) => write!(f, "component slot path {p:?} does not exist"),
            Self::DuplicateSlot(n) => write!(f, "duplicate component slot '{n}'"),
            Self::UnknownSlot(n) => write!(f, "unknown component slot '{n}'"),
            Self::IdOverflow => write!(f, "widget id space exhausted while expanding component"),
        }
    }
}
impl std::error::Error for ComponentError {}

/// Explicit registry for trusted, application-provided component templates.
#[derive(Clone, Debug, Default)]
pub struct ComponentRegistry {
    definitions: BTreeMap<String, ComponentDefinition>,
}

impl ComponentRegistry {
    pub fn new() -> Self { Self::default() }

    pub fn register(&mut self, definition: ComponentDefinition) -> Result<(), ComponentError> {
        if !valid_name(&definition.name) { return Err(ComponentError::InvalidName(definition.name)); }
        if self.definitions.contains_key(&definition.name) {
            return Err(ComponentError::DuplicateComponent(definition.name));
        }
        let mut seen = std::collections::BTreeSet::new();
        for property in &definition.properties {
            if !valid_name(&property.name) { return Err(ComponentError::InvalidName(property.name.clone())); }
            if !seen.insert(property.name.clone()) { return Err(ComponentError::DuplicateProperty(property.name.clone())); }
        }
        let mut slot_names = std::collections::BTreeSet::new();
        for (slot_name, path) in &definition.slots {
            if !valid_name(slot_name) { return Err(ComponentError::InvalidName(slot_name.clone())); }
            if !slot_names.insert(slot_name) { return Err(ComponentError::DuplicateSlot(slot_name.clone())); }
            if element_at_path(&definition.root, path).is_none() {
                return Err(ComponentError::InvalidSlotPath(path.clone()));
            }
        }
        self.definitions.insert(definition.name.clone(), definition);
        Ok(())
    }

    pub fn contains(&self, name: &str) -> bool { self.definitions.contains_key(name) }

    /// Backwards-compatible single-slot instantiation. Supplied children are
    /// inserted into the `default` slot.
    pub fn instantiate(
        &self,
        name: &str,
        values: &BTreeMap<String, PropertyValue>,
        slot_children: Vec<Element>,
        first_id: WidgetId,
    ) -> Result<Element, ComponentError> {
        self.instantiate_with_slots(name, values, BTreeMap::from([("default".into(), slot_children)]), first_id)
    }

    /// Instantiates a component with independently populated named slots.
    /// Every slot name is validated before any output tree is returned.
    pub fn instantiate_with_slots(
        &self,
        name: &str,
        values: &BTreeMap<String, PropertyValue>,
        slot_children: BTreeMap<String, Vec<Element>>,
        first_id: WidgetId,
    ) -> Result<Element, ComponentError> {
        let definition = self.definitions.get(name).ok_or_else(|| ComponentError::UnknownComponent(name.to_owned()))?;
        let declared: std::collections::BTreeSet<&str> = definition.properties.iter().map(|p| p.name.as_str()).collect();
        for key in values.keys() {
            if !declared.contains(key.as_str()) { return Err(ComponentError::UnknownProperty(key.clone())); }
        }
        for key in slot_children.keys() {
            if !definition.slots.contains_key(key) { return Err(ComponentError::UnknownSlot(key.clone())); }
        }
        let mut resolved = BTreeMap::new();
        for property in &definition.properties {
            let value = values.get(&property.name).or(property.default.as_ref())
                .ok_or_else(|| ComponentError::MissingProperty(property.name.clone()))?;
            let expected = property.value_type.or_else(|| property.default.as_ref().map(|default| match default {
                PropertyValue::Text(_) => PropertyType::Text,
                PropertyValue::Number(_) => PropertyType::Number,
                PropertyValue::Boolean(_) => PropertyType::Boolean,
            }));
            if expected.is_some_and(|kind| !kind.accepts(value)) {
                return Err(ComponentError::InvalidPropertyType(property.name.clone()));
            }
            resolved.insert(property.name.clone(), value.clone());
        }
        let mut root = definition.root.clone();
        substitute_tree(&mut root, &resolved)?;
        for (slot_name, children) in slot_children {
            let path = definition.slots.get(&slot_name).expect("slot names validated above");
            let target = element_at_path_mut(&mut root, path)
                .ok_or_else(|| ComponentError::InvalidSlotPath(path.clone()))?;
            target.children.extend(children);
        }
        let mut next = first_id.0;
        remap_ids(&mut root, &mut next)?;
        Ok(root)
    }
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn property_text(value: &PropertyValue, name: &str) -> Result<String, ComponentError> {
    match value {
        PropertyValue::Text(v) => Ok(v.clone()),
        PropertyValue::Number(v) if v.is_finite() => Ok(v.to_string()),
        PropertyValue::Boolean(v) => Ok(v.to_string()),
        _ => Err(ComponentError::InvalidPropertyType(name.to_owned())),
    }
}

fn interpolate(input: &str, values: &BTreeMap<String, PropertyValue>) -> Result<String, ComponentError> {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find("}}").ok_or_else(|| ComponentError::InvalidPropertyType("unterminated interpolation".into()))?;
        let name = after[..end].trim();
        let value = values.get(name).ok_or_else(|| ComponentError::UnknownProperty(name.to_owned()))?;
        output.push_str(&property_text(value, name)?);
        rest = &after[end + 2..];
    }
    output.push_str(rest);
    Ok(output)
}

fn substitute_tree(element: &mut Element, values: &BTreeMap<String, PropertyValue>) -> Result<(), ComponentError> {
    match &mut element.widget {
        Widget::Text { value, .. } => *value = interpolate(value, values)?,
        Widget::Button { label, .. } | Widget::Toggle { label, .. } => *label = interpolate(label, values)?,
        Widget::IconButton { icon, label, .. } => { *icon = interpolate(icon, values)?; *label = interpolate(label, values)?; }
        Widget::TextField { value, placeholder, .. } => { *value = interpolate(value, values)?; *placeholder = interpolate(placeholder, values)?; }
        Widget::Image { source, .. } | Widget::Video { source } => *source = interpolate(source, values)?,
        _ => {}
    }
    element.semantics.label = interpolate(&element.semantics.label, values)?;
    element.semantics.description = interpolate(&element.semantics.description, values)?;
    for child in &mut element.children { substitute_tree(child, values)?; }
    Ok(())
}

fn element_at_path<'a>(root: &'a Element, path: &[usize]) -> Option<&'a Element> {
    let mut current = root;
    for index in path { current = current.children.get(*index)?; }
    Some(current)
}

fn element_at_path_mut<'a>(root: &'a mut Element, path: &[usize]) -> Option<&'a mut Element> {
    let mut current = root;
    for index in path { current = current.children.get_mut(*index)?; }
    Some(current)
}

fn remap_ids(element: &mut Element, next: &mut u64) -> Result<(), ComponentError> {
    element.id = WidgetId(*next);
    *next = next.checked_add(1).ok_or(ComponentError::IdOverflow)?;
    for child in &mut element.children { remap_ids(child, next)?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    fn template() -> ComponentDefinition {
        let root = Element::new(WidgetId(90), Widget::Container)
            .child(Element::new(WidgetId(91), Widget::Text { value: "Hello, {{name}}".into(), size: 16.0, color: Color::WHITE }));
        ComponentDefinition::new("GreetingCard", root)
            .property(ComponentProperty::required("name"))
            .property(ComponentProperty::with_default("subtitle", PropertyValue::Text("Welcome".into())))
    }

    #[test]
    fn expands_typed_properties_and_remaps_ids() {
        let mut registry = ComponentRegistry::new();
        registry.register(template()).unwrap();
        let values = BTreeMap::from([("name".into(), PropertyValue::Text("Ada".into()))]);
        let tree = registry.instantiate("GreetingCard", &values, vec![], WidgetId(10)).unwrap();
        assert_eq!(tree.id, WidgetId(10));
        assert_eq!(tree.children[0].id, WidgetId(11));
        assert!(matches!(&tree.children[0].widget, Widget::Text { value, .. } if value == "Hello, Ada"));
    }

    #[test]
    fn rejects_missing_and_unknown_properties() {
        let mut registry = ComponentRegistry::new();
        registry.register(template()).unwrap();
        assert_eq!(registry.instantiate("GreetingCard", &BTreeMap::new(), vec![], WidgetId(1)).unwrap_err(), ComponentError::MissingProperty("name".into()));
        let values = BTreeMap::from([("name".into(), PropertyValue::Text("Ada".into())), ("typo".into(), PropertyValue::Text("x".into()))]);
        assert_eq!(registry.instantiate("GreetingCard", &values, vec![], WidgetId(1)).unwrap_err(), ComponentError::UnknownProperty("typo".into()));
    }

    #[test]
    fn inserts_slot_children_at_explicit_path() {
        let root = Element::new(WidgetId(1), Widget::Container).child(Element::new(WidgetId(2), Widget::Container));
        let mut registry = ComponentRegistry::new();
        registry.register(ComponentDefinition::new("Panel", root).slot_at(vec![0])).unwrap();
        let content = Element::new(WidgetId(500), Widget::Text { value: "body".into(), size: 12.0, color: Color::WHITE });
        let tree = registry.instantiate("Panel", &BTreeMap::new(), vec![content], WidgetId(1)).unwrap();
        assert_eq!(tree.children[0].children.len(), 1);
        assert_eq!(tree.children[0].children[0].id, WidgetId(3));
    }

    #[test]
    fn rejects_duplicate_component_and_invalid_slot_path() {
        let mut registry = ComponentRegistry::new();
        registry.register(template()).unwrap();
        assert_eq!(registry.register(template()).unwrap_err(), ComponentError::DuplicateComponent("GreetingCard".into()));
        let mut other = ComponentRegistry::new();
        other.register(ComponentDefinition::new("Empty", Element::new(WidgetId(1), Widget::Container)).slot_at(vec![4])).unwrap();
        assert!(matches!(other.instantiate("Empty", &BTreeMap::new(), vec![Element::new(WidgetId(2), Widget::Spacer)], WidgetId(1)), Err(ComponentError::InvalidSlotPath(_))));
    }

    #[test]
    fn explicit_property_types_are_checked() {
        let root = Element::new(WidgetId(1), Widget::Container);
        let mut registry = ComponentRegistry::new();
        registry.register(ComponentDefinition::new("Typed", root)
            .property(ComponentProperty::required_number("count"))).unwrap();
        let wrong = BTreeMap::from([("count".into(), PropertyValue::Text("many".into()))]);
        assert_eq!(registry.instantiate("Typed", &wrong, vec![], WidgetId(1)).unwrap_err(),
            ComponentError::InvalidPropertyType("count".into()));
        let right = BTreeMap::from([("count".into(), PropertyValue::Number(3.0))]);
        assert!(registry.instantiate("Typed", &right, vec![], WidgetId(1)).is_ok());
    }

    #[test]
    fn rejects_non_finite_number_properties() {
        let root = Element::new(WidgetId(1), Widget::Container);
        let mut registry = ComponentRegistry::new();
        registry.register(ComponentDefinition::new("Finite", root)
            .property(ComponentProperty::required_number("value"))).unwrap();
        let values = BTreeMap::from([("value".into(), PropertyValue::Number(f32::NAN))]);
        assert!(matches!(registry.instantiate("Finite", &values, vec![], WidgetId(1)),
            Err(ComponentError::InvalidPropertyType(name)) if name == "value"));
    }


    #[test]
    fn inserts_multiple_named_slots_and_remaps_all_ids() {
        let root = Element::new(WidgetId(1), Widget::Container)
            .child(Element::new(WidgetId(2), Widget::Container))
            .child(Element::new(WidgetId(3), Widget::Container));
        let mut registry = ComponentRegistry::new();
        registry.register(ComponentDefinition::new("Card", root)
            .named_slot("header", vec![0])
            .named_slot("footer", vec![1])).unwrap();
        let slots = BTreeMap::from([
            ("header".into(), vec![Element::new(WidgetId(80), Widget::Spacer)]),
            ("footer".into(), vec![Element::new(WidgetId(81), Widget::Spacer)]),
        ]);
        let tree = registry.instantiate_with_slots("Card", &BTreeMap::new(), slots, WidgetId(10)).unwrap();
        assert_eq!(tree.children[0].children[0].id, WidgetId(12));
        assert_eq!(tree.children[1].children[0].id, WidgetId(14));
    }

    #[test]
    fn rejects_unknown_slot_and_invalid_slot_path_at_registration() {
        let root = Element::new(WidgetId(1), Widget::Container);
        let mut registry = ComponentRegistry::new();
        assert!(matches!(registry.register(ComponentDefinition::new("Bad", root.clone())
            .named_slot("missing", vec![4])), Err(ComponentError::InvalidSlotPath(_))));
        registry.register(ComponentDefinition::new("Good", root)).unwrap();
        assert_eq!(registry.instantiate_with_slots("Good", &BTreeMap::new(),
            BTreeMap::from([("typo".into(), vec![])]), WidgetId(1)).unwrap_err(),
            ComponentError::UnknownSlot("typo".into()));
    }

}
