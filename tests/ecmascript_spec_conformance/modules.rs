//! Structural module dependencies, with M9 evaluated separately through the
//! procedural/interprocedural layer. Base Calls need not encode temporal state.
//! M9 uses possible-origin dependencies; precise after-write targets are separate.
use super::support::Graph;

fn live_binding(ext: &str, default_expression: bool) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let export = if default_expression {
        "export default selected;"
    } else {
        "export {selected as default};"
    };
    let source = format!(
        "function first(){{}} function second(){{}} let selected=first; {export} export function change(){{selected=second;}}"
    );
    let consumer = format!(
        "import chosen,{{change}} from './{provider}'; function run(){{change();chosen();}}"
    );
    let graph = Graph::build(&[(&provider, &source), (&client, &consumer)]);
    // Base evidence establishes the source import/declaration identities.
    // The state-sensitive invocation below is an interprocedural query result.
    let bindings: Vec<_> = graph
        .extractions
        .iter()
        .filter(|e| e.path.ends_with(&client))
        .flat_map(|e| e.symbols.iter())
        .filter_map(|s| s.import_binding.as_deref())
        .filter(|b| b.local.as_ref() == "chosen")
        .collect();
    assert_eq!(bindings.len(), 1);
    assert_eq!(
        bindings[0].module.as_deref(),
        Some(format!("./{provider}").as_str())
    );
    assert_eq!(bindings[0].imported.as_deref(), Some("default"));
    let native = super::flow_support::Native::from_graph(graph);
    let module = native
        .graph
        .nodes
        .iter()
        .find(|node| {
            node.node_type == rgctl_graph::schema::NodeType::File
                && node.file_path.as_deref() == native.graph.root.join(&provider).to_str()
        })
        .unwrap()
        .id;
    let change = native.function(&provider, "function change");
    let caller = native.function(&client, "function run");
    let initial = native.expression(module, "first");
    let write = native.expression(change, "second");
    let read = native.expression(caller, "chosen");
    let result = native.origins(&[initial, write]);
    if default_expression {
        super::flow_support::Native::assert_origins(&result, read, &[initial]);
    } else {
        let observed = result.labeled_origins(read);
        let permitted = std::collections::BTreeSet::from([
            (initial.function, initial.expression.0),
            (write.function, write.expression.0),
        ]);
        assert!(
            observed.contains(&(write.function, write.expression.0)),
            "a live import preserves the writer dependency; diagnostics={:?}",
            result.diagnostics
        );
        assert!(
            observed.is_subset(&permitted),
            "no unrelated producer reaches this import cell"
        );
    }
    // This merged possible-origin API need not exclude the initial store after
    // change(). Exact per-invocation temporal refinement is a separate open
    // interprocedural obligation, not a base-graph or merged-query assertion.
}
// Contract: [M9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m9)
// Layer: base import identity + PDG/interprocedural imported-cell dependencies.
// A default expression captures its value; exporting the binding observes updates.
#[test]
fn m9_js_default_expression_snapshot() {
    live_binding("js", true);
}
#[test]
fn m9_ts_default_expression_snapshot() {
    live_binding("ts", true);
}
#[test]
fn m9_js_default_live_binding() {
    live_binding("js", false);
}
#[test]
fn m9_ts_default_live_binding() {
    live_binding("ts", false);
}

fn namespace_reexport(ext: &str) {
    let provider = format!("provider.{ext}");
    let barrel = format!("barrel.{ext}");
    let client = format!("client.{ext}");
    let export = format!("export * as api from './{provider}';");
    let consumer = format!("import {{api}} from './{barrel}'; function run(){{api.chosen();}}");
    let graph = Graph::build(&[
        (&provider, "export function chosen(){} function hidden(){}"),
        (&barrel, &export),
        (&client, &consumer),
        ("decoy.js", "export function chosen(){}"),
    ]);
    graph.source_calls(
        graph.declaration(&client, "function run"),
        &[graph.declaration(&provider, "function chosen")],
    );
}
// Contract: [M14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m14)
// Exported namespace retains member selection, excluding a same-spelled other module.
#[test]
fn m14_js_namespace_reexport() {
    namespace_reexport("js");
}
#[test]
fn m14_ts_namespace_reexport() {
    namespace_reexport("ts");
}

fn side_effect_import(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let source = format!("import './{provider}'; function run(){{return 0;}}");
    let graph = Graph::build(&[
        (&provider, "export function chosen(){}"),
        (&client, &source),
        (&format!("other/{provider}"), "export function chosen(){}"),
    ]);
    graph.source_calls(graph.declaration(&client, "function run"), &[]);
    use rgctl_graph::schema::{EdgeType, NodeType};
    use std::collections::BTreeSet;
    let client_path = format!("/ecma-spec/{client}");
    let is_dependency_node = |node: &rgctl_graph::schema::Node| {
        matches!(
            node.node_type,
            NodeType::File | NodeType::Module | NodeType::Import
        )
    };
    let mut pending: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| {
            is_dependency_node(node) && node.file_path.as_deref() == Some(client_path.as_str())
        })
        .map(|node| node.id)
        .collect();
    let mut seen = BTreeSet::new();
    let mut destinations = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = graph.nodes.iter().find(|node| node.id == id).unwrap();
        if matches!(node.node_type, NodeType::File | NodeType::Module)
            && let Some(path) = node
                .file_path
                .as_deref()
                .filter(|path| *path != client_path && path.starts_with("/ecma-spec/"))
        {
            destinations.insert(path.to_owned());
        }
        for edge in graph.edges.iter().filter(|edge| {
            edge.from == id && matches!(edge.edge_type, EdgeType::Uses | EdgeType::DependsOn)
        }) {
            if graph
                .nodes
                .iter()
                .any(|node| node.id == edge.to && is_dependency_node(node))
            {
                pending.push(edge.to);
            }
        }
    }
    assert_eq!(
        destinations,
        BTreeSet::from([format!("/ecma-spec/{provider}")]),
        "exact file/module dependency, without requiring one owner shape; {:#?}",
        graph.edges
    );
}
// Contract: [M10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m10)
// Dependency presence plus no invented call from the importing function to exports.
#[test]
fn m10_js_side_effect_import() {
    side_effect_import("js");
}
#[test]
fn m10_ts_side_effect_import() {
    side_effect_import("ts");
}
