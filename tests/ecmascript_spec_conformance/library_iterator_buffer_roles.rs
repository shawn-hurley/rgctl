//! Iterator key/value, backing-buffer and opaque computed-result strategies.
use super::flow_support::{Native, flow_case};
use rgctl_graph::schema::NodeType;
fn module(native: &Native, file: &str) -> uuid::Uuid {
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
fn opaque_result(ext: &str, api: &str) {
    let source = format!(
        "function sourceValue(){{}}function run(){{const result={api}(sourceValue);return result;}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let source_fn = native.function(&file, "function sourceValue");
    let standard = native.graph.standard(api);
    native.graph.source_calls(standard, &[]);
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let value = rgctl_analysis::call_bindings::ValueRef {
        function: run,
        expression: facts.calls[0].result,
    };
    let arg = native.expression(run, "sourceValue");
    let query = native.origins(&[value, arg]);
    let returned = native.expression(run, "result");
    Native::assert_origins(&query, returned, &[value]);
    let origins = query.origins(returned);
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == source_fn && origins.contains(&c.origin)),
        "ignored source argument is not a callback or result alias"
    );
}
fn map_iterator_roles(ext: &str, method: &str) {
    let source = format!(
        "function key(){{}}function value(){{}}const map=new Map([[key,value]]);function run(){{const held=map.{method}().next().value;return held;}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let owner = module(&native, &file);
    let run = native.function(&file, "function run");
    let key = native.expression(owner, "key");
    let value = native.expression(owner, "value");
    let query = native.origins(&[key, value]);
    let held = native.expression(run, "held");
    Native::assert_origin_bounds(
        &query,
        held,
        &[if method == "keys" { key } else { value }],
        &[key, value],
    );
    // Constructor-entry projections may be conservatively merged by this API.
    // Required key/value contribution is observed; exact slot exclusion is not certified.
    native.graph.standard(&format!("Map.prototype.{method}"));
}
fn buffer_alias(ext: &str, kind: &str) {
    let construct = match kind {
        "dataview" => "new DataView(buffer)",
        "typed" => "new Uint8Array(buffer)",
        "subarray" => "new Uint8Array(buffer)",
        _ => unreachable!(),
    };
    let selection = if kind == "subarray" {
        "view.subarray().buffer"
    } else {
        "view.buffer"
    };
    let source = format!(
        "function run(){{const buffer=new ArrayBuffer(8);const view={construct};const held={selection};return held;}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let buffer = native.expression(run, "new ArrayBuffer(8)");
    let view = native.expression(run, construct);
    let query = native.origins(&[buffer, view]);
    Native::assert_origins(&query, native.expression(run, "held"), &[buffer]);
    // This is source backing-value aliasing, without bytes, detachment or region state.
}
fn numeric_keys_not_element_alias(ext: &str) {
    let source = "function chosen(){}function run(){const result=[chosen].keys().next().value;return result;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let chosen = native.function(&file, "function chosen");
    let reference = native.expression(run, "chosen");
    let query = native.origins(&[reference]);
    let result = native.expression(run, "result");
    assert!(
        !query
            .labeled_origins(result)
            .contains(&(reference.function, reference.expression.0))
    );
    let origins = query.origins(result);
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == chosen && origins.contains(&c.origin)),
        "array index result cannot inherit the actual stored function"
    );
    native.graph.standard("Array.prototype.keys");
    // A known source-function exclusion is not universal noncallability proof.
}
fn typed_tag_wrong_receiver(ext: &str) {
    let source = "const getter=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array.prototype),Symbol.toStringTag).get;function unused(){return 1;}function run(){const plain={plain:1};const extra={valueOf:unused};const result=getter.call(plain,extra);return result;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let plain = native.expression(run, "{plain:1}");
    let extra = native.expression(run, "{valueOf:unused}");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let value = rgctl_analysis::call_bindings::ValueRef {
        function: run,
        expression: facts.calls[0].result,
    };
    let query = native.origins(&[plain, extra, value]);
    Native::assert_origins(&query, native.expression(run, "result"), &[value]);
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function run"), &[]);
    // A brand read cannot turn an ordinary object or ignored extra arg into a
    // proven typed-array instance/result; concrete generated undefined stays qualified.
}

// Contract: [I35](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35)
flow_case!(
    i35_js_array_constructor_stores_callable_argument,
    i35_ts_array_constructor_stores_callable_argument,
    "function chosen(){}function run(){const array=new Array(chosen);return array[0]();}",
    &[("function run", "array[0]()", &["function chosen"])]
);

