//! Anonymous siblings retain distinct lexical identities across layout/body edits.
use super::support::Graph;
fn anonymous_stability(ext: &str) {
    let file = format!("case.{ext}");
    let first = "function left(){}function right(){}function changed(){}function run(){consume(()=>left());consume(()=>right());}";
    let body = "function left(){}function right(){}function changed(){}function run(){consume(()=>changed());consume(()=>right());}";
    let before = Graph::build(&[(&file, first)]);
    let edited = Graph::build(&[(&file, body)]);
    let moved = Graph::build(&[(&file, &format!("/* λ layout */\n\n{body}"))]);
    let left = before.declaration(&file, "()=>left()");
    let right = before.declaration(&file, "()=>right()");
    assert_ne!(left.id, right.id, "sibling arrows never merge");
    for graph in [&edited, &moved] {
        assert_eq!(
            graph.declaration(&file, "()=>changed()").id,
            left.id,
            "body/layout is not callable identity"
        );
        assert_eq!(graph.declaration(&file, "()=>right()").id, right.id);
        graph.source_calls(
            graph.declaration(&file, "()=>changed()"),
            &[graph.declaration(&file, "function changed")],
        );
        graph.source_calls(
            graph.declaration(&file, "()=>right()"),
            &[graph.declaration(&file, "function right")],
        );
    }
}
// Contract: [G1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g1)
#[test]
fn g1_js_anonymous_siblings_body_and_layout_identity() {
    anonymous_stability("js");
}
// Contract: [G1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g1)
#[test]
fn g1_ts_anonymous_siblings_body_and_layout_identity() {
    anonymous_stability("ts");
}
