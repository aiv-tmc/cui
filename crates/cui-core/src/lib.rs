//! CUI — Colibry User Interface.
//!
//! CUI deliberately does not depend on Qt, GTK, a window system, or a GPU API.
//! It owns the UI model, layout, input semantics, theme tokens and animation
//! state. A renderer backend (software, WGPU, or a host-provided implementation)
//! consumes the resulting [`DrawList`].
//!
//! The crate is intentionally small and backend-neutral so it can be shared by
//! Colibry OS components without forcing every application to use the same
//! windowing or graphics implementation.

#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

use std::collections::BTreeMap;

/// CUI library version, matching the workspace release.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Backend-neutral text layout, selection and caret geometry.
pub mod text;

/// TrueType/OpenType glyph rasterization, enabled by `font-rasterizer`.
#[cfg(feature = "font-rasterizer")]
pub mod font_rasterizer;

/// Portable CPU renderer, enabled by the `software-renderer` feature.
#[cfg(feature = "software-renderer")]
pub mod software;

/// Typed resource identity, cache deduplication and host-driven lifecycle.
pub mod resource;

/// Bounded priority scheduling for host-executed asynchronous resource loads.
pub mod resource_queue;

/// Backend-neutral glyph atlas packing metadata for text renderers.
pub mod glyph_atlas;

/// CPU-side R8 coverage bitmap storage for glyph atlas pages.
pub mod glyph_bitmap;

/// Declarative `.cui` document parser and embedded-tree bridge.
pub mod document;

/// Host-resolved multi-file `.cui` bundles with import validation.
pub mod bundle;

/// Reusable, host-registered component templates and slot expansion.
pub mod component;

/// Data-only declarative component declarations and AST expansion.
pub mod component_language;

/// Source-preserving syntax tree used by declarative compiler passes.
pub mod syntax;

/// UTF-8 source indexing and diagnostic coordinate conversion.
pub mod source;

/// Declarative `.cuis` style sheets, design tokens and state selectors.
pub mod style;

/// Declarative document parsing and shared runtime API.
pub mod declarative {
    pub use crate::document::{DocumentError, DocumentRuntime, RuntimeAction, UiDocument};
    pub use crate::bundle::{BundleError, DocumentLoader, LoadedDocument, SourceDiagnostic, StyledDocument};
    pub use crate::component::{ComponentDefinition, ComponentError, ComponentProperty, ComponentRegistry, PropertyType, PropertyValue};
    pub use crate::component_language::{ComponentCache, ComponentCacheStats, ComponentCompileError, ComponentDecl, ComponentModule, ComponentPropertyDecl, ComponentValueType};
    pub use crate::syntax::{Attribute, ElementNode, Node, NodeKind, SourceSpan, SyntaxDocument, SyntaxError};
    pub use crate::source::{SourceIndex, SourceLocation, SourceOrigin, SourceRange};
    pub use crate::style::{ElementState, StyleContext, StyleEnvironment, StyleError, StyleNode, StyleSheet};
}
/// Widget model and semantic metadata.
pub mod widgets {
    pub use crate::{AccessibilityRole, Element, Semantics, Style, Widget, WidgetId};
}
/// Geometry and layout primitives.
pub mod layout {
    pub use crate::{Align, Axis, Insets, Justify, Layout, Point, Rect, Size, ViewportClass};
}
/// Input events and semantic actions.
pub mod input {
    pub use crate::{Action, InputEvent, PointerButton};
}
/// Deterministic frame-driven animation primitives.
pub mod animation {
    pub use crate::{AnimationStore, Easing, Tween};
}
/// Application lifecycle contract.
pub mod application {
    pub use crate::{AppCommand, AppEnvironment, AppEvent, AppId, AppIdError, AppMetadata,
        Application, BuildContext, DeviceClass, PlatformKind};
}
/// Renderer-neutral drawing contract.
pub mod rendering {
    pub use crate::{Color, DrawCommand, DrawList, DrawListError, Renderer};
}

/// Stable reverse-domain-style identifier for a CUI application (for example
/// `org.colibry.peek`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppId(String);

impl AppId {
    pub fn new(value: impl Into<String>) -> Result<Self, AppIdError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= 255
            && value.split('.').count() >= 2
            && value.split('.').all(|part| {
                !part.is_empty()
                    && part.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
                    && part.as_bytes()[0].is_ascii_alphanumeric()
                    && part.as_bytes()[part.len() - 1].is_ascii_alphanumeric()
            });
        if valid { Ok(Self(value)) } else { Err(AppIdError) }
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

impl std::fmt::Display for AppId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Error returned when an [`AppId`] fails validation.
pub struct AppIdError;

impl std::fmt::Display for AppIdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("application ID must contain at least two valid dot-separated segments")
    }
}

impl std::error::Error for AppIdError {}

#[derive(Clone, Debug, PartialEq, Eq)]
/// Static metadata describing an application to the host.
pub struct AppMetadata {
    pub id: AppId,
    pub name: String,
    pub version: String,
    pub description: String,
}

impl AppMetadata {
    pub fn new(id: AppId, name: impl Into<String>, version: impl Into<String>) -> Self {
        Self { id, name: name.into(), version: version.into(), description: String::new() }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Broad input device class reported by the host environment.
pub enum DeviceClass {
    #[default]
    Desktop,
    Laptop,
    Tablet,
    Phone,
    Television,
    Watch,
    VrHeadset,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Host platform family.
pub enum PlatformKind {
    #[default]
    ColibryOs,
    Linux,
    Other,
}

/// Information supplied by the host application runtime, never queried by CUI
/// from global OS state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppEnvironment {
    pub platform: PlatformKind,
    pub device: DeviceClass,
    pub display: DisplayMetrics,
    pub reduced_motion: bool,
    pub high_contrast: bool,
}

impl Default for AppEnvironment {
    fn default() -> Self {
        Self {
            platform: PlatformKind::ColibryOs,
            device: DeviceClass::Desktop,
            display: DisplayMetrics {
                logical_size: Size { width: 1280.0, height: 800.0 },
                scale_factor: 1.0,
                refresh_rate_hz: 60.0,
            },
            reduced_motion: false,
            high_contrast: false,
        }
    }
}

/// Builder context owned by the host. Keep it alive across view rebuilds so
/// sequentially allocated widget IDs remain stable between frames.
#[derive(Clone, Debug)]
pub struct BuildContext {
    environment: AppEnvironment,
    theme: Theme,
    next_id: u64,
}

impl BuildContext {
    pub fn new(environment: AppEnvironment, theme: Theme) -> Self {
        Self { environment, theme, next_id: 1 }
    }

    pub fn environment(&self) -> AppEnvironment { self.environment }
    pub fn theme(&self) -> Theme { self.theme }
    pub fn viewport(&self) -> ViewportClass { self.environment.display.viewport_class() }

    pub fn allocate_id(&mut self) -> WidgetId {
        let id = WidgetId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }
}

#[derive(Clone, Debug, PartialEq)]
/// Lifecycle and windowing events delivered to an application.
pub enum AppEvent {
    EnvironmentChanged(AppEnvironment),
    ThemeChanged(Theme),
    Suspended,
    Resumed,
    CloseRequested,
}

/// Commands are requests to the host. CUI does not perform I/O, launch
/// processes, access the clipboard, or display notifications itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppCommand {
    OpenUri(String),
    OpenFile(String),
    SetClipboard(String),
    ReadClipboard,
    Notify { title: String, body: String },
    SetWindowTitle(String),
    RequestRedraw,
    Exit,
}

/// Implement this trait to connect an application to a CUI host runtime.
/// Domain state and all side effects remain owned by the application/host.
pub trait Application {
    fn metadata(&self) -> AppMetadata;
    fn view(&mut self, context: &mut BuildContext) -> Element;

