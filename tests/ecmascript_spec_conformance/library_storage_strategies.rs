//! Source descriptors, species, copying and stored-value strategy boundaries.
use super::{
    builtin_hooks::hook_case,
    flow_support::{Native, flow_case},
};

// Contract: [I9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i9)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i9_js_defined_accessor_then_explicit_read_value,
    i9_ts_defined_accessor_then_explicit_read_value,
    "function chosen(){}const object={};Object.defineProperty(object,'value',{get:function read(){return chosen;}});function run(){return object.value();}",
    &[("function run", "object.value()", &["function chosen"])]
);

// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i13_js_legacy_lookup_returns_accessor_without_calling_it,
    i13_ts_legacy_lookup_returns_accessor_without_calling_it,
    "function chosen(){}function read(){return chosen;}const object={};object.__defineGetter__('value',read);function run(){const getter=object.__lookupGetter__('value');const held=getter();return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [I26](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i26)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i26_js_species_constructor_returned_object_provenance,
    i26_ts_species_constructor_returned_object_provenance,
    "function chosen(){}function Made(length){return {made:chosen};}const source=[1];source.constructor={[Symbol.species]:Made};function run(){const result=source.slice();return result.made();}",
    &[("function run", "result.made()", &["function chosen"])]
);

// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i36_js_at_returns_original_element,
    i36_ts_at_returns_original_element,
    "function chosen(){}function at(){}function run(){const held=[chosen].at(-1);return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i36_js_concat_spread_original_element,
    i36_ts_concat_spread_original_element,
    "function chosen(){}const source={0:chosen,length:1,[Symbol.isConcatSpreadable]:true};function run(){const result=[].concat(source);return result[0]();}",
    &[("function run", "result[0]()", &["function chosen"])]
);

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i37_js_shift_returns_removed_original_element,
    i37_ts_shift_returns_removed_original_element,
    "function chosen(){}function run(){const held=[chosen].shift();return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i37_js_splice_removed_array_keeps_element,
    i37_ts_splice_removed_array_keeps_element,
    "function chosen(){}function run(){const removed=[chosen].splice(0,1);return removed[0]();}",
    &[("function run", "removed[0]()", &["function chosen"])]
);

// Contract: [I16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i16_js_error_cause_stored_source_callable,
    i16_ts_error_cause_stored_source_callable,
    "function chosen(){}function run(){const error=new Error('message',{cause:chosen});return error.cause();}",
    &[("function run", "error.cause()", &["function chosen"])]
);

// Contract: [I17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i17_js_aggregate_errors_store_without_invoking,
    i17_ts_aggregate_errors_store_without_invoking,
    "function chosen(){}function run(){const error=new AggregateError([chosen]);return error.errors[0]();}",
    &[("function run", "error.errors[0]()", &["function chosen"])]
);

// Contract: [I72](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i72)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i72_js_generic_catch_selected_then_result,
    i72_ts_generic_catch_selected_then_result,
    "function chosen(){}function rejected(){}const object={then:function selected(fulfilled,rejected){return chosen;},catch:Promise.prototype.catch};function run(){const result=object.catch(rejected);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I73](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i73)
