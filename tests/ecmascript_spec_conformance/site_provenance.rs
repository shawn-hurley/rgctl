//! Source-fact selection controls: a nested standard call is not the callee of
//! a later invocation of its result. Expected targets are assertions, not inputs.
use super::support::Graph;
use rgctl_graph::schema::EdgeType;
fn result_invocation(ext: &str, parenthesized: bool, inner: bool) {
    let file = format!("case.{ext}");
    let map = if parenthesized {
        "[1].map((first))"
    } else {
        "[1].map(first)"
    };
    let expression = format!("{map}()");
    let source = format!("function first(){{return 1;}}function run(){{return {expression};}}");
    let graph = Graph::build(&[(&file, &source)]);
    let api = graph.standard("Array.prototype.map");
    let first = graph.declaration(&file, "function first");
    let run = graph.declaration(&file, "function run");
    let start = source.find(&expression).unwrap();
    let end = start + if inner { map.len() } else { expression.len() };
    let selected = graph.at_site(&file, start, end);
    if inner {
        selected.calls(
            selected.declaration(&file, "function run"),
            &[selected.standard("Array.prototype.map")],
        );
        selected.source_calls(
            selected.standard("Array.prototype.map"),
            &[selected.declaration(&file, "function first")],
        );
    } else {
        assert!(
            !selected
                .edges
                .iter()
                .any(|e| e.from == run.id && e.to == api.id && e.edge_type == EdgeType::Calls),
            "calling a map result must not inherit the inner map invocation"
        );
        assert!(
            !selected
                .edges
                .iter()
                .any(|e| e.from == api.id && e.to == first.id && e.edge_type == EdgeType::Calls),
            "the inner callback relation does not belong to the outer result invocation"
        );
        // No assertion that the result is proven noncallable: current result
        // analysis may leave that unknown. This checks exact source attribution.
    }
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Contract: [G2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g2)
// Layer: extraction-selected site evidence/test adapter. Positive inner control.
#[test]
fn i2_js_inner_map_site_keeps_its_callback() {
    result_invocation("js", false, true);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn i2_ts_inner_map_site_keeps_its_callback() {
    result_invocation("ts", false, true);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// The inner and outer invocations start at the same byte but end differently.
#[test]
fn i2_js_result_call_does_not_inherit_inner_map_site() {
    result_invocation("js", false, false);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn i2_ts_result_call_does_not_inherit_inner_map_site() {
    result_invocation("ts", false, false);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Parentheses change the argument span while the callback reference stays inside it.
#[test]
fn i2_js_parenthesized_callback_stays_with_inner_site() {
    result_invocation("js", true, false);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn i2_ts_parenthesized_callback_stays_with_inner_site() {
    result_invocation("ts", true, false);
}

fn callback_factory_site(ext: &str) {
    use rgctl_plugin_api::StandardCallRole;
    let file = format!("case.{ext}");
    let source = "function factory(){return function selected(){};}function run(){return [1].map(factory());}";
    let graph = Graph::build(&[(&file, source)]);
    // The last spelling is the written invocation, after the declaration.
    let start = source.rfind("factory()").unwrap();
    let selected = graph.at_site(&file, start, start + "factory()".len());
    selected.calls(
        selected.declaration(&file, "function run"),
        &[selected.declaration(&file, "function factory")],
    );
    assert!(
        !selected
            .extractions
            .iter()
            .flat_map(|e| &e.relations)
            .any(|r| r
                .standard_call
                .as_deref()
                .is_some_and(|s| s.role == StandardCallRole::Callback)),
        "the outer map callback fact must not masquerade as the explicit factory invocation"
    );
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Callback argument evaluation is distinct from later callback invocation.
#[test]
fn i2_js_callback_factory_call_has_its_own_site() {
    callback_factory_site("js");
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn i2_ts_callback_factory_call_has_its_own_site() {
    callback_factory_site("ts");
}
fn nested_callback_expression(ext: &str) {
    use rgctl_plugin_api::StandardCallRole;
    let file = format!("case.{ext}");
    let source = "function first(){return 1;}function run(){return [1].map([2].map(first));}";
    let graph = Graph::build(&[(&file, source)]);
    let nested = "[2].map(first)";
    let start = source.find(nested).unwrap();
    let selected = graph.at_site(&file, start, start + nested.len());
    selected.calls(
        selected.declaration(&file, "function run"),
        &[selected.standard("Array.prototype.map")],
    );
    selected.source_calls(
        selected.standard("Array.prototype.map"),
        &[selected.declaration(&file, "function first")],
    );
    let callbacks: Vec<_> = selected
        .extractions
        .iter()
        .flat_map(|e| &e.relations)
        .filter_map(|r| {
            r.standard_call
                .as_deref()
                .filter(|s| s.role == StandardCallRole::Callback)
        })
        .collect();
    assert_eq!(
        callbacks.len(),
        1,
        "only inner source callback fact belongs to this selected invocation"
    );
    assert_eq!(callbacks[0].invocation_start_byte as usize, start);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// A nested map expression used as an argument is not its own callback fact.
// The outer callback's runtime capability error is not certified by this test.
#[test]
fn i2_js_nested_callback_expression_keeps_inner_owner() {
    nested_callback_expression("js");
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn i2_ts_nested_callback_expression_keeps_inner_owner() {
    nested_callback_expression("ts");
}
fn long_callback(ext: &str) {
    let file = format!("case.{ext}");
    let body = "x".repeat(usize::from(u16::MAX) + 1);
    let inner = format!("[1].map(function selected(){{/*{body}*/return 1;}})");
    let source = format!("function run(){{return {inner}();}}");
    let graph = Graph::build(&[(&file, &source)]);
    let start = source.find(&inner).unwrap();
    let selected = graph.at_site(&file, start, start + inner.len());
    selected.source_calls(
        selected.standard("Array.prototype.map"),
        &[selected.declaration(&file, "function selected")],
    );
    let outer = graph.at_site(&file, start, start + inner.len() + 2);
    assert!(
        !outer
            .edges
            .iter()
            .any(|e| e.from == graph.declaration(&file, "function run").id
                && e.to == graph.standard("Array.prototype.map").id
                && e.edge_type == EdgeType::Calls),
        "long source locations still distinguish the map result invocation"
    );
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Contract: [G2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g2)
// Full source locations retain attribution beyond compact u16 byte lengths.
#[test]
fn i2_js_long_callback_uses_full_source_span() {
    long_callback("js");
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Contract: [G2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g2)
#[test]
fn i2_ts_long_callback_uses_full_source_span() {
    long_callback("ts");
}
fn chain_callbacks(ext: &str, same: bool) {
    let file = format!("case.{ext}");
    let second = if same { "first" } else { "second" };
    let inner = "[1].map(first)";
    let outer = format!("{inner}.map({second})");
    let source = format!(
        "function first(){{return 1;}}function second(){{return 2;}}function run(){{return {outer};}}"
    );
    let graph = Graph::build(&[(&file, &source)]);
    let start = source.find(&outer).unwrap();
    let selected_inner = graph.at_site(&file, start, start + inner.len());
    selected_inner.source_calls(
        selected_inner.standard("Array.prototype.map"),
        &[selected_inner.declaration(&file, "function first")],
    );
    let selected_outer = graph.at_site(&file, start, start + outer.len());
    let marker = format!("function {second}");
    selected_outer.calls(
        selected_outer.declaration(&file, "function run"),
        &[selected_outer.standard("Array.prototype.map")],
    );
    selected_outer.source_calls(
        selected_outer.standard("Array.prototype.map"),
        &[selected_outer.declaration(&file, &marker)],
    );
    let callback_refs: Vec<_> = selected_outer
        .extractions
        .iter()
        .flat_map(|e| &e.relations)
        .filter(|r| {
            r.standard_call
                .as_deref()
                .is_some_and(|s| s.role == rgctl_plugin_api::StandardCallRole::Callback)
        })
        .collect();
    assert_eq!(
        callback_refs.len(),
        1,
        "same-named callback references still have distinct originating occurrences"
    );
    let outer_reference = start + outer.rfind(second).unwrap();
    assert_eq!(
        callback_refs[0].call_site_start_byte,
        Some(outer_reference as u32)
    );
}
// Contract: [I1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Producer/resolution regression: map's array result supports the next map;
// each callback belongs to its actual originating invocation. Current literal-
// receiver-only annotation is insufficient; no new interface is assumed here.
#[test]
fn i2_js_chained_maps_keep_distinct_callback_sites() {
    chain_callbacks("js", false);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn i2_ts_chained_maps_keep_distinct_callback_sites() {
    chain_callbacks("ts", false);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Equal callback declarations do not erase the two different reference sites.
#[test]
fn i2_js_reused_callback_keeps_outer_reference_site() {
    chain_callbacks("js", true);
}
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn i2_ts_reused_callback_keeps_outer_reference_site() {
    chain_callbacks("ts", true);
}
