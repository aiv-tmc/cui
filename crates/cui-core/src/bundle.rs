//! Host-resolved `.cui` document bundles.
//!
//! The core never accesses the filesystem or network. The application supplies
//! a resolver, while this module enforces import syntax, path confinement,
//! cycle detection and aggregate resource limits.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::document::{DocumentError, DocumentRuntime, UiDocument};
use crate::style::{ElementState, StyleContext, StyleEnvironment, StyleError, StyleSheet};
use crate::Element;

const MAX_BUNDLE_FILES: usize = 256;
const MAX_BUNDLE_BYTES: usize = 16 * 1024 * 1024;
const MAX_IMPORT_DEPTH: usize = 32;

/// A successfully loaded entry document and its imported document modules.
#[derive(Clone, Debug)]
pub struct LoadedDocument {
    pub entry_path: String,
    pub entry: UiDocument,
    /// Imported modules keyed by normalized bundle-relative path.
    pub modules: BTreeMap<String, UiDocument>,
    /// Original UTF-8 source for every file in the bundle, including the entry.
    /// Keys use the same normalized bundle-relative paths as `modules`.
    pub sources: BTreeMap<String, String>,
}

impl LoadedDocument {
    /// Returns the exact source text for a normalized bundle-relative path.
    pub fn source(&self, path: &str) -> Option<&str> {
        self.sources.get(path).map(String::as_str)
    }

    /// Resolve a byte offset against the original source file for IDE diagnostics.
    /// The path must be the normalized bundle-relative path returned by the loader.
    pub fn locate(&self, path: &str, offset: usize) -> Option<crate::source::SourceLocation> {
        let source = self.source(path)?;
        crate::source::SourceIndex::new(source).locate(offset)
    }

    /// Resolve both ends of a syntax span against an original source file.
    pub fn locate_span(&self, path: &str, span: crate::syntax::SourceSpan) -> Option<crate::source::SourceRange> {
        let source = self.source(path)?;
        crate::source::SourceIndex::new(source).locate_span(span)
    }

    /// Resolve a parser error using its byte offset against the unmodified source.
    /// This is important for files containing leading `<Import>` declarations.
    pub fn locate_error(&self, path: &str, error: &DocumentError) -> Option<crate::source::SourceLocation> {
        self.locate(path, error.offset)
    }

    /// Resolves a document error to its original source file and coordinates.
    /// The parser's byte offset is preserved; line and column are one-based.
    pub fn diagnostic<'a>(&'a self, path: &'a str, error: &'a DocumentError) -> SourceDiagnostic<'a> {
        SourceDiagnostic { path, error }
    }
}


/// A `.cui` bundle paired with its `.cuis` stylesheet as one loadable UI unit.
/// The base tree is retained so responsive styles can be reevaluated without
/// accumulating declarations from a previous viewport.
#[derive(Clone, Debug)]
pub struct StyledDocument {
    pub document: LoadedDocument,
    pub stylesheet_path: String,
    stylesheet: StyleSheet,
    style_context: StyleContext,
    base_root: Element,
}

impl StyledDocument {
    pub fn stylesheet(&self) -> &StyleSheet { &self.stylesheet }
    pub fn style_context(&self) -> &StyleContext { &self.style_context }

    /// Recomputes styles from the unstyled document tree for the supplied
    /// interaction state and viewport. Safe to call repeatedly on resize.
    pub fn apply_styles(&mut self, state: ElementState, environment: StyleEnvironment) -> Result<(), StyleError> {
        self.document.entry.root = self.base_root.clone();
        self.stylesheet.apply_with_environment(&mut self.document.entry.root, state, &self.style_context, environment)
    }

    /// Applies styles once and transfers the result into the normal CUI runtime.
    pub fn into_runtime(mut self, state: ElementState, environment: StyleEnvironment) -> Result<DocumentRuntime, StyleError> {
        self.apply_styles(state, environment)?;
        Ok(self.document.entry.into_runtime())
    }
}

/// A source-aware diagnostic suitable for IDEs, logs, and error overlays.
#[derive(Clone, Debug)]
pub struct SourceDiagnostic<'a> {
    pub path: &'a str,
    pub error: &'a DocumentError,
}

