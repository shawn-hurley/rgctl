//! Proven standard APIs must reach the actual source callback; same-named source
//! declarations are decoys. These tests assert endpoint discovery only: arguments,
//! receiver, conditional execution, and result origins are separate obligations.
use super::support::Graph;

fn callback(ext: &str, expression: &str, api: &str) {
    let file = format!("case.{ext}");
    let source = format!(
        "function selected(value){{return value;}} function decoy(){{}} const items=[1]; const keyed=new Map([['key',1]]); const unique=new Set([1]); const pending=Promise.resolve(1); const bytes=new DataView(new ArrayBuffer(8)); const atomicValues=new Int32Array(new SharedArrayBuffer(8)); const regex=/x/; regex.exec=selected; function run(){{return {expression};}}"
    );
    let graph = Graph::build(&[(&file, &source)]);
    let standard = graph.standard(api);
    graph.calls(graph.declaration(&file, "function run"), &[standard]);
    graph.source_calls(standard, &[graph.declaration(&file, "function selected")]);
}
macro_rules! library_case {
    ($js:ident,$ts:ident,$expression:expr,$api:expr) => {
        #[test]
        fn $js() {
            callback("js", $expression, $api);
        }
        #[test]
        fn $ts() {
            callback("ts", $expression, $api);
        }
    };
}
// Contract: [I12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
// Object and Map grouping invoke the selected key callback.
library_case!(
    i12_js_object_group_by,
    i12_ts_object_group_by,
    "Object.groupBy([1],selected)",
    "Object.groupBy"
);
library_case!(
    i12_js_map_group_by,
    i12_ts_map_group_by,
    "Map.groupBy([1],selected)",
    "Map.groupBy"
);
// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// The literal map baseline already exists; use a const array origin here.
library_case!(
    i27_js_const_array_map,
    i27_ts_const_array_map,
    "items.map(selected)",
    "Array.prototype.map"
);
// Contract: [I28](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i28)
library_case!(
    i28_js_array_filter,
    i28_ts_array_filter,
    "[1].filter(selected)",
    "Array.prototype.filter"
);
// Contract: [I29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i29)
library_case!(
    i29_js_array_foreach,
    i29_ts_array_foreach,
    "[1].forEach(selected)",
    "Array.prototype.forEach"
);
// Contract: [I30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i30)
library_case!(
    i30_js_array_some,
    i30_ts_array_some,
    "[1].some(selected)",
    "Array.prototype.some"
);
library_case!(
    i30_js_array_every,
    i30_ts_array_every,
    "[1].every(selected)",
    "Array.prototype.every"
);
// Contract: [I31](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i31)
library_case!(
    i31_js_array_find,
    i31_ts_array_find,
    "[1].find(selected)",
    "Array.prototype.find"
);
library_case!(
    i31_js_array_find_index,
    i31_ts_array_find_index,
    "[1].findIndex(selected)",
    "Array.prototype.findIndex"
);
library_case!(
    i31_js_array_find_last,
    i31_ts_array_find_last,
    "[1].findLast(selected)",
    "Array.prototype.findLast"
);
library_case!(
    i31_js_array_find_last_index,
    i31_ts_array_find_last_index,
    "[1].findLastIndex(selected)",
    "Array.prototype.findLastIndex"
);
// Contract: [I32](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i32)
library_case!(
    i32_js_array_reduce,
    i32_ts_array_reduce,
    "[1].reduce(selected,0)",
    "Array.prototype.reduce"
);
library_case!(
    i32_js_array_reduce_right,
    i32_ts_array_reduce_right,
    "[1].reduceRight(selected,0)",
    "Array.prototype.reduceRight"
);
// Contract: [I33](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i33)
library_case!(
    i33_js_array_sort,
    i33_ts_array_sort,
    "[2,1].sort(selected)",
    "Array.prototype.sort"
);
library_case!(
    i33_js_array_to_sorted,
    i33_ts_array_to_sorted,
    "[2,1].toSorted(selected)",
    "Array.prototype.toSorted"
);
// Contract: [I34](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i34)
library_case!(
    i34_js_array_flat_map,
    i34_ts_array_flat_map,
    "[1].flatMap(selected)",
    "Array.prototype.flatMap"
);
// Contract: [I35](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35)
library_case!(
    i35_js_array_from,
    i35_ts_array_from,
    "Array.from([1],selected)",
    "Array.from"
);
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
library_case!(
    i40_js_typed_array_from,
    i40_ts_typed_array_from,
    "Int32Array.from([1],selected)",
    "%TypedArray%.from"
);
// Contract: [I44](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i44)
// Collection receiver construction is outside run so it cannot mask the API edge.
// More elaborate native collection origins are added in the storage suite.
library_case!(
    i44_js_map_foreach,
    i44_ts_map_foreach,
    "keyed.forEach(selected)",
    "Map.prototype.forEach"
);
library_case!(
    i44_js_set_foreach,
    i44_ts_set_foreach,
    "unique.forEach(selected)",
    "Set.prototype.forEach"
);
// Contract: [I50](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i50)
library_case!(
    i50_js_json_reviver,
    i50_ts_json_reviver,
    "JSON.parse('1',selected)",
    "JSON.parse"
);
// Contract: [I51](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i51)
library_case!(
    i51_js_json_replacer,
    i51_ts_json_replacer,
    "JSON.stringify({value:1},selected)",
    "JSON.stringify"
);
// Contract: [I59](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i59)
library_case!(
    i59_js_promise_executor,
    i59_ts_promise_executor,
    "new Promise(selected)",
    "Promise"
);
// Contract: [I64](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i64)
// ES2025 intrinsic contract; no assumption Node 22 implements this edition's API.
library_case!(
    i64_js_promise_try,
    i64_ts_promise_try,
    "Promise.try(selected,1)",
    "Promise.try"
);

