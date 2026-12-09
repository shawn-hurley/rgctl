//! Physical Node22.9 host capability, mode and condition-selection partitions.
use super::{host_resolution::expect, support::Graph};
fn ordered_conditions(default_first: bool) {
    let exports = if default_first {
        r#"{"default":"./fallback.js","import":"./preferred.js"}"#
    } else {
        r#"{"import":"./preferred.js","default":"./fallback.js"}"#
    };
    let package = format!(r#"{{"name":"pkg","type":"module","exports":{exports}}}"#);
    let (_root, graph) = Graph::project(&[
        (
            "client.mjs",
            "import chosen from 'pkg';function run(){chosen();}",
        ),
        ("node_modules/pkg/package.json", &package),
        (
            "node_modules/pkg/fallback.js",
            "export default function fallback(){}",
        ),
        (
            "node_modules/pkg/preferred.js",
            "export default function preferred(){}",
        ),
    ]);
    let (file, marker) = if default_first {
        ("node_modules/pkg/fallback.js", "function fallback")
    } else {
        ("node_modules/pkg/preferred.js", "function preferred")
    };
    expect(&graph, "client.mjs", &[file]);
    graph.source_calls(
        graph.declaration("client.mjs", "function run"),
        &[graph.declaration(file, marker)],
    );
}
// Contract: [N7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n7)
#[test]
fn n7_active_export_conditions_preserve_default_first_order() {
    ordered_conditions(true);
}
// Contract: [N7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n7)
#[test]
fn n7_active_export_conditions_preserve_import_first_order() {
    ordered_conditions(false);
}
// Contract: [N7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n7)
#[test]
fn n7_package_import_alias_selects_local_source() {
    let (_root, graph) = Graph::project(&[
        (
            "package.json",
            r##"{"type":"module","imports":{"#selected":"./provider.js"}}"##,
        ),
        (
            "client.mjs",
            "import chosen from '#selected';function run(){chosen();}",
        ),
        ("provider.js", "export default function actual(){}"),
        ("other/provider.js", "export default function actual(){}"),
    ]);
    expect(&graph, "client.mjs", &["provider.js"]);
    graph.source_calls(
        graph.declaration("client.mjs", "function run"),
        &[graph.declaration("provider.js", "function actual")],
    );
}
fn js_package_mode(module: bool) {
    let package = if module {
        r#"{"type":"module"}"#
    } else {
        r#"{"type":"commonjs"}"#
    };
    let (_root, graph) = Graph::project(&[
        ("package.json", package),
        ("provider.js", "function actual(){}module.exports=actual;"),
        (
            "client.mjs",
            "import chosen from './provider.js';function run(){chosen();}",
        ),
    ]);
    let expected = if module {
        vec![]
    } else {
        vec![graph.declaration("provider.js", "function actual")]
    };
    graph.source_calls(graph.declaration("client.mjs", "function run"), &expected);
    // Under ESM the free module variable supplies no host module.exports contract;
    // the invalid default import is not evidence for an arbitrary source target.
}
// Contract: [N8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n8)
#[test]
fn n8_package_module_js_has_no_commonjs_export_capability() {
    js_package_mode(true);
}
// Contract: [N8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n8)
#[test]
fn n8_package_commonjs_js_preserves_module_export_target() {
    js_package_mode(false);
}
// Contract: [N10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n10)
#[test]
fn n10_create_require_proven_host_loader_source_target() {
    let (_root, graph) = Graph::project(&[
        (
            "client.mjs",
            "import {createRequire} from 'node:module';const loader=createRequire(import.meta.url);const chosen=loader('./provider.cjs');function run(){chosen();}",
        ),
        ("provider.cjs", "module.exports=function actual(){};"),
        ("decoy.cjs", "module.exports=function actual(){};"),
    ]);
    expect(&graph, "client.mjs", &["provider.cjs"]);
    graph.source_calls(
        graph.declaration("client.mjs", "function run"),
        &[graph.declaration("provider.cjs", "function actual")],
    );
}
// Contract: [N1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n1)
#[test]
fn n1_shadowed_require_is_ordinary_source_call() {
    let (_root, graph) = Graph::project(&[
        (
            "client.cjs",
            "function require(name){return 1;}function run(){return require('./provider.cjs');}",
        ),
        ("provider.cjs", "module.exports=function chosen(){};"),
    ]);
    expect(&graph, "client.cjs", &[]);
    graph.calls(
        graph.declaration("client.cjs", "function run"),
        &[graph.declaration("client.cjs", "function require")],
    );
}
// Contract: [N2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n2)
#[test]
fn n2_nonliteral_require_has_no_guessed_source_target() {
    let (_root, graph) = Graph::project(&[
        (
            "client.cjs",
            "function run(provider){const chosen=require(provider);return chosen();}",
        ),
        ("provider.cjs", "module.exports=function chosen(){};"),
    ]);
    expect(&graph, "client.cjs", &[]);
    graph.source_calls(graph.declaration("client.cjs", "function run"), &[]);
}
// Contract: [N3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n3)
// Contract: [N2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n2)
#[test]
fn n3_module_exports_replacement_supports_destructured_require() {
    let (_root, graph) = Graph::project(&[
        (
            "client.cjs",
            "const {chosen:local}=require('./provider.cjs');function run(){local();}",
        ),
        (
            "provider.cjs",
            "function actual(){}module.exports={chosen:actual};",
        ),
        (
            "decoy.cjs",
            "function actual(){}module.exports={chosen:actual};",
        ),
    ]);
    graph.source_calls(
        graph.declaration("client.cjs", "function run"),
        &[graph.declaration("provider.cjs", "function actual")],
    );
}