impl fmt::Display for SourceDiagnostic<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}: {}", self.path, self.error.line, self.error.column, self.error.message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleError {
    InvalidEntryPath(String),
    InvalidStylesheetPath(String),
    MissingStylesheet(String),
    InvalidStylesheet { path: String, message: String },
    InvalidImportPath { from: String, path: String },
    MissingSource(String),
    ImportCycle(Vec<String>),
    TooManyFiles,
    TooManyBytes,
    ImportTooDeep,
    InvalidImport { path: String, message: String },
    InvalidDocument { path: String, source: DocumentError },
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEntryPath(p) => write!(f, "invalid entry path '{p}'"),
            Self::InvalidStylesheetPath(p) => write!(f, "invalid stylesheet path '{p}'"),
            Self::MissingStylesheet(p) => write!(f, "stylesheet '{p}' was not provided by the host resolver"),
            Self::InvalidStylesheet { path, message } => write!(f, "invalid stylesheet '{path}': {message}"),
            Self::InvalidImportPath { from, path } => write!(f, "invalid import path '{path}' in '{from}'"),
            Self::MissingSource(p) => write!(f, "source '{p}' was not provided by the host resolver"),
            Self::ImportCycle(chain) => write!(f, "cyclic CUI imports: {}", chain.join(" -> ")),
            Self::TooManyFiles => write!(f, "CUI bundle exceeds the {MAX_BUNDLE_FILES} file limit"),
            Self::TooManyBytes => write!(f, "CUI bundle exceeds the {MAX_BUNDLE_BYTES} byte limit"),
            Self::ImportTooDeep => write!(f, "CUI imports exceed the {MAX_IMPORT_DEPTH} level limit"),
            Self::InvalidImport { path, message } => write!(f, "invalid import in '{path}': {message}"),
            Self::InvalidDocument { path, source } => write!(f, "invalid document '{path}': {source}"),
        }
    }
}
impl std::error::Error for BundleError {}

/// Loads a document graph using an application-owned source resolver.
///
/// Imports must appear before the document root and use `<Import src="..."/>`.
/// Paths are relative to the importing document, must end in `.cui`, and may
/// not escape the bundle root. Imported files are parsed as independent CUI
/// documents and made available in `LoadedDocument::modules`.
pub struct DocumentLoader;

impl DocumentLoader {
    pub fn load<F>(entry_path: &str, mut resolve: F) -> Result<LoadedDocument, BundleError>
    where
        F: FnMut(&str) -> Option<String>,
    {
        let entry_path = normalize_path("", entry_path)
            .ok_or_else(|| BundleError::InvalidEntryPath(entry_path.to_owned()))?;
        let mut state = LoadState {
            resolve: &mut resolve,
            active: Vec::new(),
            visited: BTreeSet::new(),
            modules: BTreeMap::new(),
            sources: BTreeMap::new(),
            total_bytes: 0,
        };
        let entry = state.visit(&entry_path, 0)?;
        Ok(LoadedDocument { entry_path, entry, modules: state.modules, sources: state.sources })
    }

    /// Loads a `.cui` document graph and a companion `.cuis` stylesheet using
    /// the same host resolver. The stylesheet path is relative to the entry
    /// document and is subject to bundle path and size limits.
    pub fn load_styled<F>(entry_path: &str, stylesheet_path: &str, mut resolve: F) -> Result<StyledDocument, BundleError>
    where
        F: FnMut(&str) -> Option<String>,
    {
        let mut document = Self::load(entry_path, |path| resolve(path))?;
        let normalized_style = normalize_path_with_extension(&document.entry_path, stylesheet_path, ".cuis")
            .ok_or_else(|| BundleError::InvalidStylesheetPath(stylesheet_path.to_owned()))?;
        let source = resolve(&normalized_style).ok_or_else(|| BundleError::MissingStylesheet(normalized_style.clone()))?;
        let existing_bytes: usize = document.sources.values().map(String::len).sum();
        if existing_bytes.checked_add(source.len()).map_or(true, |n| n > MAX_BUNDLE_BYTES) {
            return Err(BundleError::TooManyBytes);
        }
        let stylesheet = StyleSheet::parse(&source).map_err(|error| BundleError::InvalidStylesheet {
            path: normalized_style.clone(), message: error.to_string(),
        })?;
        let entry_source = document.sources.get(&document.entry_path)
            .ok_or_else(|| BundleError::MissingSource(document.entry_path.clone()))?;
        let (entry_body, _) = split_imports(&document.entry_path, entry_source)?;
        let (entry, style_context) = UiDocument::parse_with_style_context(&entry_body)
            .map_err(|source| BundleError::InvalidDocument { path: document.entry_path.clone(), source })?;
        let base_root = entry.root.clone();
        document.entry = entry;
        Ok(StyledDocument { document, stylesheet_path: normalized_style, stylesheet, style_context, base_root })
    }
}

