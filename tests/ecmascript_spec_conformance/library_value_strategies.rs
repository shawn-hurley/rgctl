//! Distinct library result strategies share witnesses only when their rules match.
use super::{
    builtin_hooks::hook_case,
    flow_support::{Native, flow_case},
};
fn primitive_result_not_callable_alias(ext: &str, method: &str) {
    let source = format!(
        "function original(){{}}function wrong(){{}}function callback(){{return wrong;}}function run(){{const result=[original].{method}(callback);return result;}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let api = native.graph.standard(&format!("Array.prototype.{method}"));
    native
        .graph
        .source_calls(api, &[native.graph.declaration(&file, "function callback")]);
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let call_result = rgctl_analysis::call_bindings::ValueRef {
        function: run,
        expression: facts.calls[0].result,
    };
    let query = native.origins(&[call_result]);
    let returned = native.expression(run, "result");
    Native::assert_origins(&query, returned, &[call_result]);
    let origins = query.origins(returned);
    let forbidden = [
        native.function(&file, "function original"),
        native.function(&file, "function wrong"),
        native.function(&file, "function callback"),
    ];
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| forbidden.contains(&c.callee) && origins.contains(&c.origin)),
        "computed result cannot alias a source callback/input function"
    );
    // Positive source result dependency plus exclusions of the actual known
    // functions; no empty-origin proof of universal generated-value noncallability.
}
fn sort_container(ext: &str, fresh: bool) {
    let method = if fresh { "toSorted" } else { "sort" };
    let source = format!(
        "function chosen(){{}}function run(){{const input=[chosen];const result=input.{method}();return result;}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let input = native.expression(run, "[chosen]");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let output = rgctl_analysis::call_bindings::ValueRef {
        function: run,
        expression: facts.calls[0].result,
    };
    let query = native.origins(&[input, output]);
    // Seeded call-result origin is permitted alongside the forwarded receiver in
    // the mutating case, since labels annotate syntax values rather than execute it.
    if fresh {
        Native::assert_origins(&query, native.expression(run, "result"), &[output]);
    } else {
        Native::assert_origin_bounds(
            &query,
            native.expression(run, "result"),
            &[input],
            &[input, output],
        );
    }
}

// Contract: [I28](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i28)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i28_js_filter_retains_input_not_predicate_return,
    i28_ts_filter_retains_input_not_predicate_return,
    "function original(){}function wrong(){}function predicate(){return wrong;}function run(){const result=[original].filter(predicate);return result[0]();}",
    &[("function run", "result[0]()", &["function original"])]
);

// Contract: [I31](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i31)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i31_js_find_returns_element_not_predicate,
    i31_ts_find_returns_element_not_predicate,
    "function original(){}function wrong(){}function predicate(){return wrong;}function run(){const result=[original].find(predicate);return result();}",
    &[("function run", "result()", &["function original"])]
);

// Contract: [I31](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i31)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i31_js_find_last_returns_element,
    i31_ts_find_last_returns_element,
    "function original(){}function predicate(){return true;}function run(){const result=[original].findLast(predicate);return result();}",
    &[("function run", "result()", &["function original"])]
);

// Contract: [I32](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i32)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i32_js_reduce_uses_callback_return,
    i32_ts_reduce_uses_callback_return,
    "function original(){}function replacement(){}function callback(acc,value){return replacement;}function run(){const result=[original].reduce(callback,0);return result();}",
    &[("function run", "result()", &["function replacement"])]
);

// Contract: [I32](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i32)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i32_js_reduce_right_uses_callback_return,
    i32_ts_reduce_right_uses_callback_return,
    "function original(){}function replacement(){}function callback(acc,value){return replacement;}function run(){const result=[original].reduceRight(callback,0);return result();}",
    &[("function run", "result()", &["function replacement"])]
);

// Contract: [I34](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i34)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i34_js_flat_map_unwraps_mapper_array_element,
    i34_ts_flat_map_unwraps_mapper_array_element,
    "function original(){}function replacement(){}function callback(value){return [replacement];}function run(){const result=[original].flatMap(callback);return result[0]();}",
    &[("function run", "result[0]()", &["function replacement"])]
);

// Contract: [I34](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i34)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i34_js_flat_preserves_nested_source_element,
    i34_ts_flat_preserves_nested_source_element,
    "function original(){}function run(){const result=[[original]].flat();return result[0]();}",
    &[("function run", "result[0]()", &["function original"])]
);

// Contract: [I35](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i35_js_array_from_without_mapper_keeps_input,
    i35_ts_array_from_without_mapper_keeps_input,
    "function original(){}function run(){const result=Array.from([original]);return result[0]();}",
    &[("function run", "result[0]()", &["function original"])]
);

