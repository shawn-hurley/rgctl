//! Base topology + effective Node 22.9 host mode, using physical package fixtures.
//! These tests assert module selection, not mutable export values or execution order.
use super::support::Graph;
use rgctl_graph::schema::{EdgeType, NodeType};
use std::collections::BTreeSet;
pub(super) fn dependencies(graph: &Graph, client: &str) -> BTreeSet<String> {
    let path = graph.root.join(client);
    let path = path.to_str().unwrap();
    let ids: BTreeSet<_> = graph
        .nodes
        .iter()
        .filter(|n| {
            n.file_path.as_deref() == Some(path)
                && matches!(
                    n.node_type,
                    NodeType::File | NodeType::Module | NodeType::Import
                )
        })
        .map(|n| n.id)
        .collect();
    graph
        .edges
        .iter()
        .filter(|e| {
            ids.contains(&e.from) && matches!(e.edge_type, EdgeType::Uses | EdgeType::DependsOn)
        })
        .filter_map(|e| graph.nodes.iter().find(|n| n.id == e.to))
        .filter_map(|n| n.file_path.as_deref())
        .filter_map(|path| std::path::Path::new(path).strip_prefix(&graph.root).ok())
        .filter(|path| path.to_str() != Some(client))
        .map(|path| path.to_string_lossy().to_string())
        .collect()
}
pub(super) fn expect(graph: &Graph, client: &str, files: &[&str]) {
    assert_eq!(
        dependencies(graph, client),
        files.iter().map(|s| s.to_string()).collect(),
        "exact source-module dependency under the fixture's host profile"
    );
}
// Contract: [N4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n4)
// CommonJS extension fallback selects provider.js, excluding the same basename elsewhere.
#[test]
fn n4_cjs_extension_fallback() {
    let (_root, graph) = Graph::project(&[
        ("package.json", "{\"type\":\"commonjs\"}"),
        ("client.cjs", "const chosen=require('./provider');"),
        ("provider.js", "module.exports=function actual(){};"),
        ("other/provider.js", "module.exports=function decoy(){};"),
    ]);
    expect(&graph, "client.cjs", &["provider.js"]);
}
// Contract: [N4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n4)
// Directory fallback and package main use different declared resolution steps.
#[test]
fn n4_cjs_directory_index() {
    let (_root, graph) = Graph::project(&[
        ("client.cjs", "const chosen=require('./pkg');"),
        ("pkg/index.js", "module.exports=function actual(){};"),
        ("other/index.js", "module.exports=function decoy(){};"),
    ]);
    expect(&graph, "client.cjs", &["pkg/index.js"]);
}
#[test]
fn n4_cjs_package_main_precedes_index() {
    let (_root, graph) = Graph::project(&[
        ("client.cjs", "const chosen=require('./pkg');"),
        ("pkg/package.json", "{\"main\":\"entry.js\"}"),
        ("pkg/entry.js", "module.exports=function actual(){};"),
        ("pkg/index.js", "module.exports=function decoy(){};"),
    ]);
    expect(&graph, "client.cjs", &["pkg/entry.js"]);
}
// Contract: [N6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n6)
// Native ESM does not borrow CommonJS extension/index fallback.
#[test]
fn n6_esm_requires_explicit_extension() {
    let (_root, graph) = Graph::project(&[
        ("package.json", "{\"type\":\"module\"}"),
        ("client.mjs", "import chosen from './provider';"),
        ("provider.js", "export default function actual(){}"),
    ]);
    expect(&graph, "client.mjs", &[]);
}
#[test]
fn n6_esm_explicit_extension_dependency() {
    let (_root, graph) = Graph::project(&[
        ("package.json", "{\"type\":\"module\"}"),
        ("client.mjs", "import chosen from './provider.js';"),
        ("provider.js", "export default function actual(){}"),
        ("other/provider.js", "export default function decoy(){}"),
    ]);
    expect(&graph, "client.mjs", &["provider.js"]);
}
// Contract: [N6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n6)
// node:fs retains host identity and cannot resolve to a local fs.js decoy.
#[test]
fn n6_node_builtin_not_local_file() {
    let (_root, graph) = Graph::project(&[
        ("client.mjs", "import * as fs from 'node:fs';"),
        ("fs.js", "export function readFile(){}"),
    ]);
    expect(&graph, "client.mjs", &[]);
    let bindings: Vec<_> = graph
        .extractions
        .iter()
        .filter(|e| e.path.ends_with("client.mjs"))
        .flat_map(|e| e.symbols.iter())
        .filter_map(|s| s.import_binding.as_deref())
        .collect();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].module.as_deref(), Some("node:fs"));
}
fn conditional_package(cjs: bool) {
    let client = if cjs { "client.cjs" } else { "client.mjs" };
    let source = if cjs {
        "const chosen=require('pkg');"
    } else {
        "import chosen from 'pkg';"
    };
    let (_root, graph) = Graph::project(&[
        (client, source),
        (
            "node_modules/pkg/package.json",
            "{\"name\":\"pkg\",\"type\":\"module\",\"exports\":{\".\":{\"import\":\"./esm.js\",\"require\":\"./common.cjs\"}}}",
        ),
        ("node_modules/pkg/esm.js", "export default function esm(){}"),
        (
            "node_modules/pkg/common.cjs",
            "module.exports=function common(){};",
        ),
    ]);
    expect(
        &graph,
        client,
        &[if cjs {
            "node_modules/pkg/common.cjs"
        } else {
            "node_modules/pkg/esm.js"
        }],
    );
}
// Contract: [N7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n7)
// Active import versus require condition selects one exact package target.
#[test]
fn n7_package_import_condition() {
    conditional_package(false);
}
#[test]
fn n7_package_require_condition() {
    conditional_package(true);
}
#[test]
fn n7_package_hidden_subpath() {
    let (_root, graph) = Graph::project(&[
        ("client.mjs", "import chosen from 'pkg/hidden.js';"),
        (
            "node_modules/pkg/package.json",
            "{\"name\":\"pkg\",\"type\":\"module\",\"exports\":{\".\":\"./index.js\"}}",
        ),
        (
            "node_modules/pkg/index.js",
            "export default function publicValue(){}",
        ),
        (
            "node_modules/pkg/hidden.js",
            "export default function hidden(){}",
        ),
    ]);
    expect(&graph, "client.mjs", &[]);
}
// Contract: [N8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n8)
// Contract: [N10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n10)
// The identical .js text acquires host require only in the CommonJS package.
fn package_mode(module: bool) {
    let config = if module {
        "{\"type\":\"module\"}"
    } else {
        "{\"type\":\"commonjs\"}"
    };
    let (_root, graph) = Graph::project(&[
        ("package.json", config),
        ("client.js", "const chosen=require('./provider.cjs');"),
        ("provider.cjs", "module.exports=function actual(){};"),
    ]);
    expect(
        &graph,
        "client.js",
        if module { &[] } else { &["provider.cjs"] },
    );
}
#[test]
fn n8_package_commonjs_mode() {
    package_mode(false);
}
#[test]
fn n10_native_esm_has_no_host_require() {
    package_mode(true);
}
// Contract: [L2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2)
// The module specifier's decoded StringValue selects the physical provider file.
#[test]
fn l2_escaped_module_specifier() {
    let (_root, graph) = Graph::project(&[
        ("package.json", "{\"type\":\"module\"}"),
        ("client.mjs", "import chosen from './pro\\u0076ider.js';"),
        ("provider.js", "export default function actual(){}"),
    ]);
    expect(&graph, "client.mjs", &["provider.js"]);
}