struct LoadState<'a, F> {
    resolve: &'a mut F,
    active: Vec<String>,
    visited: BTreeSet<String>,
    modules: BTreeMap<String, UiDocument>,
    sources: BTreeMap<String, String>,
    total_bytes: usize,
}

impl<F> LoadState<'_, F>
where
    F: FnMut(&str) -> Option<String>,
{
    fn visit(&mut self, path: &str, depth: usize) -> Result<UiDocument, BundleError> {
        if depth > MAX_IMPORT_DEPTH { return Err(BundleError::ImportTooDeep); }
        if let Some(index) = self.active.iter().position(|p| p == path) {
            let mut cycle = self.active[index..].to_vec();
            cycle.push(path.to_owned());
            return Err(BundleError::ImportCycle(cycle));
        }
        if self.visited.contains(path) {
            return self.modules.get(path).cloned().ok_or_else(|| BundleError::MissingSource(path.to_owned()));
        }
        if self.visited.len() >= MAX_BUNDLE_FILES { return Err(BundleError::TooManyFiles); }
        let source = (self.resolve)(path).ok_or_else(|| BundleError::MissingSource(path.to_owned()))?;
        self.total_bytes = self.total_bytes.checked_add(source.len()).ok_or(BundleError::TooManyBytes)?;
        if self.total_bytes > MAX_BUNDLE_BYTES { return Err(BundleError::TooManyBytes); }
        self.sources.insert(path.to_owned(), source.clone());
        self.active.push(path.to_owned());
        let (body, imports) = split_imports(path, &source)?;
        for import in imports {
            let target = normalize_path(path, &import).ok_or_else(|| BundleError::InvalidImportPath {
                from: path.to_owned(), path: import.clone(),
            })?;
            self.visit(&target, depth + 1)?;
        }
        let document = UiDocument::parse(&body).map_err(|source| BundleError::InvalidDocument {
            path: path.to_owned(), source,
        })?;
        self.active.pop();
        self.visited.insert(path.to_owned());
        if depth > 0 {
            self.modules.insert(path.to_owned(), document.clone());
        }
        Ok(document)
    }
}

fn split_imports(path: &str, source: &str) -> Result<(String, Vec<String>), BundleError> {
    // Keep byte offsets identical to the original file. Import declarations are
    // masked with same-byte-length whitespace instead of being removed; parser
    // diagnostics and syntax spans therefore remain valid against `source`.
    let mut cursor = 0usize;
    let mut imports = Vec::new();
    let mut ranges = Vec::<(usize, usize)>::new();
    let mut found_root = false;
    while cursor < source.len() {
        let rest = &source[cursor..];
        let whitespace = rest.bytes().take_while(|b| b.is_ascii_whitespace()).count();
        cursor += whitespace;
        if cursor >= source.len() { break; }
        let rest = &source[cursor..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").ok_or_else(|| BundleError::InvalidImport {
                path: path.into(), message: "unterminated comment".into(),
            })?;
            cursor += end + 3;
            continue;
        }
        if !found_root && rest.starts_with("<Import") {
            let end = rest.find("/>").ok_or_else(|| BundleError::InvalidImport {
                path: path.into(), message: "Import must be self-closing".into(),
            })?;
            let len = end + 2;
            let tag = &rest[..len];
            let src = parse_import_src(tag).ok_or_else(|| BundleError::InvalidImport {
                path: path.into(), message: "expected exactly one quoted src attribute".into(),
            })?;
            imports.push(src);
            ranges.push((cursor, cursor + len));
            cursor += len;
            continue;
        }
        if rest.starts_with('<') { found_root = true; }
        break;
    }
    if imports.len() > MAX_BUNDLE_FILES { return Err(BundleError::TooManyFiles); }

    let mut body = source.to_owned();
    for (start, end) in ranges {
        let original = &source[start..end];
        let mut masked = String::with_capacity(original.len());
        for ch in original.chars() {
            if ch == '\n' || ch == '\r' || ch == '\t' {
                masked.push(ch);
            } else {
                // Preserve UTF-8 byte offsets even for non-ASCII import paths.
                masked.extend(std::iter::repeat(' ').take(ch.len_utf8()));
            }
        }
        debug_assert_eq!(masked.len(), original.len());
        body.replace_range(start..end, &masked);
    }
    Ok((body, imports))
}

