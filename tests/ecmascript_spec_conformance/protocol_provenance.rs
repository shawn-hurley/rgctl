//! Imported hooks, getter-produced methods and source overrides keep provenance.
use super::support::{Graph, dual_case};

fn ordinary_method(ext: &str, member: &str) {
    let file = format!("case.{ext}");
    let source = format!(
        "const object={{{member}:function actual(){{}}}};function run(){{object.{member}();}}"
    );
    let graph = Graph::build(&[(&file, &source)]);
    graph.calls(
        graph.declaration(&file, "function run"),
        &[graph.declaration(&file, "function actual")],
    );
}
// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
dual_case!(
    i69_js_getter_produced_proxy_trap,
    i69_ts_getter_produced_proxy_trap,
    "function actual(target,receiver,args){return 1;}function target(){}const handler={get apply(){return actual;}};const proxy=new Proxy(target,handler);function run(){return proxy();}",
    &[("function run", &["get apply", "function actual"])]
);

fn imported_hook(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let source = format!(
        "import {{actual as alias}} from './{provider}';const object={{[Symbol.toPrimitive]:alias}};function actual(){{}}function run(){{return +object;}}"
    );
    let graph = Graph::build(&[
        (&provider, "export function actual(hint){return 1;}"),
        (&client, &source),
        ("decoy.js", "export function actual(){}"),
    ]);
    graph.source_calls(
        graph.declaration(&client, "function run"),
        &[graph.declaration(&provider, "function actual")],
    );
}

// Contract: [F19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f19)
// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
#[test]
fn f19_js_imported_aliased_coercion_hook() {
    imported_hook("js");
}

// Contract: [F19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f19)
// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
#[test]
fn f19_ts_imported_aliased_coercion_hook() {
    imported_hook("ts");
}

// Contract: [C6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c6)
// Exact all-call edges reject an extra Function.prototype intrinsic as well as source decoys.
#[test]
fn c6_js_ordinary_call_method() {
    ordinary_method("js", "call");
}

// Contract: [C7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c7)
// Exact all-call edges reject an extra Function.prototype intrinsic as well as source decoys.
#[test]
fn c7_js_ordinary_apply_method() {
    ordinary_method("js", "apply");
}

// Contract: [C8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c8)
// Exact all-call edges reject an extra Function.prototype intrinsic as well as source decoys.
#[test]
fn c8_js_ordinary_bind_method() {
    ordinary_method("js", "bind");
}

// Contract: [C6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c6)
// Exact all-call edges reject an extra Function.prototype intrinsic as well as source decoys.
#[test]
fn c6_ts_ordinary_call_method() {
    ordinary_method("ts", "call");
}

// Contract: [C7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c7)
// Exact all-call edges reject an extra Function.prototype intrinsic as well as source decoys.
#[test]
fn c7_ts_ordinary_apply_method() {
    ordinary_method("ts", "apply");
}

// Contract: [C8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c8)
// Exact all-call edges reject an extra Function.prototype intrinsic as well as source decoys.
#[test]
fn c8_ts_ordinary_bind_method() {
    ordinary_method("ts", "bind");
}
