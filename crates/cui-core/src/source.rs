//! Source indexing and byte-span to human-coordinate conversion.
//!
//! CUI parsers keep UTF-8 byte offsets so spans can slice the original source
//! without lossy conversions. `SourceIndex` provides the corresponding
//! one-based line and Unicode-scalar column for diagnostics and editor tooling.

use crate::syntax::SourceSpan;

/// One-based human-readable source coordinate plus its original UTF-8 byte offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceLocation {
    pub offset: usize,
    pub line: usize,
    pub column: usize,
}

/// Human-readable coordinates for both ends of a source range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceRange {
    pub start: SourceLocation,
    pub end: SourceLocation,
}

/// A source range qualified by the canonical identity supplied by the host.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceOrigin {
    pub path: String,
    pub range: SourceRange,
}

/// Compact line index for one immutable UTF-8 source file.
///
/// The index owns the exact UTF-8 source buffer and a compact table of line-start
/// byte offsets. Reusing one index avoids rescanning the file for each diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceIndex {
    source: String,
    line_starts: Vec<usize>,
}

impl SourceIndex {
    pub fn new(source: &str) -> Self {
        let mut line_starts = vec![0];
        for (offset, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(offset + 1);
            }
        }
        Self { source: source.to_owned(), line_starts }
    }

    pub fn line_count(&self) -> usize { self.line_starts.len() }
    pub fn source(&self) -> &str { &self.source }

    /// Resolve a UTF-8 byte offset. Offsets inside a multibyte code point and
    /// offsets beyond the source are rejected rather than rounded silently.
    pub fn locate(&self, offset: usize) -> Option<SourceLocation> {
        if offset > self.source.len() || !self.source.is_char_boundary(offset) {
            return None;
        }
        let line_index = self.line_starts.partition_point(|start| *start <= offset).saturating_sub(1);
        let line_start = self.line_starts[line_index];
        let column = self.source.get(line_start..offset)?.chars().count() + 1;
        Some(SourceLocation { offset, line: line_index + 1, column })
    }

    pub fn locate_span(&self, span: SourceSpan) -> Option<SourceRange> {
        if span.start > span.end { return None; }
        Some(SourceRange {
            start: self.locate(span.start)?,
            end: self.locate(span.end)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_unicode_columns_and_preserves_byte_offsets() {
        let source = "<Text>λ👋</Text>\n<Button/>";
        let index = SourceIndex::new(source);
        let lambda = source.find('λ').unwrap();
        let location = index.locate(lambda).unwrap();
        assert_eq!((location.line, location.column, location.offset), (1, 7, lambda));
        let button = source.find("Button").unwrap();
        assert_eq!(index.locate(button).unwrap().line, 2);
    }

    #[test]
    fn handles_empty_lines_crlf_and_end_of_file() {
        let source = "A\r\n\nB\n";
        let index = SourceIndex::new(source);
        assert_eq!(index.line_count(), 4);
        assert_eq!(index.locate(3).unwrap().line, 2);
        assert_eq!(index.locate(4).unwrap().line, 3);
        assert_eq!(index.locate(source.len()).unwrap().line, 4);
    }

    #[test]
    fn rejects_invalid_offsets_and_ranges() {
        let source = "λx";
        let index = SourceIndex::new(source);
        assert!(index.locate(1).is_none());
        assert!(index.locate(source.len() + 1).is_none());
        assert!(index.locate(0).is_some());
        assert!(index.locate_span(SourceSpan { start: 2, end: 1 }).is_none());
    }
}
