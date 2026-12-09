//! ResolveExport partitions distinguish binding identity from path/spelling.
use super::{host_resolution::expect, support::Graph};
fn stars(ext: &str, mode: &str) {
    let left = format!("left.{ext}");
    let right = format!("right.{ext}");
    let common = format!("common.{ext}");
    let barrel = format!("barrel.{ext}");
    let client = format!("client.{ext}");
    let (left_source, right_source) = if mode == "diamond" {
        (
            format!("export {{chosen}} from './{common}';"),
            format!("export {{chosen}} from './{common}';"),
        )
    } else {
        (
            "export function chosen(){return 1;}".into(),
            "export function chosen(){return 2;}".into(),
        )
    };
    let explicit = if mode == "explicit" {
        format!("export {{chosen}} from './{left}';")
    } else {
        String::new()
    };
    let exports = format!("export * from './{left}';export * from './{right}';{explicit}");
    let consumer =
        format!("import {{chosen}} from './{barrel}';function run(){{return chosen();}}");
    let graph = Graph::build(&[
        (&left, &left_source),
        (&right, &right_source),
        (&common, "export function chosen(){return 3;}"),
        (&barrel, &exports),
        (&client, &consumer),
        ("decoy.js", "export function chosen(){return 4;}"),
    ]);
    expect(&graph, &barrel, &[&left, &right]);
    let wanted = match mode {
        "ambiguous" => vec![],
        "explicit" => vec![graph.declaration(&left, "function chosen")],
        "diamond" => vec![graph.declaration(&common, "function chosen")],
        _ => unreachable!(),
    };
    graph.source_calls(graph.declaration(&client, "function run"), &wanted);
    // The ambiguous fixture has a linking error, not a proven noncallable value.
    // It must not arbitrarily choose one of the conflicting source exports.
}
fn reexport_chain(ext: &str, default: bool) {
    let provider = format!("provider.{ext}");
    let first = format!("first.{ext}");
    let second = format!("second.{ext}");
    let client = format!("client.{ext}");
    let export = if default {
        "export {actual as default};"
    } else {
        "export {actual as original};"
    };
    let provider_source = format!("function actual(){{}}function hidden(){{}}{export}");
    let first_source = format!(
        "export {{{} as intermediate}} from './{provider}';",
        if default { "default" } else { "original" }
    );
    let second_source = format!("export {{intermediate as publicName}} from './{first}';");
    let client_source = format!(
        "import {{publicName as local}} from './{second}';function actual(){{}}function run(){{local();}}"
    );
    let graph = Graph::build(&[
        (&provider, &provider_source),
        (&first, &first_source),
        (&second, &second_source),
        (&client, &client_source),
        ("other.js", "export function actual(){}"),
    ]);
    graph.calls(
        graph.declaration(&client, "function run"),
        &[graph.declaration(&provider, "function actual")],
    );
}

// Contract: [M6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m6)
#[test]
fn m6_js_ambiguous_star_binding_identity() {
    stars("js", "ambiguous");
}

// Contract: [M6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m6)
#[test]
fn m6_js_explicit_star_binding_identity() {
    stars("js", "explicit");
}

// Contract: [M6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m6)
#[test]
fn m6_js_diamond_star_binding_identity() {
    stars("js", "diamond");
}

// Contract: [M5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m5)
#[test]
fn m5_js_named_aliased_reexport_chain() {
    reexport_chain("js", false);
}

// Contract: [M5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m5)
#[test]
fn m5_js_default_aliased_reexport_chain() {
    reexport_chain("js", true);
}

// Contract: [M6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m6)
#[test]
fn m6_ts_ambiguous_star_binding_identity() {
    stars("ts", "ambiguous");
}

// Contract: [M6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m6)
#[test]
fn m6_ts_explicit_star_binding_identity() {
    stars("ts", "explicit");
}

// Contract: [M6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m6)
#[test]
fn m6_ts_diamond_star_binding_identity() {
    stars("ts", "diamond");
}

// Contract: [M5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m5)
#[test]
fn m5_ts_named_aliased_reexport_chain() {
    reexport_chain("ts", false);
}

// Contract: [M5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m5)
#[test]
fn m5_ts_default_aliased_reexport_chain() {
    reexport_chain("ts", true);
}

fn namespace_private(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let source =
        format!("import * as namespace from './{provider}';function run(){{namespace.hidden();}}");
    let graph = Graph::build(&[
        (&provider, "function hidden(){}export function visible(){}"),
        (&client, &source),
    ]);
    graph.source_calls(graph.declaration(&client, "function run"), &[]);
}

// Contract: [M7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m7)
#[test]
fn m7_js_namespace_does_not_expose_private_binding() {
    namespace_private("js");
}

// Contract: [M7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m7)
#[test]
fn m7_ts_namespace_does_not_expose_private_binding() {
    namespace_private("ts");
}

fn dynamic_namespace(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let source = format!(
        "async function run(){{const namespace=await import('./{provider}');return namespace.chosen();}}"
    );
    let native = super::flow_support::Native::from_graph(Graph::build(&[
        (&provider, "export function chosen(){}"),
        (&client, &source),
        ("decoy.js", "export function chosen(){}"),
    ]));
    let run = native.function(&client, "function run");
    let query = native.origins(&[]);
    let chosen = native.function(&provider, "function chosen");
    assert_eq!(
        native.refined_calls(&query, run, Some("namespace.chosen()")),
        std::collections::BTreeSet::from([chosen]),
        "awaited dynamic import retains the actual source namespace member"
    );
}

// Contract: [M11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m11)
#[test]
fn m11_js_awaited_dynamic_import_namespace_source_target() {
    dynamic_namespace("js");
}

// Contract: [M11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m11)
#[test]
fn m11_ts_awaited_dynamic_import_namespace_source_target() {
    dynamic_namespace("ts");
}