// Contract: [I1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1)
// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Reading a lexically shadowed Array.prototype cannot mutate the actual intrinsic
// used by an array literal. This establishes intrinsic proof, not result flow.
fn shadowed_array(ext: &str) {
    let file = format!("case.{ext}");
    let source = "const Array={prototype:0}; function selected(value){return value;} function run(){void Array.prototype;return [1].map(selected);}";
    let graph = Graph::build(&[(&file, source)]);
    let map = graph.standard("Array.prototype.map");
    graph.calls(graph.declaration(&file, "function run"), &[map]);
    graph.source_calls(map, &[graph.declaration(&file, "function selected")]);
}
#[test]
fn i1_js_shadowed_array_prototype() {
    shadowed_array("js");
}
#[test]
fn i1_ts_shadowed_array_prototype() {
    shadowed_array("ts");
}

// Contract: [I1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1)
// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// A proven replacement of the actual intrinsic is a source callable; its unused
// callback argument does not gain an implicit callback invocation.
fn replaced_map(ext: &str) {
    let file = format!("case.{ext}");
    let source = "function replacement(callback){return 0;} Array.prototype.map=replacement; function selected(){} function run(){return [1].map(selected);}";
    let graph = Graph::build(&[(&file, source)]);
    graph.source_calls(
        graph.declaration(&file, "function run"),
        &[graph.declaration(&file, "function replacement")],
    );
    graph.source_calls(graph.declaration(&file, "function replacement"), &[]);
}
#[test]
fn i1_js_replaced_array_map() {
    replaced_map("js");
}
#[test]
fn i1_ts_replaced_array_map() {
    replaced_map("ts");
}

// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Mapped result elements originate in the callback's return, not input elements.
// Returning a callable does not execute its body during mapping.
fn mapped_callable(ext: &str) {
    let file = format!("case.{ext}");
    let source = "function original(){} function replacement(){} function mapper(){return replacement;} function run(){const result=[original].map(mapper);return result[0]();}";
    let graph = Graph::build(&[(&file, source)]);
    let map = graph.standard("Array.prototype.map");
    // Base topology exposes the API and callback identity, without requiring
    // it to compute the value returned by mapping or narrow the indexed call.
    assert!(graph.edges.iter().any(|edge| edge.from
        == graph.declaration(&file, "function run").id
        && edge.to == map.id
        && edge.edge_type == rgctl_graph::schema::EdgeType::Calls));
    graph.source_calls(map, &[graph.declaration(&file, "function mapper")]);
    graph.source_calls(graph.declaration(&file, "function mapper"), &[]);
    let native = super::flow_support::Native::from_graph(graph);
    let run = native.function(&file, "function run");
    let replacement = native.function(&file, "function replacement");
    let result = native.origins(&[]);
    assert_eq!(
        native.refined_calls(&result, run, Some("result[0]()")),
        std::collections::BTreeSet::from([replacement]),
        "mapped-result refinement belongs to PDG/interprocedural summaries; diagnostics={:?}",
        result.diagnostics
    );
}
#[test]
fn i27_js_mapped_callable_result() {
    mapped_callable("js");
}
#[test]
fn i27_ts_mapped_callable_result() {
    mapped_callable("ts");
}

// Contract: [C6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c6)
// Contract: [C7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c7)
// Intrinsic ownership: caller -> API -> actual callable. Argument/receiver flow
// is intentionally not inferred from these deduplicated graph edges.
library_case!(
    c6_js_intrinsic_call_target,
    c6_ts_intrinsic_call_target,
    "selected.call(null,1)",
    "Function.prototype.call"
);
library_case!(
    c7_js_intrinsic_apply_target,
    c7_ts_intrinsic_apply_target,
    "selected.apply(null,[1,2])",
    "Function.prototype.apply"
);

