# CUI syntax tree

`cui_core::syntax::SyntaxDocument::parse` parses a CUI source file into a source-preserving tree. Unlike `UiDocument::parse`, this layer does not resolve widget names or construct runtime elements. Unknown names are intentionally retained so later semantic passes can resolve built-in widgets and user-defined components uniformly.

Every node has a UTF-8 byte `SourceSpan`. Element nodes retain their opening and closing tag spans; attributes retain their own spans and decoded values. Text nodes preserve whitespace and decode XML named/numeric character references. Comments are omitted from the tree.

```rust
use cui_core::syntax::{NodeKind, SyntaxDocument};

let syntax = SyntaxDocument::parse(
    r#"<Component name="Card"><Text>{{title}}</Text></Component>"#
)?;
if let NodeKind::Element(component) = &syntax.root.kind {
    assert_eq!(component.attribute("name"), Some("Card"));
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

The parser enforces 4 MiB source, 128 nesting levels, and 100,000 nodes. It validates tag matching, duplicate attributes, comment termination, and entity references. This AST is a compiler foundation, not yet a component-expansion engine; `UiDocument` remains the existing runtime-facing parser.