// Contract: [I35](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i35_js_array_from_mapper_result_replaces_input,
    i35_ts_array_from_mapper_result_replaces_input,
    "function original(){}function replacement(){}function callback(value){return replacement;}function run(){const result=Array.from([original],callback);return result[0]();}",
    &[("function run", "result[0]()", &["function replacement"])]
);

// Contract: [I12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i12_js_object_group_stores_input_not_callback_key,
    i12_ts_object_group_stores_input_not_callback_key,
    "function original(){}function select(value){return 'group';}function run(){const result=Object.groupBy([original],select);return result.group[0]();}",
    &[("function run", "result.group[0]()", &["function original"])]
);

// Contract: [I12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i12_js_map_group_stores_input_and_preserves_key,
    i12_ts_map_group_stores_input_and_preserves_key,
    "function original(){}const key={};function select(value){return key;}function run(){const result=Map.groupBy([original],select);return result.get(key)[0]();}",
    &[(
        "function run",
        "result.get(key)[0]()",
        &["function original"]
    )]
);

// Contract: [I20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i20)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i20_js_date_json_returns_source_iso_result,
    i20_ts_date_json_returns_source_iso_result,
    "function chosen(){}const object={valueOf(){return 1;},toISOString(){return chosen;},toJSON:Date.prototype.toJSON};function run(){const held=object.toJSON();return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [I38](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i38)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i38_js_array_string_returns_custom_join_result,
    i38_ts_array_string_returns_custom_join_result,
    "function chosen(){}const object=[1];object.join=function join(){return chosen;};function run(){const held=object.toString();return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: actual result/container/element callable origins.
flow_case!(
    i13_js_object_locale_returns_custom_string_result,
    i13_ts_object_locale_returns_custom_string_result,
    "function chosen(){}const object={toString(){return chosen;},toLocaleString:Object.prototype.toLocaleString};function run(){const held=object.toLocaleString();return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [I29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i29)
#[test]
fn i29_js_foreach_result_not_source_function_alias() {
    primitive_result_not_callable_alias("js", "forEach");
}

// Contract: [I30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i30)
#[test]
fn i30_js_some_result_not_source_function_alias() {
    primitive_result_not_callable_alias("js", "some");
}

// Contract: [I30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i30)
#[test]
fn i30_js_every_result_not_source_function_alias() {
    primitive_result_not_callable_alias("js", "every");
}

// Contract: [I31](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i31)
#[test]
fn i31_js_findindex_result_not_source_function_alias() {
    primitive_result_not_callable_alias("js", "findIndex");
}

// Contract: [I31](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i31)
#[test]
fn i31_js_findlastindex_result_not_source_function_alias() {
    primitive_result_not_callable_alias("js", "findLastIndex");
}

// Contract: [I33](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i33)
#[test]
fn i33_js_sort_returns_receiver() {
    sort_container("js", false);
}

// Contract: [I33](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i33)
#[test]
fn i33_js_fresh_sorted_container() {
    sort_container("js", true);
}

// Contract: [I29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i29)
#[test]
fn i29_ts_foreach_result_not_source_function_alias() {
    primitive_result_not_callable_alias("ts", "forEach");
}

// Contract: [I30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i30)
#[test]
fn i30_ts_some_result_not_source_function_alias() {
    primitive_result_not_callable_alias("ts", "some");
}

// Contract: [I30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i30)
#[test]
fn i30_ts_every_result_not_source_function_alias() {
    primitive_result_not_callable_alias("ts", "every");
}

// Contract: [I31](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i31)
#[test]
fn i31_ts_findindex_result_not_source_function_alias() {
    primitive_result_not_callable_alias("ts", "findIndex");
}

// Contract: [I31](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i31)
#[test]
fn i31_ts_findlastindex_result_not_source_function_alias() {
    primitive_result_not_callable_alias("ts", "findLastIndex");
}

// Contract: [I33](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i33)
#[test]
fn i33_ts_sort_returns_receiver() {
    sort_container("ts", false);
}

// Contract: [I33](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i33)
#[test]
fn i33_ts_fresh_sorted_container() {
    sort_container("ts", true);
}

// Contract: [I12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
hook_case!(
    i12_js_object_group_key_coercion_rule,
    i12_ts_object_group_key_coercion_rule,
    "const key={[Symbol.toPrimitive]:function convert(){return 'group';}};function select(value){return key;}",
    "Object.groupBy([1],select)",
    "Object.groupBy",
    &["function select", "function convert"]
);

// Contract: [I12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
hook_case!(
    i12_js_map_group_key_coercion_rule,
    i12_ts_map_group_key_coercion_rule,
    "const key={[Symbol.toPrimitive]:function convert(){return 'group';}};function select(value){return key;}",
    "Map.groupBy([1],select)",
    "Map.groupBy",
    &["function select"]
);