// Contract: [I6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i6)
// Numeric/string conversion invokes a proven source hook, not an arbitrary callback.
library_case!(
    i6_js_parse_int_hook,
    i6_ts_parse_int_hook,
    "parseInt({toString:selected})",
    "parseInt"
);
library_case!(
    i6_js_parse_float_hook,
    i6_ts_parse_float_hook,
    "parseFloat({toString:selected})",
    "parseFloat"
);
library_case!(
    i6_js_is_finite_hook,
    i6_ts_is_finite_hook,
    "isFinite({valueOf:selected})",
    "isFinite"
);
library_case!(
    i6_js_uri_encode_hook,
    i6_ts_uri_encode_hook,
    "encodeURI({toString:selected})",
    "encodeURI"
);
// Contract: [I16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16)
// Error message conversion can invoke toString after error-object allocation.
library_case!(
    i16_js_error_message_hook,
    i16_ts_error_message_hook,
    "new Error({toString:selected})",
    "Error"
);
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
// Number and Math numeric conversions reach their actual source valueOf hook.
library_case!(
    i18_js_number_conversion_hook,
    i18_ts_number_conversion_hook,
    "Number({valueOf:selected})",
    "Number"
);
library_case!(
    i18_js_math_conversion_hook,
    i18_ts_math_conversion_hook,
    "Math.abs({valueOf:selected})",
    "Math.abs"
);
// Contract: [I19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i19)
// Date construction (unlike Date as an ordinary function) converts the argument.
library_case!(
    i19_js_date_construction_hook,
    i19_ts_date_construction_hook,
    "new Date({valueOf:selected})",
    "Date"
);
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// String conversion and raw-template element conversion invoke specified hooks.
library_case!(
    i21_js_string_conversion_hook,
    i21_ts_string_conversion_hook,
    "String({toString:selected})",
    "String"
);
library_case!(
    i21_js_string_raw_hook,
    i21_ts_string_raw_hook,
    "String.raw({raw:{length:1,0:{toString:selected}}})",
    "String.raw"
);
// Contract: [I22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i22)
// Known matching string patterns cause the actual functional replacer to run.
library_case!(
    i22_js_replace_callback,
    i22_ts_replace_callback,
    "'x'.replace('x',selected)",
    "String.prototype.replace"
);
library_case!(
    i22_js_replace_all_callback,
    i22_ts_replace_all_callback,
    "'xx'.replaceAll('x',selected)",
    "String.prototype.replaceAll"
);
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
// The well-known Symbol methods win over same-named ordinary string properties.
library_case!(
    i23_js_symbol_match_hook,
    i23_ts_symbol_match_hook,
    "'x'.match({[Symbol.match]:selected,match:decoy})",
    "String.prototype.match"
);
library_case!(
    i23_js_symbol_search_hook,
    i23_ts_symbol_search_hook,
    "'x'.search({[Symbol.search]:selected,search:decoy})",
    "String.prototype.search"
);
library_case!(
    i23_js_symbol_split_hook,
    i23_ts_symbol_split_hook,
    "'x'.split({[Symbol.split]:selected,split:decoy})",
    "String.prototype.split"
);
// Contract: [I24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24)
// The actual RegExp instance has an overwritten exec. Its invalid return still
// occurs after the hook invocation; no successful-match result is claimed.
library_case!(
    i24_js_overridden_regexp_exec,
    i24_ts_overridden_regexp_exec,
    "regex.test('x')",
    "RegExp.prototype.test"
);
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
// Pattern conversion invokes the hook; pattern contents are not parsed as source.
library_case!(
    i25_js_regexp_pattern_hook,
    i25_ts_regexp_pattern_hook,
    "new RegExp({toString:selected})",
    "RegExp"
);
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
// Buffer length conversion exposes a source numeric hook.
library_case!(
    i46_js_array_buffer_length_hook,
    i46_ts_array_buffer_length_hook,
    "new ArrayBuffer({valueOf:selected})",
    "ArrayBuffer"
);
// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
library_case!(
    i47_js_shared_buffer_length_hook,
    i47_ts_shared_buffer_length_hook,
    "new SharedArrayBuffer({valueOf:selected})",
    "SharedArrayBuffer"
);
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
// A source byte-offset conversion hook is distinct from returned numeric bytes.
library_case!(
    i48_js_data_view_index_hook,
    i48_ts_data_view_index_hook,
    "bytes.getInt8({valueOf:selected})",
    "DataView.prototype.getInt8"
);
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
// Atomic value conversion invokes a source hook; no inter-agent schedule is asserted.
library_case!(
    i49_js_atomics_value_hook,
    i49_ts_atomics_value_hook,
    "Atomics.add(atomicValues,0,{valueOf:selected})",
    "Atomics.add"
);
// Contract: [I60](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i60)
// Thenable assimilation potentially invokes the actual then method in its job.
library_case!(
    i60_js_promise_resolve_thenable,
    i60_ts_promise_resolve_thenable,
    "Promise.resolve({then:selected})",
    "Promise.resolve"
);
// Contract: [I61](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i61)
// A known intrinsic Promise result registers this source fulfillment reaction.
library_case!(
    i61_js_promise_then_callback,
    i61_ts_promise_then_callback,
    "pending.then(selected)",
    "Promise.prototype.then"
);
// Contract: [I62](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i62)
// Intrinsic promise finalization can invoke the callback; timing, no-argument
// binding, species, and settlement preservation remain separate obligations.
library_case!(
    i62_js_promise_finally_callback,
    i62_ts_promise_finally_callback,
    "pending.finally(selected)",
    "Promise.prototype.finally"
);