// Contract: [I35](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35)
flow_case!(
    i35_js_array_of_stores_callable_argument,
    i35_ts_array_of_stores_callable_argument,
    "function chosen(){}function run(){const array=Array.of(chosen);return array[0]();}",
    &[("function run", "array[0]()", &["function chosen"])]
);

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
flow_case!(
    i39_js_array_entry_value_member,
    i39_ts_array_entry_value_member,
    "function chosen(){}function run(){const pair=[chosen].entries().next().value;return pair[1]();}",
    &[("function run", "pair[1]()", &["function chosen"])]
);

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
flow_case!(
    i39_js_set_entry_first_value,
    i39_ts_set_entry_first_value,
    "function chosen(){}const source=new Set([chosen]);function run(){const pair=source.entries().next().value;return pair[0]();}",
    &[("function run", "pair[0]()", &["function chosen"])]
);

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
flow_case!(
    i39_js_set_entry_second_same_value,
    i39_ts_set_entry_second_same_value,
    "function chosen(){}const source=new Set([chosen]);function run(){const pair=source.entries().next().value;return pair[1]();}",
    &[("function run", "pair[1]()", &["function chosen"])]
);

// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
// Opaque host numeric output: actual call/result dependency, no ignored-argument alias.
#[test]
fn i18_js_random_ignored_arg_and_opaque_result_roles() {
    opaque_result("js", "Math.random");
}

// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Opaque host numeric output: actual call/result dependency, no ignored-argument alias.
#[test]
fn i4_js_now_ignored_arg_and_opaque_result_roles() {
    opaque_result("js", "Date.now");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
#[test]
fn i39_js_map_keys_required_source_role_with_merged_bounds() {
    map_iterator_roles("js", "keys");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
#[test]
fn i39_js_map_values_required_source_role_with_merged_bounds() {
    map_iterator_roles("js", "values");
}

// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
#[test]
fn i48_js_dataview_buffer_preserves_original_backing_value() {
    buffer_alias("js", "dataview");
}

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
#[test]
fn i40_js_typed_buffer_preserves_original_backing_value() {
    buffer_alias("js", "typed");
}

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
#[test]
fn i40_js_subarray_buffer_preserves_original_backing_value() {
    buffer_alias("js", "subarray");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
#[test]
fn i39_js_array_keys_not_stored_callable_alias() {
    numeric_keys_not_element_alias("js");
}

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
#[test]
fn i40_js_tag_getter_wrong_receiver_not_object_alias() {
    typed_tag_wrong_receiver("js");
}

// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
// Opaque host numeric output: actual call/result dependency, no ignored-argument alias.
#[test]
fn i18_ts_random_ignored_arg_and_opaque_result_roles() {
    opaque_result("ts", "Math.random");
}

// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Opaque host numeric output: actual call/result dependency, no ignored-argument alias.
#[test]
fn i4_ts_now_ignored_arg_and_opaque_result_roles() {
    opaque_result("ts", "Date.now");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
#[test]
fn i39_ts_map_keys_required_source_role_with_merged_bounds() {
    map_iterator_roles("ts", "keys");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
#[test]
fn i39_ts_map_values_required_source_role_with_merged_bounds() {
    map_iterator_roles("ts", "values");
}

// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
#[test]
fn i48_ts_dataview_buffer_preserves_original_backing_value() {
    buffer_alias("ts", "dataview");
}

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
#[test]
fn i40_ts_typed_buffer_preserves_original_backing_value() {
    buffer_alias("ts", "typed");
}

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
#[test]
fn i40_ts_subarray_buffer_preserves_original_backing_value() {
    buffer_alias("ts", "subarray");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
#[test]
fn i39_ts_array_keys_not_stored_callable_alias() {
    numeric_keys_not_element_alias("ts");
}

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
#[test]
fn i40_ts_tag_getter_wrong_receiver_not_object_alias() {
    typed_tag_wrong_receiver("ts");
}

fn map_entry_roles(ext: &str) {
    let source = "function key(){}function value(){}const map=new Map([[key,value]]);function run(){const pair=map.entries().next().value;return [pair[0],pair[1]];}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let owner = module(&native, &file);
    let key = native.expression(owner, "key");
    let value = native.expression(owner, "value");
    let query = native.origins(&[key, value]);
    Native::assert_origin_bounds(
        &query,
        native.expression(run, "pair[0]"),
        &[key],
        &[key, value],
    );
    Native::assert_origin_bounds(
        &query,
        native.expression(run, "pair[1]"),
        &[value],
        &[key, value],
    );
    // Distinct source pair positions with required key/value contributions; generic
    // merged projections may retain both, so exact per-slot isolation is not claimed.
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
#[test]
fn i39_js_map_entries_key_value_source_contributions() {
    map_entry_roles("js");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
#[test]
fn i39_ts_map_entries_key_value_source_contributions() {
    map_entry_roles("ts");
}

// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
flow_case!(
    i39_js_set_values_source_element,
    i39_ts_set_values_source_element,
    "function chosen(){}const source=new Set([chosen]);function run(){const held=source.values().next().value;return held();}",
    &[("function run", "held()", &["function chosen"])]
);
