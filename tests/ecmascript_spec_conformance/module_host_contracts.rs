//! Module/host source relationships. Cycles and interoperability retain source
//! identity; these tests do not execute loader, initialization or settlement state.
use super::{flow_support::Native, host_resolution::expect, support::Graph};
use rgctl_graph::schema::NodeType;
fn file_id(native: &Native, file: &str) -> uuid::Uuid {
    native
        .graph
        .nodes
        .iter()
        .find(|n| {
            n.node_type == NodeType::File
                && n.file_path.as_deref() == native.graph.root.join(file).to_str()
        })
        .unwrap()
        .id
}
fn import_attributes(ext: &str) {
    let client = format!("client.{ext}");
    let source = "import data from './data.json' with {type:'json'};function json(){}function type(){}function run(){return data.value;}";
    let (_root, graph) = Graph::project(&[(&client, source), ("data.json", "{\"value\":1}")]);
    let bindings: Vec<_> = graph
        .extractions
        .iter()
        .filter(|e| e.path.ends_with(&client))
        .flat_map(|e| &e.symbols)
        .filter_map(|s| s.import_binding.as_deref())
        .filter(|b| b.local.as_ref() == "data")
        .collect();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].module.as_deref(), Some("./data.json"));
    assert_eq!(bindings[0].imported.as_deref(), Some("default"));
    let imports: Vec<_> = graph
        .extractions
        .iter()
        .filter(|e| e.path.ends_with(&client))
        .flat_map(|e| &e.symbols)
        .filter(|s| {
            s.symbol_type == rgctl_plugin_api::SymbolType::Import
                && s.location.start_line == 1
                && s.location.start_column == 0
        })
        .collect();
    assert_eq!(
        imports.len(),
        1,
        "whole source import has a distinct dependency anchor"
    );
    let location = &imports[0].location;
    assert_eq!(location.end_line, 1);
    assert_eq!(
        &source[location.start_column..location.end_column],
        "import data from './data.json' with {type:'json'};",
        "dependency source anchor preserves the relevant attribute expression"
    );
    graph.source_calls(graph.declaration(&client, "function run"), &[]);
    // This observes source import identity and attribute-name decoy exclusions,
    // not successful JSON loading or structured attribute preservation.
}
// Contract: [M13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m13)
// Layer: source import binding. Attribute text is not an ordinary callable name.
#[test]
fn m13_js_json_attribute_specifier_and_binding() {
    import_attributes("mjs");
}
// Contract: [M13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m13)
#[test]
fn m13_ts_json_attribute_specifier_and_binding() {
    import_attributes("ts");
}
fn module_cycle(ext: &str) {
    let a = format!("a.{ext}");
    let b = format!("b.{ext}");
    let a_source =
        format!("import {{right}} from './{b}';export function left(){{return right();}}");
    let b_source =
        format!("import {{left}} from './{a}';export function right(){{return left();}}");
    let graph = Graph::build(&[(&a, &a_source), (&b, &b_source)]);
    expect(&graph, &a, &[&b]);
    expect(&graph, &b, &[&a]);
    graph.source_calls(
        graph.declaration(&a, "function left"),
        &[graph.declaration(&b, "function right")],
    );
    graph.source_calls(
        graph.declaration(&b, "function right"),
        &[graph.declaration(&a, "function left")],
    );
    let native = Native::from_graph(graph);
    for file in [&a, &b] {
        let module = file_id(&native, file);
        assert!(
            native.icfg.function_cfgs[&module].operands.calls.is_empty(),
            "import/linking does not execute either exported body"
        );
    }
}
// Contract: [M17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m17)
// Contract: [M8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m8)
// Layer: cyclic dependencies + exact source calls + module/native ownership.
#[test]
fn m17_js_cycle_retains_dependencies_and_separate_bodies() {
    module_cycle("js");
}
// Contract: [M17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m17)
// Contract: [M8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m8)
#[test]
fn m17_ts_cycle_retains_dependencies_and_separate_bodies() {
    module_cycle("ts");
}
// Contract: [N5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n5)
// Layer: exact CommonJS cycle dependencies and native export-store identities.
// No assertion about when an export becomes available during the cycle.
#[test]
fn n5_cjs_cycle_export_stores_keep_owning_modules() {
    let (_root, graph) = Graph::project(&[
        (
            "a.cjs",
            "const peer=require('./b.cjs');exports.left=function left(){return peer.right;};",
        ),
        (
            "b.cjs",
            "const peer=require('./a.cjs');exports.right=function right(){return peer.left;};",
        ),
    ]);
    expect(&graph, "a.cjs", &["b.cjs"]);
    expect(&graph, "b.cjs", &["a.cjs"]);
    let native = Native::from_graph(graph);
    for (file, member, marker) in [
        ("a.cjs", "left", "function left"),
        ("b.cjs", "right", "function right"),
    ] {
        let owner = file_id(&native, file);
        let facts = &native.icfg.function_cfgs[&owner].operands;
        let writes: Vec<_> = facts
            .field_writes
            .iter()
            .filter(|w| facts.operand_name(w.member) == Some(member))
            .collect();
        assert_eq!(writes.len(), 1);
        let receiver = facts.expressions[writes[0].receiver.0 as usize]
            .span
            .unwrap();
        assert_eq!(
            &native.graph.source(file)[receiver.start as usize..receiver.end as usize],
            "exports"
        );
        let callee = native.function(file, marker);
        assert!(
            native
                .environment
                .callables
                .iter()
                .any(|c| c.value.function == owner
                    && c.value.expression == writes[0].value
                    && c.callee == callee),
            "export store joins its actual source function value"
        );
        assert_eq!(
            facts.calls.len(),
            1,
            "module has only its written require, not the exported body"
        );
        native
            .graph
            .source_calls(native.graph.declaration(file, marker), &[]);
    }
}
fn cjs_interop(style: &str) {
    let client = match style {
        "named" => {
            "import {chosen} from './provider.cjs';function actual(){return 2;}function run(){return chosen();}"
        }
        "default" => {
            "import dependency from './provider.cjs';function actual(){return 2;}function run(){return dependency.chosen();}"
        }
        "namespace" => {
            "import * as dependency from './provider.cjs';function actual(){return 2;}function run(){return dependency.default.chosen();}"
        }
        _ => unreachable!(),
    };
    let (_root, graph) = Graph::project(&[
        (
            "provider.cjs",
            "function actual(){return 1;}exports.chosen=actual;",
        ),
        ("client.mjs", client),
        (
            "other.cjs",
            "function actual(){return 3;}exports.chosen=actual;",
        ),
    ]);
    expect(&graph, "client.mjs", &["provider.cjs"]);
    graph.source_calls(
        graph.declaration("client.mjs", "function run"),
        &[graph.declaration("provider.cjs", "function actual")],
    );
}
// Contract: [N9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n9)
// Layer: Node22.9 static CJS-export interoperability; not named-export liveness.
#[test]
fn n9_cjs_detected_named_export_source_target() {
    cjs_interop("named");
}
// Contract: [N9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n9)
#[test]
fn n9_cjs_default_export_object_member_target() {
    cjs_interop("default");
}
// Contract: [N9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n9)
#[test]
fn n9_cjs_namespace_default_object_member_target() {
    cjs_interop("namespace");
}
// Contract: [TS10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts10)
// Layer: compiler-source lookup under TS5.9 bundler assumptions. The written
// alias remains in source facts; this does not claim Node resolves that alias.
#[test]
fn ts10_paths_source_lookup_excludes_package_decoy() {
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","moduleResolution":"Bundler","baseUrl":".","paths":{"@app/provider":["src/provider.ts"]}}}"#,
        ),
        (
            "client.ts",
            "import {chosen} from '@app/provider';function run(){return chosen();}",
        ),
        ("src/provider.ts", "export function chosen(){return 1;}"),
        (
            "node_modules/@app/provider/package.json",
            r#"{"name":"@app/provider","types":"index.ts"}"#,
        ),
        (
            "node_modules/@app/provider/index.ts",
            "export function chosen(){return 2;}",
        ),
    ]);
    let bindings: Vec<_> = graph
        .extractions
        .iter()
        .filter(|e| e.path.ends_with("client.ts"))
        .flat_map(|e| &e.symbols)
        .filter_map(|s| s.import_binding.as_deref())
        .filter(|b| b.local.as_ref() == "chosen")
        .collect();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].module.as_deref(), Some("@app/provider"));
    expect(&graph, "client.ts", &["src/provider.ts"]);
    graph.source_calls(
        graph.declaration("client.ts", "function run"),
        &[graph.declaration("src/provider.ts", "function chosen")],
    );
}
