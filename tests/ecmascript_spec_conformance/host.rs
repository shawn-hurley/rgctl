//! Node.js 22.9.0 CommonJS/sloppy source fixtures, separate from Module fixtures.
use super::support::Graph;
fn cjs(provider: &str, expected: Option<&str>) {
    let graph = Graph::build(&[
        ("provider.cjs", provider),
        (
            "client.cjs",
            "const {chosen}=require('./provider.cjs'); function run(){chosen();}",
        ),
        ("decoy.cjs", "function chosen(){}"),
    ]);
    let targets: Vec<_> = expected
        .into_iter()
        .map(|marker| graph.declaration("provider.cjs", marker))
        .collect();
    graph.source_calls(graph.declaration("client.cjs", "function run"), &targets);
}
// Contract: [N3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n3)
// Initially aliased exports writes establish the required exported callable value.
#[test]
fn n3_exports_property_alias() {
    cjs(
        "function actual(){} exports.chosen=actual;",
        Some("function actual"),
    );
}
// Contract: [N3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n3)
// Rebinding exports alone does not replace module.exports.
#[test]
fn n3_rebinding_exports_is_not_replacement() {
    cjs("function actual(){} exports={chosen:actual};", None);
}
// Contract: [N1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n1)
// An ordinary supplied object has no proven host-module alias; its exports
// write cannot modify the actual CommonJS module. The shadowed function executes.
#[test]
fn n1_shadowed_module_cannot_export() {
    cjs(
        "function actual(){} function configure(module){module.exports={chosen:actual};} configure({});",
        None,
    );
}
// Contract: [N1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n1)
// An ordinary supplied object has no proven host-exports alias. Invoking the
// function writes to that object rather than exporting a host module property.
#[test]
fn n1_shadowed_exports_cannot_export() {
    cjs(
        "function actual(){} function configure(exports){exports.chosen=actual;} configure({});",
        None,
    );
}