    fn on_action(&mut self, _action: Action) -> Vec<AppCommand> { Vec::new() }
    fn on_event(&mut self, _event: AppEvent) -> Vec<AppCommand> { Vec::new() }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// A 2D point in logical pixels.
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// A width/height pair in logical pixels.
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// Symmetric or per-edge padding values.
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Insets {
    pub const fn all(value: f32) -> Self {
        Self { top: value, right: value, bottom: value, left: value }
    }

    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self { top: vertical, right: horizontal, bottom: vertical, left: horizontal }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// An axis-aligned rectangle in logical pixels.
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn contains(self, point: Point) -> bool {
        point.x >= self.x && point.y >= self.y
            && point.x <= self.x + self.width
            && point.y <= self.y + self.height
    }

    pub fn inset(self, insets: Insets) -> Self {
        Self {
            x: self.x + insets.left,
            y: self.y + insets.top,
            width: (self.width - insets.left - insets.right).max(0.0),
            height: (self.height - insets.top - insets.bottom).max(0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// An sRGB color with 8-bit channels.
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const BLACK: Self = Self::rgb(0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// Stable identity of an element within one UI tree, used to route actions.
pub struct WidgetId(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Direction of a container layout.
pub enum Axis { #[default] Vertical, Horizontal }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Cross-axis alignment of children inside a container.
pub enum Align { #[default] Start, Center, End, Stretch }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Main-axis distribution of children inside a container.
pub enum Justify { #[default] Start, Center, End, SpaceBetween }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Mouse or stylus button.
pub enum PointerButton { #[default] Primary, Secondary, Middle }

#[derive(Clone, Debug, PartialEq)]
/// Leaf content of an element: containers, text, inputs and indicators.
pub enum Widget {
    Container,
    Text { value: String, size: f32, color: Color },
    Button { label: String, enabled: bool },
    IconButton { icon: String, label: String, enabled: bool },
    Slider { value: f32, min: f32, max: f32, step: f32 },
    Toggle { checked: bool, label: String },
    TextField { value: String, placeholder: String, editable: bool },
    Progress { value: f32 },
    Divider,
    Image { source: String, fit: ImageFit },
    Video { source: String },
    /// An inert visual overlay: when `rect` is set, a stroked rectangle is
    /// drawn relative to the widget's own laid-out rect. Hosts use it to
    /// render selection regions on top of another widget (for example a crop
    /// marquee over an image) without intercepting any input.
    Selection { rect: Option<Rect>, color: Color },
    Spacer,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// How an image is scaled into its frame.
pub enum ImageFit { #[default] Contain, Cover, Fill }

#[derive(Clone, Debug, PartialEq)]
/// Layout directives applied to an element during the layout pass.
pub struct Layout {
    pub axis: Axis,
    pub gap: f32,
    pub padding: Insets,
    pub align: Align,
    pub justify: Justify,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub flex: f32,
    /// Translation applied to the laid-out rect without affecting flow. Lets a
    /// host pan a child inside its parent's content box; the parent still clips
    /// the translated child, so the offset acts as a viewport pan.
    pub offset: Point,
    /// Marks the container as vertically scrollable along its main axis.
    /// Children keep their natural main-axis size (give them no `flex`), may
    /// overflow the content box, and are clipped to it; the host drives the
    /// offset with `Ui::scroll_by`, typically from `Action::Scrolled`.
    pub scroll: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            axis: Axis::Vertical,
            gap: 0.0,
            padding: Insets::default(),
            align: Align::Stretch,
            justify: Justify::Start,
            width: None,
            height: None,
            flex: 0.0,
            offset: Point::default(),
            scroll: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
/// Visual treatment of an element: colors, radius and opacity.
pub struct Style {
    pub background: Color,
    /// Surface treatment. Grain and frosted glass are renderer-neutral material hints.
    pub material: Material,
    pub foreground: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: f32,
    pub opacity: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            background: Color::TRANSPARENT,
            material: Material::Solid,
            foreground: Color::WHITE,
            border: Color::TRANSPARENT,
            border_width: 0.0,
            radius: 0.0,
            opacity: 1.0,
        }
    }
}

/// Renderer-neutral surface treatment. `FrostedGlass` describes a translucent
/// tinted surface with subtle grain; backends may add backdrop blur when available.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Material {
    Solid,
    Grain { amount: f32, scale: f32, seed: u32 },
    FrostedGlass { tint: Color, opacity: f32, grain: f32, blur_radius: f32, seed: u32 },
}

impl Default for Material { fn default() -> Self { Self::Solid } }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Semantic role announced to assistive technologies.
pub enum AccessibilityRole {
    #[default]
    Generic,
    Group,
    Text,
    Button,
    Checkbox,
    Slider,
    TextField,
    Image,
    Progress,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// Accessibility annotation attached to an element.
pub struct Semantics {
    pub role: AccessibilityRole,
    pub label: String,
    pub description: String,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
/// A node of the declarative UI tree: widget, layout, style and children.
pub struct Element {
    pub id: WidgetId,
    pub widget: Widget,
    pub layout: Layout,
    pub style: Style,
    pub semantics: Semantics,
    pub children: Vec<Element>,
}

impl Element {
    pub fn new(id: WidgetId, widget: Widget) -> Self {
        Self {
            id,
            widget,
            layout: Layout::default(),
            style: Style::default(),
            semantics: Semantics::default(),
            children: Vec::new(),
        }
    }

    pub fn with_semantics(mut self, semantics: Semantics) -> Self {
        self.semantics = semantics;
        self
    }

    pub fn child(mut self, child: Element) -> Self {
        self.children.push(child);
        self
    }

    pub fn with_layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }

    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
/// Normalized pointer, touch and keyboard input delivered by the host.
pub enum InputEvent {
    PointerMoved(Point),
    PointerDown { position: Point, button: PointerButton },
    PointerUp { position: Point, button: PointerButton },
    PointerWheel { position: Point, delta: Point },
    TouchStarted { id: u64, position: Point },
    TouchMoved { id: u64, position: Point },
    TouchEnded { id: u64, position: Point },
    KeyDown { key: String, repeat: bool },
    KeyUp { key: String },
    TextInput(String),
    FocusLost,
}

#[derive(Clone, Debug, PartialEq)]
/// High-level UI event produced by dispatching an [`InputEvent`].
pub enum Action {
    Clicked(WidgetId),
    SliderChanged { id: WidgetId, value: f32 },
    ToggleChanged { id: WidgetId, checked: bool },
    FocusChanged(Option<WidgetId>),
    KeyPressed(String),
    TextEntered(String),
    TextChanged { id: WidgetId, value: String },
    Scrolled { id: WidgetId, delta: Point },
}

#[derive(Clone, Debug, PartialEq)]
/// A retained rendering primitive emitted by the layout pass.
pub enum DrawCommand {
    RoundedRect { rect: Rect, radius: f32, fill: Color, stroke: Color, stroke_width: f32, opacity: f32 },
    MaterialRect { rect: Rect, radius: f32, material: Material, stroke: Color, stroke_width: f32 },
    Text { position: Point, value: &'static str, size: f32, color: Color },
    TextOwned { position: Point, value: String, size: f32, color: Color },
    Image { rect: Rect, source: String, fit: ImageFit, opacity: f32 },
    Video { rect: Rect, source: String, opacity: f32 },
    /// Restricts subsequent draw commands to the intersection with this rect.
    ClipPush { rect: Rect },
    /// Restores the previous clipping region.
    ClipPop,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// The ordered set of draw commands describing one laid-out frame.
pub struct DrawList {
    pub commands: Vec<DrawCommand>,
}

impl DrawList {
    pub fn push(&mut self, command: DrawCommand) { self.commands.push(command); }

    /// Validates structural invariants before a renderer consumes this list.
    /// Clip scopes must be balanced and all geometry/opacity values finite.
    pub fn validate(&self) -> Result<(), DrawListError> {
        let mut depth = 0usize;
        for (index, command) in self.commands.iter().enumerate() {
            match command {
                DrawCommand::ClipPush { rect } => {
                    validate_rect(*rect).map_err(|_| DrawListError::InvalidGeometry { command: index })?;
                    depth = depth.saturating_add(1);
                }
                DrawCommand::ClipPop => {
                    if depth == 0 { return Err(DrawListError::UnbalancedClipPop { command: index }); }
                    depth -= 1;
                }
                DrawCommand::RoundedRect { rect, radius, stroke_width, opacity, .. } => {
                    validate_rect(*rect).map_err(|_| DrawListError::InvalidGeometry { command: index })?;
                    if !radius.is_finite() || !stroke_width.is_finite() || !opacity.is_finite() {
                        return Err(DrawListError::InvalidGeometry { command: index });
                    }
                }
                DrawCommand::MaterialRect { rect, radius, material, stroke_width, .. } => {
                    validate_rect(*rect).map_err(|_| DrawListError::InvalidGeometry { command: index })?;
                    if !radius.is_finite() || !stroke_width.is_finite() || !material_is_finite(*material) {
                        return Err(DrawListError::InvalidGeometry { command: index });
                    }
                }
                DrawCommand::Text { position, size, .. } | DrawCommand::TextOwned { position, size, .. } => {
                    if !position.x.is_finite() || !position.y.is_finite() || !size.is_finite() || *size < 0.0 {
                        return Err(DrawListError::InvalidGeometry { command: index });
                    }
                }
                DrawCommand::Image { rect, opacity, .. } | DrawCommand::Video { rect, opacity, .. } => {
                    validate_rect(*rect).map_err(|_| DrawListError::InvalidGeometry { command: index })?;
                    if !opacity.is_finite() { return Err(DrawListError::InvalidGeometry { command: index }); }
                }
            }
        }
        if depth != 0 { return Err(DrawListError::UnclosedClipScopes { remaining: depth }); }
        Ok(())
    }
}

/// Structural validation failures for renderer-neutral draw lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawListError {
    InvalidGeometry { command: usize },
    UnbalancedClipPop { command: usize },
    UnclosedClipScopes { remaining: usize },
}

impl std::fmt::Display for DrawListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidGeometry { command } => write!(f, "draw command {command} contains invalid geometry"),
            Self::UnbalancedClipPop { command } => write!(f, "draw command {command} pops an empty clip stack"),
            Self::UnclosedClipScopes { remaining } => write!(f, "draw list ends with {remaining} unclosed clip scope(s)"),
        }
    }
}
impl std::error::Error for DrawListError {}

fn validate_rect(rect: Rect) -> Result<(), ()> {
    if rect.x.is_finite() && rect.y.is_finite() && rect.width.is_finite() && rect.height.is_finite()
        && rect.width >= 0.0 && rect.height >= 0.0
        && (rect.x + rect.width).is_finite() && (rect.y + rect.height).is_finite() { Ok(()) } else { Err(()) }
}

fn material_is_finite(material: Material) -> bool {
    match material {
        Material::Solid => true,
        Material::Grain { amount, scale, .. } => amount.is_finite() && scale.is_finite(),
        Material::FrostedGlass { opacity, grain, blur_radius, .. } => opacity.is_finite() && grain.is_finite() && blur_radius.is_finite(),
    }
}

/// Implemented by a platform renderer. CUI owns no native window or GPU object.
pub trait Renderer {
    type Error;
    fn render(&mut self, size: Size, commands: &DrawList) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Easing curve used by [`Tween`].
pub enum Easing { Linear, #[default] EaseOutCubic, EaseInOutCubic, EaseOutBack }

#[derive(Clone, Copy, Debug, PartialEq)]
/// A single animated value with its own easing and duration.
pub struct Tween {
    pub from: f32,
    pub to: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub easing: Easing,
}

impl Tween {
    pub fn new(from: f32, to: f32, duration: f32, easing: Easing) -> Self {
        Self { from, to, elapsed: 0.0, duration: duration.max(0.0001), easing }
    }

    pub fn advance(&mut self, delta_seconds: f32) -> (f32, bool) {
        self.elapsed = (self.elapsed + delta_seconds.max(0.0)).min(self.duration);
        let t = (self.elapsed / self.duration).clamp(0.0, 1.0);
        let eased = match self.easing {
            Easing::Linear => t,
            Easing::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
            Easing::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Easing::EaseOutBack => {
                let c1 = 1.70158;
                let c3 = c1 + 1.0;
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
        };
        (self.from + (self.to - self.from) * eased, self.elapsed >= self.duration)
    }
}

#[derive(Clone, Debug, Default)]
/// Collection of active tweens keyed by widget id.
pub struct AnimationStore {
    tracks: BTreeMap<(WidgetId, String), Tween>,
    values: BTreeMap<(WidgetId, String), f32>,
}

impl AnimationStore {
    pub fn animate(
        &mut self,
        widget: WidgetId,
        property: impl Into<String>,
        from: f32,
        to: f32,
        duration: f32,
        easing: Easing,
    ) {
        let key = (widget, property.into());
        self.values.insert(key.clone(), from);
        self.tracks.insert(key, Tween::new(from, to, duration, easing));
    }

    pub fn value(&self, widget: WidgetId, property: &str) -> Option<f32> {
        self.values.get(&(widget, property.to_owned())).copied()
    }

    pub fn advance(&mut self, delta_seconds: f32) {
        let keys: Vec<_> = self.tracks.keys().cloned().collect();
        for key in keys {
            if let Some(track) = self.tracks.get_mut(&key) {
                let (value, done) = track.advance(delta_seconds);
                self.values.insert(key.clone(), value);
                if done { self.tracks.remove(&key); }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Named color and spacing tokens used to build and render styles.
pub struct Theme {
    pub surface: Color,
    pub surface_elevated: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub border: Color,
    pub danger: Color,
    pub success: Color,
    pub radius_small: f32,
    pub radius_medium: f32,
    pub radius_large: f32,
    pub spacing: f32,
}

impl Theme {
    pub const COLIBRY_DARK: Self = Self {
        surface: Color::rgb(18, 20, 25),
        surface_elevated: Color::rgb(31, 35, 43),
        text: Color::rgb(239, 242, 248),
        text_muted: Color::rgb(153, 163, 180),
        accent: Color::rgb(116, 151, 255),
        accent_hover: Color::rgb(145, 172, 255),
        border: Color::rgb(61, 70, 85),
        danger: Color::rgb(235, 92, 104),
        success: Color::rgb(84, 190, 145),
        radius_small: 8.0,
        radius_medium: 14.0,
        radius_large: 20.0,
        spacing: 8.0,
    };

    pub const COLIBRY_LIGHT: Self = Self {
        surface: Color::rgb(246, 247, 250),
        surface_elevated: Color::WHITE,
        text: Color::rgb(27, 31, 39),
        text_muted: Color::rgb(103, 111, 124),
        accent: Color::rgb(55, 98, 220),
        accent_hover: Color::rgb(38, 79, 194),
        border: Color::rgb(218, 222, 230),
        danger: Color::rgb(194, 48, 65),
        success: Color::rgb(28, 132, 88),
        radius_small: 8.0,
        radius_medium: 14.0,
        radius_large: 20.0,
        spacing: 8.0,
    };

    pub const HIGH_CONTRAST: Self = Self {
        surface: Color::BLACK,
        surface_elevated: Color::rgb(16, 16, 16),
        text: Color::WHITE,
        text_muted: Color::rgb(230, 230, 230),
        accent: Color::rgb(255, 230, 0),
        accent_hover: Color::rgb(255, 245, 90),
        border: Color::WHITE,
        danger: Color::rgb(255, 90, 90),
        success: Color::rgb(90, 255, 150),
        radius_small: 2.0,
        radius_medium: 2.0,
        radius_large: 2.0,
        spacing: 8.0,
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One node of the exported accessibility tree.
pub struct AccessibilityNode {
    pub id: WidgetId,
    pub role: AccessibilityRole,
    pub label: String,
    pub description: String,
    pub disabled: bool,
    pub children: Vec<AccessibilityNode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Responsive breakpoint class of the current viewport.
pub enum ViewportClass {
    Compact,
    Medium,
    Expanded,
    Large,
}

impl ViewportClass {
    pub fn from_width(width: f32) -> Self {
        if width < 600.0 {
            Self::Compact
        } else if width < 900.0 {
            Self::Medium
        } else if width < 1440.0 {
            Self::Expanded
        } else {
            Self::Large
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Physical and logical display geometry reported by the host.
pub struct DisplayMetrics {
    pub logical_size: Size,
    pub scale_factor: f32,
    pub refresh_rate_hz: f32,
}

impl DisplayMetrics {
    pub fn viewport_class(self) -> ViewportClass {
        ViewportClass::from_width(self.logical_size.width)
    }

    pub fn physical_size(self) -> Size {
        Size {
            width: self.logical_size.width * self.scale_factor.max(0.1),
            height: self.logical_size.height * self.scale_factor.max(0.1),
        }
    }
}

#[derive(Clone, Debug, Default)]
/// Snapshot of interactive widget state (focus, hover, values) kept between frames.
pub struct UiState {
    pub pointer: Point,
    pub focused: Option<WidgetId>,
    pub hovered: Option<WidgetId>,
    pub pressed: Option<WidgetId>,
    pub animations: AnimationStore,
    /// Current scroll offset (pixels) for each scroll-enabled container.
    pub scroll_offsets: BTreeMap<WidgetId, f32>,
}

impl UiState {
    pub fn advance(&mut self, delta_seconds: f32) { self.animations.advance(delta_seconds); }
}

/// A backend-independent UI tree and state container.
#[derive(Clone, Debug)]
pub struct Ui {
    pub root: Element,
    pub state: UiState,
    bounds: BTreeMap<WidgetId, Rect>,
    hit_bounds: BTreeMap<WidgetId, Rect>,
    hit_order: Vec<WidgetId>,
    /// Maximum scroll offset per container, measured during the last layout.
    scroll_max: BTreeMap<WidgetId, f32>,
    next_id: u64,
}

impl Ui {
    pub fn new(root: Element) -> Self {
        let next_id = max_widget_id(&root).saturating_add(1);
        Self { root, state: UiState::default(), bounds: BTreeMap::new(), hit_bounds: BTreeMap::new(), hit_order: Vec::new(), scroll_max: BTreeMap::new(), next_id }
    }

    pub fn allocate_id(&mut self) -> WidgetId {
        let id = WidgetId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn layout(&mut self, bounds: Rect) -> DrawList {
        self.bounds.clear();
        self.hit_bounds.clear();
        self.hit_order.clear();
        self.scroll_max.clear();
        let mut draw = DrawList::default();
        layout_element(&self.root, bounds, bounds, &mut self.bounds, &mut self.hit_bounds, &mut self.hit_order, &self.state.scroll_offsets, &mut self.scroll_max, &mut draw);
        // Give interactive controls a consistent, backend-independent hover/focus affordance.
        let is_interactive = |id| matches!(
            find_widget(&self.root, id),
            Some(Widget::Button { enabled: true, .. }
                | Widget::IconButton { enabled: true, .. }
                | Widget::Toggle { .. }
                | Widget::Slider { .. }
                | Widget::TextField { editable: true, .. })
        );
        let highlighted = self.state.hovered.filter(|id| is_interactive(*id))
            .or_else(|| self.state.focused.filter(|id| is_interactive(*id)));
        if let Some(id) = highlighted {
            if is_interactive(id) {
                if let Some(rect) = self.bounds.get(&id).copied() {
                    draw.push(DrawCommand::RoundedRect {
                        rect,
                        radius: 9.0,
                        fill: Color::TRANSPARENT,
                        stroke: Color::rgb(116, 151, 255),
                        stroke_width: 1.5,
                        opacity: 0.95,
                    });
                }
            }
        }
        draw
    }

    pub fn accessibility_tree(&self) -> AccessibilityNode {
        accessibility_node(&self.root)
    }

    /// Returns the most recently computed logical bounds for a widget.
    /// Bounds become available after [`Ui::layout`] has been called.
    pub fn widget_bounds(&self, id: WidgetId) -> Option<Rect> {
        self.bounds.get(&id).copied()
    }

    /// Returns whether the widget is currently under the pointer.
    pub fn is_hovered(&self, id: WidgetId) -> bool {
        self.state.hovered == Some(id)
    }

    /// Returns whether the widget currently owns keyboard focus.
    pub fn is_focused(&self, id: WidgetId) -> bool {
        self.state.focused == Some(id)
    }

    /// Returns whether the widget is currently being pressed by a pointer or touch.
    pub fn is_pressed(&self, id: WidgetId) -> bool {
        self.state.pressed == Some(id)
    }

    /// Scroll a scroll-enabled container (see `Layout::scroll`) by `delta`
    /// pixels along its main axis. The offset is clamped to the content extent
    /// measured during the last layout pass. Returns true when it changed.
    pub fn scroll_by(&mut self, id: WidgetId, delta: f32) -> bool {
        let max = self.scroll_max.get(&id).copied().unwrap_or(0.0);
        let current = self.state.scroll_offsets.get(&id).copied().unwrap_or(0.0);
        let next = (current + delta).clamp(0.0, max);
        if (next - current).abs() <= f32::EPSILON { return false; }
        self.state.scroll_offsets.insert(id, next);
        true
    }

    pub fn dispatch(&mut self, event: InputEvent) -> Vec<Action> {
        let mut actions = Vec::new();
        match event {
            InputEvent::PointerMoved(position) => {
                self.state.pointer = position;
                self.state.hovered = self.hit_test(position);
                if let Some(id) = self.state.pressed {
                    let rect = self.bounds.get(&id).copied().unwrap_or_default();
                    if let Some(Widget::Slider { min, max, step, value }) = find_widget_mut(&mut self.root, id) {
                        *value = slider_value(position, rect, *min, *max, *step);
                        actions.push(Action::SliderChanged { id, value: *value });
                    }
                }
            }
            InputEvent::PointerDown { position, button } => {
                self.state.pointer = position;
                if button == PointerButton::Primary {
                    self.state.pressed = self.hit_test(position);
                    if self.state.focused != self.state.pressed {
                        self.state.focused = self.state.pressed;
                        actions.push(Action::FocusChanged(self.state.focused));
                    }
                }
            }
            InputEvent::PointerUp { position, button } => {
                self.state.pointer = position;
                if button == PointerButton::Primary {
                    let pressed = self.state.pressed.take();
                    let released = self.hit_test(position);
                    if pressed.is_some() && pressed == released {
                        if let Some(id) = released {
                            let rect = self.bounds.get(&id).copied().unwrap_or_default();
                            if let Some(widget) = find_widget_mut(&mut self.root, id) {
                                match widget {
                                    Widget::Slider { min, max, step, value } => {
                                        *value = slider_value(position, rect, *min, *max, *step);
                                        actions.push(Action::SliderChanged { id, value: *value });
                                    }
                                    other => activate_widget(other, id, &mut actions),
                                }
                            }
                        }
                    }
                }
            }
            InputEvent::PointerWheel { position, delta } => {
                self.state.pointer = position;
                if let Some(id) = self.hit_test(position) {
                    actions.push(Action::Scrolled { id, delta });
                }
            }
            InputEvent::KeyDown { key, repeat } => {
                if !repeat && (key == "Tab" || key == "Shift+Tab") {
                    let focusable: Vec<WidgetId> = self.hit_order.iter().copied().filter(|id| {
                        is_focusable(&self.root, *id)
                    }).collect();
                    if !focusable.is_empty() {
                        let current = self.state.focused.and_then(|id| focusable.iter().position(|candidate| *candidate == id));
                        let next = if key == "Shift+Tab" {
                            current.map(|index| (index + focusable.len() - 1) % focusable.len())
                                .unwrap_or(focusable.len() - 1)
                        } else {
                            current.map(|index| (index + 1) % focusable.len()).unwrap_or(0)
                        };
                        let new_focus = Some(focusable[next]);
                        if self.state.focused != new_focus {
                            self.state.focused = new_focus;
                            actions.push(Action::FocusChanged(new_focus));
                        }
                    }
                } else if !repeat && (key == "ArrowLeft" || key == "ArrowRight" || key == "ArrowDown" || key == "ArrowUp" || key == "Home" || key == "End") {
                    if let Some(id) = self.state.focused {
                        if let Some(Widget::Slider { value, min, max, step }) = find_widget_mut(&mut self.root, id) {
                            if min.is_finite() && max.is_finite() && *max > *min {
                                let increment = if step.is_finite() && *step > 0.0 { *step } else { (*max - *min) / 100.0 };
                                let next = match key.as_str() {
                                    "Home" => *min,
                                    "End" => *max,
                                    "ArrowLeft" | "ArrowDown" => *value - increment,
                                    _ => *value + increment,
                                }.clamp(*min, *max);
                                if (next - *value).abs() > f32::EPSILON {
                                    *value = next;
                                    actions.push(Action::SliderChanged { id, value: next });
                                }
                            }
                        }
                    }
                } else if !repeat && key == "Escape" {
                    if self.state.focused.take().is_some() {
                        actions.push(Action::FocusChanged(None));
                    }
                } else if !repeat && key == "Backspace" {
                    if let Some(id) = self.state.focused {
                        if let Some(Widget::TextField { value, editable: true, .. }) = find_widget_mut(&mut self.root, id) {
                            value.pop();
                            actions.push(Action::TextChanged { id, value: value.clone() });
                        }
                    }
                } else if !repeat && (key == "Enter" || key == "Space") {
                    if let Some(id) = self.state.focused {
                        if let Some(widget) = find_widget_mut(&mut self.root, id) {
                            activate_widget(widget, id, &mut actions);
                        }
                    }
                } else if !repeat {
                    actions.push(Action::KeyPressed(key));
                }
            }
            InputEvent::TextInput(value) => {
                if let Some(id) = self.state.focused {
                    if let Some(Widget::TextField { value: text, editable: true, .. }) = find_widget_mut(&mut self.root, id) {
                        text.push_str(&value);
                        actions.push(Action::TextChanged { id, value: text.clone() });
                    } else {
                        actions.push(Action::TextEntered(value));
                    }
                } else {
                    actions.push(Action::TextEntered(value));
                }
            },
            InputEvent::FocusLost => {
                self.state.pressed = None;
                self.state.focused = None;
                self.state.hovered = None;
                actions.push(Action::FocusChanged(None));
            }
            InputEvent::TouchStarted { id: _, position } => {
                self.state.pointer = position;
                self.state.pressed = self.hit_test(position);
                if self.state.focused != self.state.pressed {
                    self.state.focused = self.state.pressed;
                    actions.push(Action::FocusChanged(self.state.focused));
                }
            }
            InputEvent::TouchMoved { id: _, position } => {
                self.state.pointer = position;
                self.state.hovered = self.hit_test(position);
                if let Some(id) = self.state.pressed {
                    let rect = self.bounds.get(&id).copied().unwrap_or_default();
                    if let Some(Widget::Slider { min, max, step, value }) = find_widget_mut(&mut self.root, id) {
                        *value = slider_value(position, rect, *min, *max, *step);
                        actions.push(Action::SliderChanged { id, value: *value });
                    }
                }
            }
            InputEvent::TouchEnded { id: _, position } => {
                self.state.pointer = position;
                let pressed = self.state.pressed.take();
                let released = self.hit_test(position);
                if pressed.is_some() && pressed == released {
                    if let Some(id) = released {
                        let rect = self.bounds.get(&id).copied().unwrap_or_default();
                        if let Some(widget) = find_widget_mut(&mut self.root, id) {
                            match widget {
                                Widget::Slider { min, max, step, value } => {
                                    *value = slider_value(position, rect, *min, *max, *step);
                                    actions.push(Action::SliderChanged { id, value: *value });
                                }
                                other => activate_widget(other, id, &mut actions),
                            }
                        }
                    }
                }
            }
            InputEvent::KeyUp { .. } => {}
        }
        actions
    }

    fn hit_test(&self, position: Point) -> Option<WidgetId> {
        self.hit_order.iter().rev().find_map(|id| {
            self.hit_bounds.get(id).filter(|rect| rect.contains(position)).map(|_| *id)
        })
    }
}

fn is_focusable(root: &Element, id: WidgetId) -> bool {
    fn find_element(element: &Element, id: WidgetId) -> Option<&Element> {
        if element.id == id { return Some(element); }
        element.children.iter().find_map(|child| find_element(child, id))
    }
    let Some(element) = find_element(root, id) else { return false; };
    if element.semantics.disabled { return false; }
    matches!(
        &element.widget,
        Widget::Button { enabled: true, .. }
            | Widget::IconButton { enabled: true, .. }
            | Widget::Toggle { .. }
            | Widget::Slider { .. }
            | Widget::TextField { editable: true, .. }
            // Clickable images (for example PDF page thumbnails) join the
            // focus cycle so keyboard users can reach them with Tab/Shift+Tab.
            | Widget::Image { .. }
    )
}

fn max_widget_id(element: &Element) -> u64 {
    element.children.iter().fold(element.id.0, |max_id, child| max_id.max(max_widget_id(child)))
}

fn slider_value(position: Point, rect: Rect, min: f32, max: f32, step: f32) -> f32 {
    if rect.width <= 0.0 || !min.is_finite() || !max.is_finite() || max <= min {
        return min;
    }
    let fraction = ((position.x - rect.x) / rect.width).clamp(0.0, 1.0);
    let raw = min + (max - min) * fraction;
    let snapped = if step.is_finite() && step > 0.0 {
        min + ((raw - min) / step).round() * step
    } else {
        raw
    };
    snapped.clamp(min, max)
}

fn activate_widget(widget: &mut Widget, id: WidgetId, actions: &mut Vec<Action>) {
    match widget {
        Widget::Button { enabled: true, .. } | Widget::IconButton { enabled: true, .. } => {
            actions.push(Action::Clicked(id));
        }
        // Image widgets are directly activatable so hosts can use them as
        // clickable previews, for example a strip of document page thumbnails.
        Widget::Image { .. } => {
            actions.push(Action::Clicked(id));
        }
        Widget::Toggle { checked, .. } => {
            *checked = !*checked;
            actions.push(Action::ToggleChanged { id, checked: *checked });
        }
        _ => {}
    }
}

fn accessibility_node(element: &Element) -> AccessibilityNode {
    let inferred_role = match &element.widget {
        Widget::Text { .. } => AccessibilityRole::Text,
        Widget::Button { .. } | Widget::IconButton { .. } => AccessibilityRole::Button,
        Widget::Toggle { .. } => AccessibilityRole::Checkbox,
        Widget::Slider { .. } => AccessibilityRole::Slider,
        Widget::TextField { .. } => AccessibilityRole::TextField,
        Widget::Image { .. } | Widget::Video { .. } => AccessibilityRole::Image,
        Widget::Progress { .. } => AccessibilityRole::Progress,
        _ => AccessibilityRole::Group,
    };
    let inferred_label = match &element.widget {
        Widget::Text { value, .. } => value.clone(),
        Widget::Button { label, .. } | Widget::Toggle { label, .. } => label.clone(),
        Widget::IconButton { label, .. } => label.clone(),
        Widget::TextField { placeholder, .. } => placeholder.clone(),
        Widget::Image { source, .. } | Widget::Video { source } => source.clone(),
        _ => String::new(),
    };
    let inferred_disabled = matches!(
        &element.widget,
        Widget::Button { enabled: false, .. } | Widget::IconButton { enabled: false, .. }
    );
    AccessibilityNode {
        id: element.id,
        role: if element.semantics.role == AccessibilityRole::Generic { inferred_role } else { element.semantics.role },
        label: if element.semantics.label.is_empty() { inferred_label } else { element.semantics.label.clone() },
        description: element.semantics.description.clone(),
        disabled: element.semantics.disabled || inferred_disabled,
        children: element.children.iter().map(accessibility_node).collect(),
    }
}

fn find_widget(element: &Element, id: WidgetId) -> Option<&Widget> {
    if element.id == id { return Some(&element.widget); }
    element.children.iter().find_map(|child| find_widget(child, id))
}

fn find_widget_mut(element: &mut Element, id: WidgetId) -> Option<&mut Widget> {
    if element.id == id { return Some(&mut element.widget); }
    for child in &mut element.children {
        if let Some(widget) = find_widget_mut(child, id) { return Some(widget); }
    }
    None
}

fn intrinsic_size(element: &Element, available: Size) -> Size {
    let width = element.layout.width.unwrap_or_else(|| match &element.widget {
        Widget::Text { value, size, .. } => value.chars().count() as f32 * *size * 0.56,
        Widget::Button { label, .. } => label.chars().count() as f32 * 8.0 + 28.0,
        Widget::IconButton { label, .. } => label.chars().count() as f32 * 8.0 + 44.0,
        Widget::Slider { .. } => 140.0,
        Widget::Toggle { label, .. } => label.chars().count() as f32 * 8.0 + 42.0,
        Widget::TextField { .. } => 220.0,
        Widget::Progress { .. } => 160.0,
        _ => available.width,
    });
    let height = element.layout.height.unwrap_or_else(|| match &element.widget {
        Widget::Text { size, .. } => *size * 1.4,
        Widget::Button { .. } | Widget::IconButton { .. } | Widget::Toggle { .. } => 40.0,
        Widget::Slider { .. } => 32.0,
        Widget::TextField { .. } => 40.0,
        Widget::Progress { .. } | Widget::Divider => 4.0,
        _ => available.height,
    });
    Size {
        width: width.max(0.0).min(available.width.max(0.0)),
        height: height.max(0.0).min(available.height.max(0.0)),
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

fn layout_element(element: &Element, rect: Rect, inherited_clip: Rect, bounds: &mut BTreeMap<WidgetId, Rect>, hit_bounds: &mut BTreeMap<WidgetId, Rect>, hit_order: &mut Vec<WidgetId>, scroll_offsets: &BTreeMap<WidgetId, f32>, scroll_max: &mut BTreeMap<WidgetId, f32>, draw: &mut DrawList) {
    bounds.insert(element.id, rect);
    hit_bounds.insert(element.id, intersect_rect(inherited_clip, rect));
    hit_order.push(element.id);
    if !matches!(element.style.material, Material::Solid) {
        if element.style.background.a > 0 {
            draw.push(DrawCommand::RoundedRect { rect, radius: element.style.radius, fill: element.style.background, stroke: Color::TRANSPARENT, stroke_width: 0.0, opacity: element.style.opacity });
        }
        draw.push(DrawCommand::MaterialRect { rect, radius: element.style.radius, material: element.style.material, stroke: element.style.border, stroke_width: element.style.border_width });
    } else if element.style.background.a > 0 || element.style.border_width > 0.0 {
        draw.push(DrawCommand::RoundedRect {
            rect, radius: element.style.radius, fill: element.style.background,
            stroke: element.style.border, stroke_width: element.style.border_width, opacity: element.style.opacity,
        });
    }
    match &element.widget {
        Widget::Text { value, size, color } => draw.push(DrawCommand::TextOwned {
            position: Point { x: rect.x, y: rect.y + *size }, value: value.clone(), size: *size, color: *color,
        }),
        Widget::Button { label, enabled } => draw.push(DrawCommand::TextOwned {
            position: Point { x: rect.x + 12.0, y: rect.y + rect.height * 0.5 + 5.0 },
            value: label.clone(),
            size: 14.0,
            color: if *enabled {
                element.style.foreground
            } else {
                Color::rgb(110, 116, 128)
            },
        }),
        Widget::IconButton { label, enabled, .. } => draw.push(DrawCommand::TextOwned {
            position: Point { x: rect.x + 10.0, y: rect.y + rect.height * 0.5 + 5.0 },
            value: label.clone(),
            size: 13.0,
            color: if *enabled {
                element.style.foreground
            } else {
                Color::rgb(110, 116, 128)
            },
        }),
        Widget::Toggle { label, checked } => draw.push(DrawCommand::TextOwned {
            position: Point { x: rect.x + 26.0, y: rect.y + rect.height * 0.5 + 5.0 },
            value: format!("{}{}", if *checked { "● " } else { "○ " }, label),
            size: 13.0,
            color: element.style.foreground,
        }),
        Widget::TextField { value, placeholder, .. } => {
            draw.push(DrawCommand::RoundedRect {
                rect,
                radius: element.style.radius.max(6.0),
                fill: if element.style.background.a == 0 { Color::rgb(38, 42, 51) } else { element.style.background },
                stroke: if element.style.border.a == 0 { Color::rgb(88, 96, 110) } else { element.style.border },
                stroke_width: element.style.border_width.max(1.0),
                opacity: element.style.opacity,
            });
            draw.push(DrawCommand::TextOwned {
                position: Point { x: rect.x + 10.0, y: rect.y + rect.height * 0.5 + 5.0 },
                value: if value.is_empty() { placeholder.clone() } else { value.clone() },
                size: 14.0,
                color: if value.is_empty() { Color::rgb(130, 138, 152) } else { element.style.foreground },
            });
        }
        Widget::Progress { value } => {
            let track = Rect::new(rect.x, rect.y + rect.height * 0.35, rect.width, rect.height * 0.3);
            draw.push(DrawCommand::RoundedRect {
                rect: track,
                radius: track.height * 0.5,
                fill: element.style.border,
                stroke: Color::TRANSPARENT,
                stroke_width: 0.0,
                opacity: element.style.opacity,
            });
            let fill = Rect::new(track.x, track.y, track.width * value.clamp(0.0, 1.0), track.height);
            draw.push(DrawCommand::RoundedRect {
                rect: fill,
                radius: track.height * 0.5,
                fill: element.style.foreground,
                stroke: Color::TRANSPARENT,
                stroke_width: 0.0,
                opacity: element.style.opacity,
            });
        }
        Widget::Divider => draw.push(DrawCommand::RoundedRect {
            rect,
            radius: 0.5,
            fill: element.style.border,
            stroke: Color::TRANSPARENT,
            stroke_width: 0.0,
            opacity: element.style.opacity,
        }),
        Widget::Image { source, fit } => draw.push(DrawCommand::Image {
            rect,
            source: source.clone(),
            fit: *fit,
            opacity: element.style.opacity,
        }),
        Widget::Video { source } => draw.push(DrawCommand::Video {
            rect,
            source: source.clone(),
            opacity: element.style.opacity,
        }),
        Widget::Selection { rect: selection, color } => {
            if let Some(selection) = selection {
                draw.push(DrawCommand::RoundedRect {
                    rect: Rect::new(rect.x + selection.x, rect.y + selection.y, selection.width, selection.height),
                    radius: 2.0,
                    fill: Color::rgba(color.r, color.g, color.b, 40),
                    stroke: *color,
                    stroke_width: 1.5,
                    opacity: element.style.opacity,
                });
            }
        }
        _ => {}
    }

    if element.children.is_empty() { return; }
    let inner = rect.inset(element.layout.padding);
    let child_clip = intersect_rect(intersect_rect(inherited_clip, rect), inner);
    // Every container clips descendants to its content box and its own outer
    // bounds. This remains correct even if callers provide unusual padding.
    draw.push(DrawCommand::ClipPush { rect: child_clip });
    let horizontal = element.layout.axis == Axis::Horizontal;
    let main_available = if horizontal { inner.width } else { inner.height };
    let cross_available = if horizontal { inner.height } else { inner.width };
    let fixed: f32 = element.children.iter().filter(|child| child.layout.flex <= 0.0).map(|child| {
        let size = intrinsic_size(child, Size { width: inner.width, height: inner.height });
        if horizontal { size.width } else { size.height }
    }).sum();
    let flex_total: f32 = element.children.iter().map(|child| child.layout.flex.max(0.0)).sum();
    let gaps = element.layout.gap * element.children.len().saturating_sub(1) as f32;
    let free = (main_available - fixed - gaps).max(0.0);
    let justify_space = if flex_total > 0.0 { 0.0 } else { free };
    // Scroll containers translate their flow by the current offset; the
    // content box clip keeps overflowing children hidden.
    let scroll_offset = if element.layout.scroll {
        scroll_offsets.get(&element.id).copied().unwrap_or(0.0)
    } else {
        0.0
    };
    let mut content_main: f32 = 0.0;
    let mut cursor = match element.layout.justify {
        Justify::Start | Justify::SpaceBetween => if horizontal { inner.x } else { inner.y },
        Justify::Center => (if horizontal { inner.x } else { inner.y }) + justify_space * 0.5,
        Justify::End => (if horizontal { inner.x } else { inner.y }) + justify_space,
    } - scroll_offset;
    let extra_gap = if flex_total <= 0.0 && element.layout.justify == Justify::SpaceBetween && element.children.len() > 1 {
        justify_space / (element.children.len() - 1) as f32
    } else { 0.0 };

    for child in &element.children {
        let intrinsic = intrinsic_size(child, Size { width: inner.width, height: inner.height });
        let flex_size = if flex_total > 0.0 { free * child.layout.flex.max(0.0) / flex_total } else { 0.0 };
        let main = if child.layout.flex > 0.0 {
            flex_size
        } else if horizontal {
            intrinsic.width
        } else {
            intrinsic.height
        };
        let cross = match child.layout.align {
            Align::Stretch => cross_available,
            _ => if horizontal { intrinsic.height } else { intrinsic.width },
        };
        let child_rect = if horizontal {
            let y = match child.layout.align {
                Align::Start | Align::Stretch => inner.y,
                Align::Center => inner.y + (cross_available - cross) * 0.5,
                Align::End => inner.y + cross_available - cross,
            };
            Rect::new(cursor, y, main, cross)
        } else {
            let x = match child.layout.align {
                Align::Start | Align::Stretch => inner.x,
                Align::Center => inner.x + (cross_available - cross) * 0.5,
                Align::End => inner.x + cross_available - cross,
            };
            Rect::new(x, cursor, cross, main)
        };
        let child_rect = Rect::new(
            child_rect.x + child.layout.offset.x,
            child_rect.y + child.layout.offset.y,
            child_rect.width,
            child_rect.height,
        );
        layout_element(child, child_rect, child_clip, bounds, hit_bounds, hit_order, scroll_offsets, scroll_max, draw);
        cursor += main + element.layout.gap + extra_gap;
        content_main += main + element.layout.gap;
    }
    if element.layout.scroll {
        scroll_max.insert(element.id, (content_main - element.layout.gap - main_available).max(0.0));
    }
    draw.push(DrawCommand::ClipPop);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_hit_testing_includes_edges() {
        assert!(Rect::new(2.0, 3.0, 10.0, 10.0).contains(Point { x: 12.0, y: 13.0 }));
    }

    #[test]
    fn tween_reaches_exact_target() {
        let mut tween = Tween::new(0.0, 1.0, 0.2, Easing::EaseOutCubic);
        let (value, done) = tween.advance(0.2);
        assert!(done);
        assert!((value - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn dragging_slider_emits_value_changes() {
        let id = WidgetId(2);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(
                id,
                Widget::Slider {
                    value: 0.0,
                    min: 0.0,
                    max: 1.0,
                    step: 0.0,
                },
            )
            .with_layout(Layout {
                width: Some(100.0),
                height: Some(32.0),
                ..Layout::default()
            }),
        );
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 100.0, 32.0));
        ui.dispatch(InputEvent::PointerDown {
            position: Point { x: 10.0, y: 16.0 },
            button: PointerButton::Primary,
        });
        let actions = ui.dispatch(InputEvent::PointerMoved(Point { x: 75.0, y: 16.0 }));
        assert_eq!(
            actions,
            vec![Action::SliderChanged { id, value: 0.75 }]
        );
    }

    #[test]
    fn primary_click_activates_button() {
        let id = WidgetId(1);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(id, Widget::Button { label: "Open".into(), enabled: true })
                .with_layout(Layout { width: Some(100.0), height: Some(40.0), ..Layout::default() }),
        );
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 100.0, 40.0));
        ui.dispatch(InputEvent::PointerDown {
            position: Point { x: 10.0, y: 10.0 },
            button: PointerButton::Primary,
        });
        let actions = ui.dispatch(InputEvent::PointerUp {
            position: Point { x: 10.0, y: 10.0 },
            button: PointerButton::Primary,
        });
        assert_eq!(actions, vec![Action::Clicked(id)]);
    }
    #[test]
    fn layout_offset_translates_child_without_changing_flow() {
        let id = WidgetId(3);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(id, Widget::Container)
                .with_layout(Layout { width: Some(50.0), height: Some(40.0), offset: Point { x: 7.0, y: -5.0 }, ..Layout::default() }),
        );
        let mut ui = Ui::new(root);
        let draw = ui.layout(Rect::new(0.0, 0.0, 200.0, 100.0));
        assert!(draw.validate().is_ok());
        assert_eq!(ui.widget_bounds(id), Some(Rect::new(7.0, -5.0, 50.0, 40.0)));
    }

    #[test]
    fn scroll_container_clamps_offset_and_shifts_children() {
        let id = WidgetId(7);
        let child = WidgetId(8);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(id, Widget::Container)
                .with_layout(Layout { axis: Axis::Vertical, scroll: true, width: Some(100.0), height: Some(100.0), ..Layout::default() })
                .child(Element::new(child, Widget::Text { value: "line\n".repeat(50), size: 10.0, color: Color::rgb(255, 255, 255) })),
        );
        let mut ui = Ui::new(root);
        let draw = ui.layout(Rect::new(0.0, 0.0, 100.0, 100.0));
        assert!(draw.validate().is_ok());
        assert!(ui.scroll_by(id, 40.0));
        // Second scroll clamps at the content extent.
        assert!(ui.scroll_by(id, 10_000.0));
        let draw = ui.layout(Rect::new(0.0, 0.0, 100.0, 100.0));
        let top = ui.widget_bounds(child).unwrap().y;
        assert!(top < 0.0, "child should shift up by the scroll offset");
        // Scrolling back to the top restores the flow position.
        assert!(ui.scroll_by(id, -10_000.0));
        ui.layout(Rect::new(0.0, 0.0, 100.0, 100.0));
        assert!(ui.widget_bounds(child).unwrap().y >= 0.0);
    }

    #[test]
    fn selection_draws_overlay_and_stays_inert() {
        let root = Element::new(WidgetId(0), Widget::Container)
            .with_layout(Layout { width: Some(100.0), height: Some(100.0), ..Layout::default() })
            .child(Element::new(WidgetId(1), Widget::Image { source: "photo.png".into(), fit: ImageFit::Contain })
                .with_layout(Layout { width: Some(100.0), height: Some(100.0), ..Layout::default() }))
            .child(Element::new(WidgetId(2), Widget::Selection { rect: Some(Rect::new(10.0, 10.0, 40.0, 30.0)), color: Color::rgb(255, 0, 0) })
                .with_layout(Layout { width: Some(100.0), height: Some(100.0), ..Layout::default() }));
        let mut ui = Ui::new(root);
        let draw = ui.layout(Rect::new(0.0, 0.0, 100.0, 100.0));
        assert!(draw.validate().is_ok());
        assert!(draw.commands.iter().any(|command| matches!(command, DrawCommand::RoundedRect { rect, stroke, .. } if *rect == Rect::new(10.0, 10.0, 40.0, 30.0) && *stroke == Color::rgb(255, 0, 0))));
        ui.dispatch(InputEvent::PointerDown { position: Point { x: 20.0, y: 20.0 }, button: PointerButton::Primary });
        let actions = ui.dispatch(InputEvent::PointerUp { position: Point { x: 20.0, y: 20.0 }, button: PointerButton::Primary });
        assert_eq!(actions, vec![Action::Clicked(WidgetId(1))]);
    }

    #[test]
    fn primary_click_activates_image() {
        let id = WidgetId(9);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(id, Widget::Image { source: "thumb.png".into(), fit: ImageFit::Contain })
                .with_layout(Layout { width: Some(64.0), height: Some(64.0), ..Layout::default() }),
        );
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 64.0, 64.0));
        ui.dispatch(InputEvent::PointerDown {
            position: Point { x: 10.0, y: 10.0 },
            button: PointerButton::Primary,
        });
        let actions = ui.dispatch(InputEvent::PointerUp {
            position: Point { x: 10.0, y: 10.0 },
            button: PointerButton::Primary,
        });
        assert_eq!(actions, vec![Action::Clicked(id)]);
    }
    #[test]
    fn touch_toggles_emit_semantic_change() {
        let id = WidgetId(7);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(id, Widget::Toggle { checked: false, label: "Enable".into() })
                .with_layout(Layout { width: Some(120.0), height: Some(44.0), ..Layout::default() }),
        );
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 120.0, 44.0));
        ui.dispatch(InputEvent::TouchStarted { id: 1, position: Point { x: 10.0, y: 10.0 } });
        let actions = ui.dispatch(InputEvent::TouchEnded { id: 1, position: Point { x: 10.0, y: 10.0 } });
        assert_eq!(actions, vec![Action::ToggleChanged { id, checked: true }]);
    }

    #[test]
    fn text_field_receives_text_when_focused() {
        let id = WidgetId(4);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(id, Widget::TextField {
                value: String::new(),
                placeholder: "Search".into(),
                editable: true,
            }).with_layout(Layout { width: Some(180.0), height: Some(40.0), ..Layout::default() }),
        );
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 180.0, 40.0));
        ui.dispatch(InputEvent::PointerDown { position: Point { x: 12.0, y: 12.0 }, button: PointerButton::Primary });
        ui.dispatch(InputEvent::PointerUp { position: Point { x: 12.0, y: 12.0 }, button: PointerButton::Primary });
        let actions = ui.dispatch(InputEvent::TextInput("CUI".into()));
        assert_eq!(actions, vec![Action::TextChanged { id, value: "CUI".into() }]);
    }

    #[test]
    fn flex_children_share_available_space_by_weight() {
        let first = Element::new(WidgetId(1), Widget::Container)
            .with_layout(Layout { flex: 1.0, ..Layout::default() });
        let second = Element::new(WidgetId(2), Widget::Container)
            .with_layout(Layout { flex: 2.0, ..Layout::default() });
        let root = Element::new(WidgetId(0), Widget::Container)
            .with_layout(Layout { axis: Axis::Horizontal, ..Layout::default() })
            .child(first)
            .child(second);
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 300.0, 80.0));
        assert!((ui.bounds[&WidgetId(1)].width - 100.0).abs() < 0.01);
        assert!((ui.bounds[&WidgetId(2)].width - 200.0).abs() < 0.01);
    }

    #[test]
    fn accessibility_role_can_be_overridden() {
        let root = Element::new(WidgetId(0), Widget::Button { label: "Open".into(), enabled: true })
            .with_semantics(Semantics {
                role: AccessibilityRole::Button,
                label: "Open document".into(),
                description: "Opens the selected document".into(),
                disabled: false,
            });
        let ui = Ui::new(root);
        let tree = ui.accessibility_tree();
        assert_eq!(tree.label, "Open document");
        assert_eq!(tree.description, "Opens the selected document");
    }

    #[test]
    fn slider_step_is_snapped_relative_to_minimum() {
        let value = slider_value(
            Point { x: 50.0, y: 10.0 },
            Rect::new(0.0, 0.0, 100.0, 20.0),
            10.0,
            20.0,
            3.0,
        );
        assert!((value - 16.0).abs() < 0.001);
    }

    #[test]
    fn viewport_class_uses_logical_width() {
        assert_eq!(ViewportClass::from_width(390.0), ViewportClass::Compact);
        assert_eq!(ViewportClass::from_width(800.0), ViewportClass::Medium);
        assert_eq!(ViewportClass::from_width(1200.0), ViewportClass::Expanded);
        assert_eq!(ViewportClass::from_width(1920.0), ViewportClass::Large);
    }


    #[test]
    fn widget_bounds_and_interaction_state_are_queryable() {
        let id = WidgetId(9);
        let root = Element::new(WidgetId(0), Widget::Container).child(
            Element::new(id, Widget::Button { label: "Apply".into(), enabled: true })
                .with_layout(Layout { width: Some(80.0), height: Some(40.0), align: Align::Center, ..Layout::default() }),
        );
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 100.0, 50.0));
        assert_eq!(ui.widget_bounds(id), Some(Rect::new(0.0, 0.0, 80.0, 40.0)));
        ui.dispatch(InputEvent::PointerMoved(Point { x: 12.0, y: 12.0 }));
        assert!(ui.is_hovered(id));
        ui.dispatch(InputEvent::PointerDown { position: Point { x: 12.0, y: 12.0 }, button: PointerButton::Primary });
        assert!(ui.is_pressed(id));
        assert!(ui.is_focused(id));
    }

    #[test]
    fn viewport_classes_are_stable_at_breakpoints() {
        assert_eq!(ViewportClass::from_width(599.0), ViewportClass::Compact);
        assert_eq!(ViewportClass::from_width(600.0), ViewportClass::Medium);
        assert_eq!(ViewportClass::from_width(900.0), ViewportClass::Expanded);
        assert_eq!(ViewportClass::from_width(1440.0), ViewportClass::Large);
    }

    #[test]
    fn hit_testing_respects_parent_content_clipping() {
        let button = Element::new(WidgetId(2), Widget::Button { label: "Hidden edge".into(), enabled: true })
            .with_layout(Layout { width: Some(80.0), height: Some(40.0), ..Layout::default() });
        let parent = Element::new(WidgetId(1), Widget::Container)
            .with_layout(Layout {
                width: Some(50.0), height: Some(40.0), align: Align::Center,
                padding: Insets { left: -20.0, right: -20.0, top: 0.0, bottom: 0.0 },
                ..Layout::default()
            })
            .child(button);
        let root = Element::new(WidgetId(0), Widget::Container).child(parent);
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 150.0, 80.0));
        ui.dispatch(InputEvent::PointerMoved(Point { x: 105.0, y: 20.0 }));
        assert!(!ui.is_hovered(WidgetId(2)));
    }

    #[test]
    fn nested_containers_emit_balanced_clip_commands() {
        let child = Element::new(WidgetId(2), Widget::Text {
            value: "clipped".into(), size: 14.0, color: Color::WHITE,
        });
        let parent = Element::new(WidgetId(1), Widget::Container)
            .child(child);
        let root = Element::new(WidgetId(0), Widget::Container)
            .child(parent);
        let mut ui = Ui::new(root);
        let draw = ui.layout(Rect::new(0.0, 0.0, 200.0, 100.0));
        let pushes = draw.commands.iter().filter(|c| matches!(c, DrawCommand::ClipPush { .. })).count();
        let pops = draw.commands.iter().filter(|c| matches!(c, DrawCommand::ClipPop)).count();
        assert_eq!(pushes, 2);
        assert_eq!(pops, 2);
    }

    #[test]
    fn shift_tab_moves_focus_backwards_and_skips_semantically_disabled_controls() {
        let first = Element::new(WidgetId(1), Widget::Button { label: "First".into(), enabled: true });
        let disabled = Element::new(WidgetId(2), Widget::Button { label: "Disabled".into(), enabled: true })
            .with_semantics(Semantics { disabled: true, ..Semantics::default() });
        let last = Element::new(WidgetId(3), Widget::Toggle { label: "Last".into(), checked: false });
        let root = Element::new(WidgetId(0), Widget::Container).child(first).child(disabled).child(last);
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 300.0, 100.0));
        assert_eq!(ui.dispatch(InputEvent::KeyDown { key: "Shift+Tab".into(), repeat: false }), vec![Action::FocusChanged(Some(WidgetId(3)))]);
        assert_eq!(ui.dispatch(InputEvent::KeyDown { key: "Tab".into(), repeat: false }), vec![Action::FocusChanged(Some(WidgetId(1)))]);
    }

    #[test]
    fn focused_slider_supports_arrow_home_and_end_keys() {
        let slider = Element::new(WidgetId(1), Widget::Slider { value: 5.0, min: 0.0, max: 10.0, step: 0.5 });
        let root = Element::new(WidgetId(0), Widget::Container).child(slider);
        let mut ui = Ui::new(root);
        ui.layout(Rect::new(0.0, 0.0, 200.0, 80.0));
        ui.state.focused = Some(WidgetId(1));
        assert_eq!(ui.dispatch(InputEvent::KeyDown { key: "ArrowRight".into(), repeat: false }), vec![Action::SliderChanged { id: WidgetId(1), value: 5.5 }]);
        assert_eq!(ui.dispatch(InputEvent::KeyDown { key: "End".into(), repeat: false }), vec![Action::SliderChanged { id: WidgetId(1), value: 10.0 }]);
        assert_eq!(ui.dispatch(InputEvent::KeyDown { key: "Home".into(), repeat: false }), vec![Action::SliderChanged { id: WidgetId(1), value: 0.0 }]);
    }

    #[test]
    fn escape_clears_keyboard_focus() {
        let button = Element::new(WidgetId(1), Widget::Button { label: "OK".into(), enabled: true });
        let root = Element::new(WidgetId(0), Widget::Container).child(button);
        let mut ui = Ui::new(root);
        ui.state.focused = Some(WidgetId(1));
        assert_eq!(ui.dispatch(InputEvent::KeyDown { key: "Escape".into(), repeat: false }), vec![Action::FocusChanged(None)]);
        assert_eq!(ui.state.focused, None);
    }

    #[test]
    fn draw_list_validation_accepts_balanced_clips() {
        let mut list = DrawList::default();
        list.push(DrawCommand::ClipPush { rect: Rect::new(0.0, 0.0, 20.0, 20.0) });
        list.push(DrawCommand::RoundedRect { rect: Rect::new(1.0, 1.0, 5.0, 5.0), radius: 2.0,
            fill: Color::WHITE, stroke: Color::BLACK, stroke_width: 1.0, opacity: 1.0 });
        list.push(DrawCommand::ClipPop);
        assert_eq!(list.validate(), Ok(()));
    }

    #[test]
    fn draw_list_validation_rejects_unbalanced_clip_scopes() {
        let mut list = DrawList::default();
        list.push(DrawCommand::ClipPop);
        assert_eq!(list.validate(), Err(DrawListError::UnbalancedClipPop { command: 0 }));
        let mut list = DrawList::default();
        list.push(DrawCommand::ClipPush { rect: Rect::new(0.0, 0.0, 10.0, 10.0) });
        assert_eq!(list.validate(), Err(DrawListError::UnclosedClipScopes { remaining: 1 }));
    }

    #[test]
    fn draw_list_validation_rejects_non_finite_geometry() {
        let mut list = DrawList::default();
        list.push(DrawCommand::RoundedRect { rect: Rect::new(f32::NAN, 0.0, 10.0, 10.0), radius: 1.0,
            fill: Color::WHITE, stroke: Color::BLACK, stroke_width: 0.0, opacity: 1.0 });
        assert_eq!(list.validate(), Err(DrawListError::InvalidGeometry { command: 0 }));
    }

    #[test]
    fn app_ids_require_reverse_domain_shape() {
        assert!(AppId::new("org.colibry.peek").is_ok());
        assert!(AppId::new("peek").is_err());
        assert!(AppId::new("org..peek").is_err());
        assert!(AppId::new("org.colibry.").is_err());
    }

    #[test]
    fn build_context_allocates_unique_ids_and_reports_adaptive_class() {
        let environment = AppEnvironment {
            device: DeviceClass::Phone,
            display: DisplayMetrics {
                logical_size: Size { width: 390.0, height: 844.0 },
                scale_factor: 3.0,
                refresh_rate_hz: 120.0,
            },
            ..AppEnvironment::default()
        };
        let mut context = BuildContext::new(environment, Theme::COLIBRY_DARK);
        assert_eq!(context.viewport(), ViewportClass::Compact);
        assert_eq!(context.allocate_id(), WidgetId(1));
        assert_eq!(context.allocate_id(), WidgetId(2));
        assert_eq!(context.environment().device, DeviceClass::Phone);
    }

}


#[cfg(test)]
mod material_validation_tests {
    use super::*;
    #[test]
    fn rejects_non_finite_material_parameters() {
        let mut list = DrawList::default();
        list.push(DrawCommand::MaterialRect { rect: Rect::new(0.0, 0.0, 20.0, 20.0), radius: 4.0, material: Material::Grain { amount: f32::NAN, scale: 1.0, seed: 0 }, stroke: Color::TRANSPARENT, stroke_width: 0.0 });
        assert!(matches!(list.validate(), Err(DrawListError::InvalidGeometry { .. })));
    }
}