// Layer: source-derived stored/returned callable, not supplied expected targets.
flow_case!(
    i73_js_generic_finally_selected_then_result,
    i73_ts_generic_finally_selected_then_result,
    "function chosen(){}function finalizer(){}const object={then:function selected(fulfilled,rejected){return chosen;},finally:Promise.prototype.finally};function run(){const result=object.finally(finalizer);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
hook_case!(
    i13_js_legacy_lookup_does_not_invoke_accessor,
    i13_ts_legacy_lookup_does_not_invoke_accessor,
    "function read(){return 1;}const object={};object.__defineGetter__('value',read);",
    "object.__lookupGetter__('value')",
    "Object.prototype.__lookupGetter__",
    &[]
);

// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
hook_case!(
    i36_js_concat_spreadability_hook,
    i36_ts_concat_spreadability_hook,
    "const source={0:1,length:1,get [Symbol.isConcatSpreadable](){return true;}};",
    "[].concat(source)",
    "Array.prototype.concat",
    &["get [Symbol.isConcatSpreadable]"]
);

// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
hook_case!(
    i36_js_with_skips_replaced_index_getter,
    i36_ts_with_skips_replaced_index_getter,
    "const source=[0,1];Object.defineProperty(source,'0',{get:function skipped(){return 0;}});Object.defineProperty(source,'1',{get:function copied(){return 1;}});",
    "source.with(0,2)",
    "Array.prototype.with",
    &["function copied"]
);

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
hook_case!(
    i40_js_typed_set_arraylike_get_then_convert,
    i40_ts_typed_set_arraylike_get_then_convert,
    "const source={length:1,get 0(){return {valueOf:function convert(){return 1;}};}};const view=new Uint8Array(1);",
    "view.set(source)",
    "%TypedArray%.prototype.set",
    &["get 0", "function convert"]
);

// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
hook_case!(
    i46_js_arraybuffer_options_max_length_getter,
    i46_ts_arraybuffer_options_max_length_getter,
    "const options={get maxByteLength(){return 8;}};",
    "new ArrayBuffer(4,options)",
    "ArrayBuffer",
    &["get maxByteLength"]
);

// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
hook_case!(
    i46_js_arraybuffer_slice_species,
    i46_ts_arraybuffer_slice_species,
    "function Made(length){return new ArrayBuffer(length);}const buffer=new ArrayBuffer(8);buffer.constructor={get [Symbol.species](){return Made;}};",
    "buffer.slice(0)",
    "ArrayBuffer.prototype.slice",
    &["get [Symbol.species]", "function Made"]
);

// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
hook_case!(
    i46_js_arraybuffer_transfer_ignores_species,
    i46_ts_arraybuffer_transfer_ignores_species,
    "function Made(length){return new ArrayBuffer(length);}const buffer=new ArrayBuffer(8);buffer.constructor={get [Symbol.species](){return Made;}};const length={valueOf:function convert(){return 4;}};",
    "buffer.transfer(length)",
    "ArrayBuffer.prototype.transfer",
    &["function convert"]
);

// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
hook_case!(
    i47_js_shared_buffer_options_max_length_getter,
    i47_ts_shared_buffer_options_max_length_getter,
    "const options={get maxByteLength(){return 8;}};",
    "new SharedArrayBuffer(4,options)",
    "SharedArrayBuffer",
    &["get maxByteLength"]
);

// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
hook_case!(
    i47_js_shared_buffer_slice_species,
    i47_ts_shared_buffer_slice_species,
    "function Made(length){return new SharedArrayBuffer(length);}const buffer=new SharedArrayBuffer(8);buffer.constructor={get [Symbol.species](){return Made;}};",
    "buffer.slice(0)",
    "SharedArrayBuffer.prototype.slice",
    &["get [Symbol.species]", "function Made"]
);

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
hook_case!(
    i40_js_typed_slice_species,
    i40_ts_typed_slice_species,
    "function Made(length){return new Uint8Array(length);}const source=new Uint8Array(1);source.constructor={get [Symbol.species](){return Made;}};",
    "source.slice()",
    "%TypedArray%.prototype.slice",
    &["get [Symbol.species]", "function Made"]
);

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
hook_case!(
    i40_js_typed_subarray_species,
    i40_ts_typed_subarray_species,
    "function Made(buffer,offset,length){return new Uint8Array(buffer,offset,length);}const source=new Uint8Array(1);source.constructor={get [Symbol.species](){return Made;}};",
    "source.subarray()",
    "%TypedArray%.prototype.subarray",
    &["get [Symbol.species]", "function Made"]
);

// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
hook_case!(
    i18_js_number_predicate_does_not_coerce,
    i18_ts_number_predicate_does_not_coerce,
    "const object={valueOf:function unused(){return 1;}};",
    "Number.isFinite(object)",
    "Number.isFinite",
    &[]
);

// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
hook_case!(
    i18_js_numeric_method_brand_guard_before_coercion,
    i18_ts_numeric_method_brand_guard_before_coercion,
    "const object={toFixed:Number.prototype.toFixed,valueOf:function unused(){return 1;}};",
    "object.toFixed()",
    "Number.prototype.toFixed",
    &[]
);

// Contract: [I45](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i45)
hook_case!(
    i45_js_intersection_has_branch,
    i45_ts_intersection_has_branch,
    "const source=new Set([1]);function contains(value){return true;}function advance(){return {done:true};}function iterate(){return {next:advance};}const other={get size(){return 2;},get has(){return contains;},get keys(){return iterate;}};",
    "source.intersection(other)",
    "Set.prototype.intersection",
    &["get size", "get has", "get keys", "function contains"]
);

// Contract: [I45](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i45)
hook_case!(
    i45_js_intersection_keys_branch,
    i45_ts_intersection_keys_branch,
    "const source=new Set([1,2]);function contains(value){return true;}function advance(){return {done:true};}function iterate(){return {next:advance};}const other={get size(){return 1;},get has(){return contains;},get keys(){return iterate;}};",
    "source.intersection(other)",
    "Set.prototype.intersection",
    &[
        "get size",
        "get has",
        "get keys",
        "function iterate",
        "function advance"
    ]
);

// Contract: [I45](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i45)
hook_case!(
    i45_js_difference_has_branch,
    i45_ts_difference_has_branch,
    "const source=new Set([1]);function contains(value){return true;}function advance(){return {done:true};}function iterate(){return {next:advance};}const other={get size(){return 2;},get has(){return contains;},get keys(){return iterate;}};",
    "source.difference(other)",
    "Set.prototype.difference",
    &["get size", "get has", "get keys", "function contains"]
);

// Contract: [I45](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i45)
hook_case!(
    i45_js_difference_keys_branch,
    i45_ts_difference_keys_branch,
    "const source=new Set([1,2]);function contains(value){return true;}function advance(){return {done:true};}function iterate(){return {next:advance};}const other={get size(){return 1;},get has(){return contains;},get keys(){return iterate;}};",
    "source.difference(other)",
    "Set.prototype.difference",
    &[
        "get size",
        "get has",
        "get keys",
        "function iterate",
        "function advance"
    ]
);

// Contract: [I41](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i41)
hook_case!(
    i41_js_map_selected_overwritten_adder,
    i41_ts_map_selected_overwritten_adder,
    "function chosenAdder(key,value){return this;}Map.prototype.set=chosenAdder;const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:[{},1]};},return:function close(){return {done:true};}};}};",
    "new Map(source)",
    "Map",
    &[
        "function chosenAdder",
        "function acquire",
        "function advance"
    ]
);

// Contract: [I41](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i41)
hook_case!(
    i41_js_map_throwing_adder_closes,
    i41_ts_map_throwing_adder_closes,
    "function chosenAdder(key,value){throw 1;}Map.prototype.set=chosenAdder;const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:[{},1]};},return:function close(){return {done:true};}};}};",
    "new Map(source)",
    "Map",
    &[
        "function chosenAdder",
        "function acquire",
        "function advance",
        "function close"
    ]
);

// Contract: [I42](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i42)
hook_case!(
    i42_js_set_selected_overwritten_adder,
    i42_ts_set_selected_overwritten_adder,
    "function chosenAdder(key,value){return this;}Set.prototype.add=chosenAdder;const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:{}};},return:function close(){return {done:true};}};}};",
    "new Set(source)",
    "Set",
    &[
        "function chosenAdder",
        "function acquire",
        "function advance"
    ]
);

// Contract: [I42](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i42)
hook_case!(
    i42_js_set_throwing_adder_closes,
    i42_ts_set_throwing_adder_closes,
    "function chosenAdder(key,value){throw 1;}Set.prototype.add=chosenAdder;const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:{}};},return:function close(){return {done:true};}};}};",
    "new Set(source)",
    "Set",
    &[
        "function chosenAdder",
        "function acquire",
        "function advance",
        "function close"
    ]
);

fn receiver_mutation_result(ext: &str, expression: &str) {
    let source = format!(
        "function chosen(){{}}function run(){{const input=[chosen];const result=input.{expression};return result;}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let input = native.expression(run, "[chosen]");
    let query = native.origins(&[input]);
    Native::assert_origins(&query, native.expression(run, "result"), &[input]);
}
fn generic_finally_noncallable_arguments(ext: &str) {
    let source = "const object={then:function selected(fulfilled,rejected){return 1;},finally:Promise.prototype.finally};function run(){const held=0;return object.finally(held);}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let then = native.function(&file, "function selected");
    let zero = native.expression(run, "0");
    let query = native.origins(&[zero]);
    Native::assert_origins(&query, native.formal(then, "fulfilled"), &[zero]);
    Native::assert_origins(&query, native.formal(then, "rejected"), &[zero]);
}

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
#[test]
fn i37_js_reverse_returns_receiver_not_element() {
    receiver_mutation_result("js", "reverse()");
}

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
#[test]
fn i37_js_copy_within_returns_receiver_not_element() {
    receiver_mutation_result("js", "copyWithin(0,0)");
}

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
#[test]
fn i37_js_fill_returns_receiver_not_element() {
    receiver_mutation_result("js", "fill(chosen)");
}

// Contract: [I73](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i73)
#[test]
fn i73_js_generic_finally_passes_noncallable_both_positions() {
    generic_finally_noncallable_arguments("js");
}

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
#[test]
fn i37_ts_reverse_returns_receiver_not_element() {
    receiver_mutation_result("ts", "reverse()");
}

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
#[test]
fn i37_ts_copy_within_returns_receiver_not_element() {
    receiver_mutation_result("ts", "copyWithin(0,0)");
}

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
#[test]
fn i37_ts_fill_returns_receiver_not_element() {
    receiver_mutation_result("ts", "fill(chosen)");
}

// Contract: [I73](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i73)
#[test]
fn i73_ts_generic_finally_passes_noncallable_both_positions() {
    generic_finally_noncallable_arguments("ts");
}
