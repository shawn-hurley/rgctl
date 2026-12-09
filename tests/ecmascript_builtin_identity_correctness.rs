//! Source-derived summaries consume typed builtin identities, not display strings.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/flow_support.rs"]
mod flow_support;
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use flow_support::Native;
use std::collections::BTreeSet;

fn rename_builtin(native: &mut Native, name: &str) {
    let id = native.graph.standard(name).id;
    let index = native.icfg.call_graph.id_to_index[&id] as usize;
    native.icfg.call_graph.names[index] = "display renamed".into();
    native.icfg.call_graph.file_paths[index] = "/display/renamed".into();
}
fn mapped_result(ext: &str) {
    let file = format!("case.{ext}");
    let mut native = Native::build(
        ext,
        "function original(){}function chosen(){}function mapper(value){return chosen;}function run(){const result=[original].map(mapper);return result[0]();}",
    );
    let run = native.function(&file, "function run");
    let chosen = native.function(&file, "function chosen");
    let mapper = native.function(&file, "function mapper");
    rename_builtin(&mut native, "Array.prototype.map");
    let result = native.origins(&[]);
    assert_eq!(
        native.refined_calls(&result, run, Some("result[0]()")),
        BTreeSet::from([chosen])
    );
    assert!(
        result
            .invocation_transfers
            .iter()
            .any(|record| record.target.call.caller == run && record.target.callee == mapper),
        "actual map callback binding evidence survives display changes"
    );
}
fn reflect_argument(ext: &str) {
    let file = format!("case.{ext}");
    let mut native = Native::build(
        ext,
        "function chosen(){}function selected(value){return value();}function run(){return Reflect.apply(selected,null,[chosen]);}",
    );
    let selected = native.function(&file, "function selected");
    let chosen = native.function(&file, "function chosen");
    rename_builtin(&mut native, "Reflect.apply");
    let result = native.origins(&[]);
    assert_eq!(
        native.refined_calls(&result, selected, Some("value()")),
        BTreeSet::from([chosen]),
        "adapter actual/formal flow survives display changes"
    );
}
fn ordinary_function(ext: &str) {
    let file = format!("case.{ext}");
    let mut native = Native::build(
        ext,
        "function chosen(){}function ordinary(value){return value;}function run(){const held=ordinary(chosen);return held();}",
    );
    let ordinary = native.function(&file, "function ordinary");
    let run = native.function(&file, "function run");
    let chosen = native.function(&file, "function chosen");
    let index = native.icfg.call_graph.id_to_index[&ordinary] as usize;
    native.icfg.call_graph.names[index] = "Array.prototype.map".into();
    native.icfg.call_graph.file_paths[index] = "<ecmascript:2025>".into();
    let result = native.origins(&[]);
    assert_eq!(
        native.refined_calls(&result, run, Some("held()")),
        BTreeSet::from([chosen]),
        "ordinary source identity is not promoted by display/profile spelling"
    );
}

// Contract [I27](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27), [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1).
#[test]
fn i27_i1_js_map_summary_uses_identity_after_display_change() {
    mapped_result("js");
}
#[test]
fn i27_i1_ts_map_summary_uses_identity_after_display_change() {
    mapped_result("ts");
}
// Contract [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17), [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1).
#[test]
fn c17_i1_js_reflect_apply_uses_identity_after_display_change() {
    reflect_argument("js");
}
#[test]
fn c17_i1_ts_reflect_apply_uses_identity_after_display_change() {
    reflect_argument("ts");
}
// Contract [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [C1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c1).
#[test]
fn i1_c1_js_source_function_is_not_builtin_by_display_spelling() {
    ordinary_function("js");
}
#[test]
fn i1_c1_ts_source_function_is_not_builtin_by_display_spelling() {
    ordinary_function("ts");
}