fn parse_import_src(tag: &str) -> Option<String> {
    let inner = tag.strip_prefix("<Import")?.strip_suffix("/>")?.trim();
    let inner = inner.strip_prefix("src")?.trim_start();
    let inner = inner.strip_prefix('=')?.trim_start();
    let quote = inner.chars().next()?;
    if quote != '\'' && quote != '"' { return None; }
    let end = inner[1..].find(quote)? + 1;
    if !inner[end + 1..].trim().is_empty() { return None; }
    let path = &inner[1..end];
    if path.is_empty() { return None; }
    Some(path.to_owned())
}

fn normalize_path(from: &str, requested: &str) -> Option<String> {
    normalize_path_with_extension(from, requested, ".cui")
}

fn normalize_path_with_extension(from: &str, requested: &str, extension: &str) -> Option<String> {
    if requested.is_empty() || requested.starts_with('/') || requested.contains('\\') || requested.contains('\0') {
        return None;
    }
    let mut parts: Vec<&str> = if from.is_empty() { Vec::new() } else { from.rsplit_once('/').map(|(parent, _)| parent.split('/').collect()).unwrap_or_default() };
    for part in requested.split('/') {
        match part {
            "" => return None,
            "." => {},
            ".." => { parts.pop()?; }
            value if value.contains(':') => return None,
            value => parts.push(value),
        }
    }
    let result = parts.join("/");
    if !result.ends_with(extension) || result.len() <= extension.len() { return None; }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_relative_imports_and_keeps_modules() {
        let files = BTreeMap::from([
            ("app/main.cui", "<Import src=\"./parts/header.cui\"/><Column><Text>App</Text></Column>"),
            ("app/parts/header.cui", "<Text>Header</Text>"),
        ]);
        let loaded = DocumentLoader::load("app/main.cui", |path| files.get(path).map(|s| s.to_string())).unwrap();
        assert_eq!(loaded.entry.root.children.len(), 1);
        assert!(loaded.modules.contains_key("app/parts/header.cui"));
    }

    #[test]
    fn rejects_cycles_and_path_escape() {
        let files = BTreeMap::from([
            ("main.cui", "<Import src=\"sub/child.cui\"/><Text>main</Text>"),
            ("sub/child.cui", "<Import src=\"../main.cui\"/><Text>child</Text>"),
        ]);
        assert!(matches!(DocumentLoader::load("main.cui", |p| files.get(p).map(|s| s.to_string())), Err(BundleError::ImportCycle(_))));
        assert!(DocumentLoader::load("main.cui", |_| Some("<Import src=\"../../escape.cui\"/><Text/>".into())).is_err());
    }

    #[test]
    fn rejects_unsafe_and_non_cui_paths() {
        assert!(normalize_path("", "/etc/passwd").is_none());
        assert!(normalize_path("", "../outside.cui").is_none());
        assert!(normalize_path("", "script.rs").is_none());
        assert!(normalize_path("", "folder\\file.cui").is_none());
    }

    #[test]
    fn retains_original_sources_and_formats_source_diagnostics() {
        let files = BTreeMap::from([
            ("app/main.cui", "<Import src=\"parts/title.cui\"/><Column><Text>Main</Text></Column>"),
            ("app/parts/title.cui", "<Text>Title</Text>"),
        ]);
        let loaded = DocumentLoader::load("app/main.cui", |path| files.get(path).map(|s| s.to_string())).unwrap();
        assert_eq!(loaded.source("app/main.cui"), files.get("app/main.cui").copied());
        assert_eq!(loaded.source("app/parts/title.cui"), files.get("app/parts/title.cui").copied());
        let error = DocumentError { offset: 7, line: 2, column: 4, message: "unknown widget".into() };
        assert_eq!(loaded.diagnostic("app/parts/title.cui", &error).to_string(), "app/parts/title.cui:2:4: unknown widget");
    }

    #[test]
    fn loads_cui_and_cuis_as_one_styled_document_and_reevaluates_viewport() {
        use crate::{DeviceClass, Widget};
        use crate::style::{ElementState, StyleEnvironment};
        let files = BTreeMap::from([
            ("app/main.cui", "<Column><Button class=\"primary compact\" data-variant=\"danger\">Delete</Button></Column>"),
            ("app/theme.cuis", "Button.primary[variant=\"danger\"] { radius: 7; } @media (max-width: 500px) { Button.primary[variant=\"danger\"] { radius: 14; } }"),
        ]);
        let mut styled = DocumentLoader::load_styled("app/main.cui", "theme.cuis", |path| files.get(path).map(|s| s.to_string())).unwrap();
        let phone = StyleEnvironment { width: 390.0, height: 844.0, device: DeviceClass::Phone };
        styled.apply_styles(ElementState::default(), phone).unwrap();
        assert_eq!(styled.document.entry.root.children[0].style.radius, 14.0);
        let desktop = StyleEnvironment { width: 1280.0, height: 800.0, device: DeviceClass::Desktop };
        styled.apply_styles(ElementState::default(), desktop).unwrap();
        assert_eq!(styled.document.entry.root.children[0].style.radius, 7.0);
        assert!(matches!(&styled.document.entry.root.children[0].widget, Widget::Button { .. }));
        assert_eq!(styled.stylesheet_path, "app/theme.cuis");
    }

    #[test]
    fn rejects_stylesheet_path_escape_and_missing_stylesheet() {
        assert!(matches!(DocumentLoader::load_styled("app/main.cui", "../../evil.cuis", |_| Some("<Text/>".into())), Err(BundleError::InvalidStylesheetPath(_))));
        assert!(matches!(DocumentLoader::load_styled("app/main.cui", "theme.cuis", |path| if path.ends_with("main.cui") { Some("<Text/>".into()) } else { None }), Err(BundleError::MissingStylesheet(_))));
    }

    #[test]
    fn missing_dependency_is_reported() {
        let error = DocumentLoader::load("main.cui", |_| Some("<Import src=\"missing.cui\"/><Text/>".into())).unwrap_err();
        assert_eq!(error, BundleError::MissingSource("missing.cui".into()));
    }

    #[test]
    fn import_masking_preserves_original_byte_offsets_and_lines() {
        let source = "<!-- λ -->\n<Import src=\"parts/λ.cui\"/>\n<Column>\n  <Text>λ</Text>\n</Column>";
        let (body, imports) = split_imports("main.cui", source).unwrap();
        assert_eq!(imports, vec!["parts/λ.cui"]);
        assert_eq!(body.len(), source.len());
        let text_offset = source.find("<Text>").unwrap();
        assert_eq!(&body[text_offset..text_offset + 6], "<Text>");
        let parsed = UiDocument::parse(&body).unwrap();
        assert_eq!(parsed.root.children.len(), 1);
    }

    #[test]
    fn imported_prefix_does_not_shift_parse_error_offsets() {
        let source = "<Import src=\"parts/a.cui\"/>\n<Unknown/>";
        let (body, _) = split_imports("main.cui", source).unwrap();
        let error = UiDocument::parse(&body).unwrap_err();
        let expected = source.find("<Unknown").unwrap();
        assert_eq!(error.offset, expected);
        assert_eq!(error.line, 2);
    }

    #[test]
    fn loaded_bundle_resolves_original_source_coordinates() {
        let files = BTreeMap::from([
            ("ui/main.cui".to_owned(), "<Column>\n  <Text>λ</Text>\n</Column>".to_owned()),
        ]);
        let loaded = DocumentLoader::load("ui/main.cui", |path| files.get(path).cloned()).unwrap();
        let offset = files["ui/main.cui"].find('λ').unwrap();
        let location = loaded.locate("ui/main.cui", offset).unwrap();
        assert_eq!((location.line, location.column), (2, 9));
        let range = loaded.locate_span("ui/main.cui", crate::syntax::SourceSpan { start: offset, end: offset + 'λ'.len_utf8() }).unwrap();
        assert_eq!(range.end.offset - range.start.offset, 2);
        assert!(loaded.locate("missing.cui", 0).is_none());
    }

}
