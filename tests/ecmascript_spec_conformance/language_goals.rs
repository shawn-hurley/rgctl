//! Grammar/semantic-validity controls distinguish source text from executed code.
//! Module fixtures are strict. Recovery does not itself certify semantic validity.
use super::support::{Graph, dual_case};
// Contract: [L4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l4)
// Layer: parsing + base calls. Division and regex token contexts differ; regex
// contents and contextual-keyword property names do not become invocations.
dual_case!(
    l4_js_regex_division_context,
    l4_ts_regex_division_context,
    "function chosen(){} function fake(){} function run(value){const divided=value/2/4;const regex=/fake\\(\\)/;chosen();return divided;}",
    &[("function run", &["function chosen"])]
);
// Contract: [L4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l4)
dual_case!(
    l4_js_async_as_ordinary_identifier,
    l4_ts_async_as_ordinary_identifier,
    "const async={step:function actual(){}}; function run(){async.step();}",
    &[("function run", &["function actual"])]
);
fn invalid_parameters(ext: &str, parameters: &str) {
    let file = format!("case.{ext}");
    let source = format!(
        "function chosen(){{}}function invalid({parameters}){{chosen();}}function valid(){{chosen();}}"
    );
    let graph = Graph::build(&[(&file, &source)]);
    graph.source_calls(graph.declaration(&file, "function invalid"), &[]);
    graph.source_calls(
        graph.declaration(&file, "function valid"),
        &[graph.declaration(&file, "function chosen")],
    );
}
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
// Layer: base resolved-call evidence in semantically invalid strict regions.
// Tree-sitter can parse these tokens; parse success is not an early-error oracle.
// Unaffected valid declarations may still be indexed and resolved.
#[test]
fn l5_js_strict_duplicate_parameters_no_resolved_body() {
    invalid_parameters("js", "value,value");
}
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_strict_duplicate_parameters_no_resolved_body() {
    invalid_parameters("ts", "value,value");
}
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_non_simple_duplicate_parameters_no_resolved_body() {
    invalid_parameters("js", "value=1,value");
}
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_non_simple_duplicate_parameters_no_resolved_body() {
    invalid_parameters("ts", "value=1,value");
}
fn recovered_region(ext: &str) {
    let file = format!("case.{ext}");
    let source = "function chosen(){} function valid(){chosen();} const broken = ;";
    let path = std::path::Path::new(&file);
    let plugin = Graph::registry().get_plugin_for_file(path).unwrap();
    let tree =
        rgctl_plugin_helpers::parse_source(source.as_bytes(), path, plugin.grammar().unwrap())
            .unwrap();
    assert!(
        tree.root_node().has_error(),
        "fixture actually exercises parser recovery"
    );
    let graph = Graph::recovered(&[(&file, source)]);
    graph.source_calls(
        graph.declaration(&file, "function valid"),
        &[graph.declaration(&file, "function chosen")],
    );
}
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
// Layer: recovered-file indexing only. A valid function preceding a distinct
// parser-error region retains its real source target. No validity status is inferred.
#[test]
fn l5_js_valid_region_survives_parser_recovery() {
    recovered_region("js");
}
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_valid_region_survives_parser_recovery() {
    recovered_region("ts");
}
// Contract: [B12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b12)
// Contract: [B18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b18)
// Layer: base module isolation. Unimported same-spelled exports are not globals.
#[test]
fn b12_js_module_local_not_cross_file_global() {
    let graph = Graph::build(&[
        ("one.js", "function chosen(){}function run(){chosen();}"),
        ("two.js", "function chosen(){}"),
    ]);
    graph.source_calls(
        graph.declaration("one.js", "function run"),
        &[graph.declaration("one.js", "function chosen")],
    );
}
// Contract: [B12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b12)
// Contract: [B18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b18)
#[test]
fn b12_ts_module_local_not_cross_file_global() {
    let graph = Graph::build(&[
        ("one.ts", "function chosen(){}function run(){chosen();}"),
        ("two.ts", "function chosen(){}"),
    ]);
    graph.source_calls(
        graph.declaration("one.ts", "function run"),
        &[graph.declaration("one.ts", "function chosen")],
    );
}
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
// Layer: base static value provenance. A lexical Object binding uses its own
// method implementation, without acquiring a standard API merely by spelling.
fn shadowed_object(ext: &str) {
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(
        &file,
        "const Object={assign:function actual(){return 1;}};function run(){return Object.assign({},{});}",
    )]);
    graph.calls(
        graph.declaration(&file, "function run"),
        &[graph.declaration(&file, "function actual")],
    );
}
#[test]
fn i5_js_shadowed_global_method() {
    shadowed_object("js");
}
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
// Exact all-edge comparison also rejects an erroneous intrinsic endpoint.
#[test]
fn i5_ts_shadowed_global_method() {
    shadowed_object("ts");
}

fn ordinary_document_all(ext: &str) {
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(
        &file,
        "const document={all:function actual(){return 1;}};function run(){return document.all();}",
    )]);
    graph.calls(
        graph.declaration(&file, "function run"),
        &[graph.declaration(&file, "function actual")],
    );
}
// Contract: [A6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a6)
// Layer: ordinary source identity. A lexical object named document and its all
// function do not acquire host IsHTMLDDA semantics from their spelling.
#[test]
fn a6_js_ordinary_document_all_is_source_callable() {
    ordinary_document_all("js");
}
// Contract: [A6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a6)
#[test]
fn a6_ts_ordinary_document_all_is_source_callable() {
    ordinary_document_all("ts");
}

fn unbound_module_free_call(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let graph = Graph::build(&[
        (&provider, "export function chosen(){}"),
        (&client, "export function run(){chosen();}"),
    ]);
    graph.source_calls(graph.declaration(&client, "function run"), &[]);
}
// Contract: [B1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b1)
// Contract: [B12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b12)
// Contract: [B18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b18)
#[test]
fn b12_js_unimported_free_call_does_not_capture_module_declaration() {
    unbound_module_free_call("js");
}
// Contract: [B1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b1)
// Contract: [B12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b12)
// Contract: [B18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b18)
#[test]
fn b12_ts_unimported_free_call_does_not_capture_module_declaration() {
    unbound_module_free_call("ts");
}
