//! Source text conformance using actual UTF-8 anchors and explicit Module fixtures.
use super::support::dual_case;
// Contract: [L1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l1)
// Escaped identifier spelling has the same StringValue as the ordinary call spelling.
dual_case!(
    l1_js_escaped_identifier,
    l1_ts_escaped_identifier,
    "function \\u0063hosen(){} function run(){chosen();}",
    &[("function run", &["function \\u0063hosen"])]
);
// Contract: [L1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l1)
// Canonically equivalent Unicode text is not automatically the same IdentifierName.
dual_case!(
    l1_js_unicode_names_not_normalized,
    l1_ts_unicode_names_not_normalized,
    "function é(){return 1;} function é(){return 2;} function run(){é();}",
    &[("function run", &["function é"])]
);
// Contract: [L6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l6)
// Exact declaration byte offsets after UTF-8 trivia; not marker containment alone.
fn utf8_anchors(ext: &str) {
    let file = format!("case.{ext}");
    let source = "/* λ 🦀 chosen() */ function chosen(){} function run(){chosen();}";
    let graph = super::support::Graph::build(&[(&file, source)]);
    let chosen = graph.declaration(&file, "function chosen");
    let declaration = "function chosen(){}";
    let start = source.find(declaration).unwrap() as u32;
    assert_eq!(chosen.start_byte, Some(start));
    assert_eq!(chosen.end_byte, Some(start + declaration.len() as u32));
    graph.source_calls(graph.declaration(&file, "function run"), &[chosen]);
}
#[test]
fn l6_js_utf8_byte_anchors() {
    utf8_anchors("js");
}
#[test]
fn l6_ts_utf8_byte_anchors() {
    utf8_anchors("ts");
}
// Contract: [L7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l7)
// Ordinary template substitutions execute; inert template text does not.
dual_case!(
    l7_js_template_substitution,
    l7_ts_template_substitution,
    "function chosen(){} function inert(){} function run(){return `inert() ${chosen()}`;}",
    &[("function run", &["function chosen"])]
);
