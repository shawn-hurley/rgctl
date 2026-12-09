//! Node.js 22.9 CommonJS legacy subsets, validated separately from browser Script
//! eligibility. The .cjs wrapper is sloppy unless the function has a directive.
//! These cases do not establish a browser host/IsHTMLDDA/Annex-policy interface.
use super::{flow_support::Native, support::Graph};
fn cjs_targets(source: &str, expected: &[&str]) {
    let graph = Graph::build(&[("case.cjs", source)]);
    let targets: Vec<_> = expected
        .iter()
        .map(|m| graph.declaration("case.cjs", m))
        .collect();
    graph.source_calls(graph.declaration("case.cjs", "function run"), &targets);
}
// Contract: [A1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a1)
// Layer: lexical/base-call subset. Node's permitted HTML-like comment lines
// contain inert call-like text; ordinary source calls retain their real identity.
#[test]
fn a1_node_html_comment_lines_are_inert() {
    cjs_targets(
        "<!-- decoy()\nfunction decoy(){}\nfunction chosen(){}\nfunction run(){chosen();}\n--> decoy()\n",
        &["function chosen"],
    );
}
// Contract: [A2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a2)
// Node sloppy block-function update supplies the function-local legacy var value.
#[test]
fn a2_node_sloppy_block_function_outer_binding() {
    cjs_targets(
        "function chosen(){return 0;}function run(){if(true){function chosen(){return 1;}}return chosen();}",
        &["function chosen(){return 1"],
    );
}
// Contract: [A2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a2)
// Strict function block declarations do not create the sloppy outer update.
#[test]
fn a2_node_strict_block_function_stays_block_local() {
    cjs_targets(
        "function chosen(){return 0;}function run(){'use strict';if(true){function chosen(){return 1;}}return chosen();}",
        &["function chosen(){return 0"],
    );
}
// Contract: [A3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a3)
// Layer: Node legacy parse/instantiation. A permitted bare-if function supplies
// the later local call. Browser eligibility and invalid strict forms are separate.
#[test]
fn a3_node_sloppy_if_function_binding() {
    cjs_targets(
        "function run(){if(true) function chosen(){return 1;}return chosen();}",
        &["function chosen"],
    );
}
// Contract: [A3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a3)
#[test]
fn a3_node_sloppy_labelled_function_binding() {
    cjs_targets(
        "function run(){label: function chosen(){return 1;}return chosen();}",
        &["function chosen"],
    );
}
// Contract: [A4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a4)
// A same-named var initializer in a simple catch assigns the catch binding;
// the containing var retains its original callable after the catch completes.
#[test]
fn a4_node_catch_var_initializer_does_not_overwrite_outer() {
    cjs_targets(
        "function run(){var chosen=function outer(){return 1;};try{throw 0;}catch(chosen){var chosen=function inner(){return 2;};}return chosen();}",
        &["function outer"],
    );
}
// Contract: [A4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a4)
// Layer: base call/native operands. The permitted legacy for-in initializer
// executes its source call; this does not certify all enumeration or var effects.
#[test]
fn a4_node_for_in_initializer_call_is_preserved() {
    let source = "function initialize(){return 1;}function run(object){for(var key=initialize() in object){}}";
    cjs_targets(source, &["function initialize"]);
    let native = Native::build("cjs", source);
    let run = native.function("case.cjs", "function run");
    let calls = &native.icfg.function_cfgs[&run].operands.calls;
    assert_eq!(calls.len(), 1);
    assert_eq!(
        &source[calls[0].span.start as usize..calls[0].span.end as usize],
        "initialize()"
    );
}
// Contract: [B20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b20)
// Contract: [B13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b13)
// Layer: closed Node sloppy with lookup. A proven object property shadows the
// outer binding; an explicit unscopables entry instead exposes the outer binding.
#[test]
fn b20_node_known_with_property_selected() {
    cjs_targets(
        "function chosen(){return 0;}const scope={chosen:function actual(){return 1;}};function run(){with(scope){return chosen();}}",
        &["function actual"],
    );
}
// Contract: [B20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b20)
// Contract: [B13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b13)
#[test]
fn b20_node_unscopables_exposes_outer_binding() {
    cjs_targets(
        "function chosen(){return 0;}const scope={chosen:function actual(){return 1;},[Symbol.unscopables]:{chosen:true}};function run(){with(scope){return chosen();}}",
        &["function chosen"],
    );
}

fn invalid_legacy_region(source: &str) {
    let graph = super::support::Graph::recovered(&[("case.js", source)]);
    let chosen = graph.declaration("case.js", "function chosen");
    let valid = graph.declaration("case.js", "function valid");
    graph.source_calls(valid, &[chosen]);
    let begin = source.find("function invalid").unwrap() as u32;
    let end = source.find("function valid").unwrap() as u32;
    assert!(
        !graph.edges.iter().any(
            |edge| edge.edge_type == rgctl_graph::schema::EdgeType::Calls
                && edge.to == chosen.id
                && graph.nodes.iter().any(|node| node.id == edge.from
                    && node.start_byte.is_some_and(|at| begin <= at && at < end))
        ),
        "strict/module-ineligible legacy region cannot provide a resolved source call"
    );
}
// Contract: [A1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a1)
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn a1_module_legacy_comment_invalid_region_has_no_resolved_call() {
    invalid_legacy_region(
        "function chosen(){}function invalid(){\n<!-- comment\n chosen();\n}function valid(){chosen();}",
    );
}
// Contract: [A3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a3)
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn a3_strict_labelled_declaration_has_no_resolved_body_call() {
    invalid_legacy_region(
        "function chosen(){}function invalid(){'use strict';label:function inner(){chosen();}}function valid(){chosen();}",
    );
}
