//! Remaining distinct library dependency/composition partitions from the
//! member-strategy review. These are source effects, not VM state assertions.
use super::{builtin_hooks::hook_case, flow_support::flow_case};

// Contract: [I32](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i32)
flow_case!(
    i32_js_reduce_omitted_initial_source,
    i32_ts_reduce_omitted_initial_source,
    "function chosen(){}function reducer(acc,value){return acc;}function run(){const result=[chosen,0].reduce(reducer);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I35](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35)
flow_case!(
    i35_js_array_from_custom_constructor_result,
    i35_ts_array_from_custom_constructor_result,
    "function chosen(){}function Maker(length){return {owned:chosen};}function run(){const result=Array.from.call(Maker,[]);return result.owned();}",
    &[("function run", "result.owned()", &["function chosen"])]
);

// Contract: [I45](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i45)
flow_case!(
    i45_js_intersection_result_source_element,
    i45_ts_intersection_result_source_element,
    "function chosen(){}function run(){const result=new Set([chosen]).intersection(new Set([chosen]));return result.values().next().value();}",
    &[(
        "function run",
        "result.values().next().value()",
        &["function chosen"]
    )]
);

// Contract: [I45](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i45)
flow_case!(
    i45_js_union_other_source_element,
    i45_ts_union_other_source_element,
    "function chosen(){}function run(){const result=new Set().union(new Set([chosen]));return result.values().next().value();}",
    &[(
        "function run",
        "result.values().next().value()",
        &["function chosen"]
    )]
);

// Contract: [I50](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i50)
flow_case!(
    i50_js_reviver_returned_callable_result,
    i50_ts_reviver_returned_callable_result,
    "function chosen(){}function reviver(key,value){return chosen;}function run(){const result=JSON.parse(\"1\",reviver);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I52](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i52)
flow_case!(
    i52_js_weak_ref_deref_preserves_target,
    i52_ts_weak_ref_deref_preserves_target,
    "function chosen(){}const weak=new WeakRef(chosen);function run(){const result=weak.deref();return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I55](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i55)
flow_case!(
    i55_js_iterator_from_actual_iterator_identity,
    i55_ts_iterator_from_actual_iterator_identity,
    "function chosen(){}function* source(){yield chosen;}function run(){const iterator=source();const result=Iterator.from(iterator);return result.next().value();}",
    &[(
        "function run",
        "result.next().value()",
        &["function chosen"]
    )]
);

// Contract: [I56](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i56)
flow_case!(
    i56_js_iterator_map_returns_mapper_result,
    i56_ts_iterator_map_returns_mapper_result,
    "function chosen(){}function wrong(){}function mapper(value){return chosen;}function run(){const result=Iterator.from([wrong]).map(mapper);return result.next().value();}",
    &[(
        "function run",
        "result.next().value()",
        &["function chosen"]
    )]
);

// Contract: [I56](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i56)
flow_case!(
    i56_js_iterator_filter_preserves_input,
    i56_ts_iterator_filter_preserves_input,
    "function chosen(){}function wrong(){}function predicate(value){return wrong;}function run(){const result=Iterator.from([chosen]).filter(predicate);return result.next().value();}",
    &[(
        "function run",
        "result.next().value()",
        &["function chosen"]
    )]
);

// Contract: [I58](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i58)
flow_case!(
    i58_js_iterator_find_returns_input,
    i58_ts_iterator_find_returns_input,
    "function chosen(){}function wrong(){}function predicate(value){return wrong;}function run(){const result=Iterator.from([chosen]).find(predicate);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I61](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i61)
flow_case!(
    i61_js_rejection_reason_reaches_reaction,
    i61_ts_rejection_reason_reaches_reaction,
    "function chosen(){}function rejected(reason){return reason();}function run(){return Promise.reject(chosen).then(undefined,rejected);}",
    &[("function rejected", "reason()", &["function chosen"])]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
flow_case!(
    i63_js_all_singleton_source_outcome,
    i63_ts_all_singleton_source_outcome,
    "function chosen(){}async function run(){const result=await Promise.all([Promise.resolve(chosen)]);return result[0]();}",
    &[("function run", "result[0]()", &["function chosen"])]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
flow_case!(
    i63_js_all_settled_fulfilled_source_outcome,
    i63_ts_all_settled_fulfilled_source_outcome,
    "function chosen(){}async function run(){const result=await Promise.allSettled([Promise.resolve(chosen)]);return result[0].value();}",
    &[("function run", "result[0].value()", &["function chosen"])]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
flow_case!(
    i63_js_all_settled_rejected_source_outcome,
    i63_ts_all_settled_rejected_source_outcome,
    "function chosen(){}async function run(){const result=await Promise.allSettled([Promise.reject(chosen)]);return result[0].reason();}",
    &[("function run", "result[0].reason()", &["function chosen"])]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
flow_case!(
    i63_js_any_singleton_source_outcome,
    i63_ts_any_singleton_source_outcome,
    "function chosen(){}async function run(){const result=await Promise.any([Promise.resolve(chosen)]);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
flow_case!(
    i63_js_race_singleton_source_outcome,
    i63_ts_race_singleton_source_outcome,
    "function chosen(){}async function run(){const result=await Promise.race([Promise.resolve(chosen)]);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I64](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i64)
flow_case!(
    i64_js_promise_try_supplied_actual_and_payload,
    i64_ts_promise_try_supplied_actual_and_payload,
    "function chosen(){}function selected(actual){return actual;}async function run(){const result=await Promise.try(selected,chosen);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I67](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i67)
flow_case!(
    i67_js_generator_resume_input_reaches_yield_use,
    i67_ts_generator_resume_input_reaches_yield_use,
    "function chosen(){}function* source(){const received=yield 0;return received();}function run(){const iterator=source();iterator.next();return iterator.next(chosen);}",
    &[("function* source", "received()", &["function chosen"])]
);

// Contract: [I16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16)
hook_case!(
    i16_js_error_name_message_getter_conversion,
    i16_ts_error_name_message_getter_conversion,
    "const name={toString:function nameText(){return \"E\";}};const message={toString:function messageText(){return \"M\";}};const error={get name(){return name;},get message(){return message;}};",
    "Error.prototype.toString.call(error)",
    "Error.prototype.toString",
    &[
        "get name",
        "get message",
        "function nameText",
        "function messageText"
    ]
);

// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
hook_case!(
    i21_js_string_raw_property_chain,
    i21_ts_string_raw_property_chain,
    "const raw={get length(){return 1;},get 0(){return {toString:function convert(){return \"x\";}};}};const site={get raw(){return raw;}};",
    "String.raw(site)",
    "String.raw",
    &["get raw", "get length", "get 0", "function convert"]
);

// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
hook_case!(
    i23_js_includes_rejects_match_brand_without_call,
    i23_ts_includes_rejects_match_brand_without_call,
    "const search={get [Symbol.match](){return true;},toString:function unused(){return \"x\";}};",
    "\"x\".includes(search)",
    "String.prototype.includes",
    &["get [Symbol.match]"]
);

// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
hook_case!(
    i23_js_starts_with_rejects_match_brand_without_call,
    i23_ts_starts_with_rejects_match_brand_without_call,
    "const search={get [Symbol.match](){return true;},toString:function unused(){return \"x\";}};",
    "\"x\".startsWith(search)",
    "String.prototype.startsWith",
    &["get [Symbol.match]"]
);

// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
hook_case!(
    i23_js_ends_with_rejects_match_brand_without_call,
    i23_ts_ends_with_rejects_match_brand_without_call,
    "const search={get [Symbol.match](){return true;},toString:function unused(){return \"x\";}};",
    "\"x\".endsWith(search)",
    "String.prototype.endsWith",
    &["get [Symbol.match]"]
);

// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
hook_case!(
    i25_js_regexp_constructor_source_flags_composition,
    i25_ts_regexp_constructor_source_flags_composition,
    "const pattern={get [Symbol.match](){return true;},get source(){return \"x\";},get flags(){return \"g\";}};",
    "new RegExp(pattern)",
    "RegExp",
    &["get [Symbol.match]", "get source", "get flags"]
);

// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
hook_case!(
    i48_js_data_view_set_offset_value_not_endian,
    i48_ts_data_view_set_offset_value_not_endian,
    "const offset={valueOf:function position(){return 0;}};const value={valueOf:function number(){return 1;}};const endian={valueOf:function unused(){return 0;}};const bytes=new DataView(new ArrayBuffer(8));",
    "bytes.setInt16(offset,value,endian)",
    "DataView.prototype.setInt16",
    &["function position", "function number"]
);

// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
hook_case!(
    i49_js_atomics_notify_index_count_conversion,
    i49_ts_atomics_notify_index_count_conversion,
    "const bytes=new Int32Array(new SharedArrayBuffer(8));const index={valueOf:function position(){return 0;}};const count={valueOf:function amount(){return 1;}};",
    "Atomics.notify(bytes,index,count)",
    "Atomics.notify",
    &["function position", "function amount"]
);

// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
hook_case!(
    i49_js_atomics_wait_timeout_conversion,
    i49_ts_atomics_wait_timeout_conversion,
    "const bytes=new Int32Array(new SharedArrayBuffer(8));const timeout={valueOf:function duration(){return 0;}};",
    "Atomics.wait(bytes,0,0,timeout)",
    "Atomics.wait",
    &["function duration"]
);

// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
hook_case!(
    i49_js_atomics_wait_async_timeout_conversion,
    i49_ts_atomics_wait_async_timeout_conversion,
    "const bytes=new Int32Array(new SharedArrayBuffer(8));const timeout={valueOf:function duration(){return 0;}};",
    "Atomics.waitAsync(bytes,0,0,timeout)",
    "Atomics.waitAsync",
    &["function duration"]
);

// Contract: [I51](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i51)
hook_case!(
    i51_js_json_to_json_getter_then_property_replacer,
    i51_ts_json_to_json_getter_then_property_replacer,
    "function convert(){return {get slot(){return 1;}};}function replacer(key,value){return value;}const value={get toJSON(){return convert;}};",
    "JSON.stringify(value,replacer)",
    "JSON.stringify",
    &[
        "get toJSON",
        "function convert",
        "get slot",
        "function replacer"
    ]
);

// Contract: [I52](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i52)
hook_case!(
    i52_js_weak_ref_constructor_does_not_call_target,
    i52_ts_weak_ref_constructor_does_not_call_target,
    "function chosen(){}",
    "new WeakRef(chosen)",
    "WeakRef",
    &[]
);

// Contract: [I53](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i53)
hook_case!(
    i53_js_register_does_not_invoke_cleanup,
    i53_ts_register_does_not_invoke_cleanup,
    "function cleanup(){}const registry=new FinalizationRegistry(cleanup);const target={};",
    "registry.register(target,1)",
    "FinalizationRegistry.prototype.register",
    &[]
);

// Contract: [I53](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i53)
hook_case!(
    i53_js_unregister_does_not_invoke_cleanup,
    i53_ts_unregister_does_not_invoke_cleanup,
    "function cleanup(){}const registry=new FinalizationRegistry(cleanup);const token={};",
    "registry.unregister(token)",
    "FinalizationRegistry.prototype.unregister",
    &[]
);

// Contract: [I56](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i56)
hook_case!(
    i56_js_flat_map_consumes_mapper_return_iterator,
    i56_ts_flat_map_consumes_mapper_return_iterator,
    "function mapper(){return {[Symbol.iterator]:function acquire(){return {next:function advance(){return {done:true};}};}};}const helper=Iterator.from([1]).flatMap(mapper);",
    "helper.next()",
    "%IteratorHelperPrototype%.next",
    &["function mapper", "function acquire", "function advance"]
);

// Contract: [I62](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i62)
hook_case!(
    i62_js_finally_returned_thenable_is_observed,
    i62_ts_finally_returned_thenable_is_observed,
    "const value={get then(){return function observe(resolve){resolve(1);};}};function finish(){return value;}const pending=Promise.resolve(1);",
    "pending.finally(finish)",
    "Promise.prototype.finally",
    &["function finish", "get then", "function observe"]
);

// Contract: [I33](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i33)
flow_case!(
    i33_js_copied_sort_retains_element,
    i33_ts_copied_sort_retains_element,
    "function chosen(){}function compare(){return 0;}function run(){const result=[chosen].toSorted(compare);return result[0]();}",
    &[("function run", "result[0]()", &["function chosen"])]
);

// Contract: [I59](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i59)
flow_case!(
    i59_js_executor_resolve_payload,
    i59_ts_executor_resolve_payload,
    "function chosen(){}function executor(resolve,reject){resolve(chosen);}async function run(){const result=await new Promise(executor);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I60](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i60)
flow_case!(
    i60_js_thenable_resolver_payload,
    i60_ts_thenable_resolver_payload,
    "function chosen(){}const value={then:function observe(resolve,reject){resolve(chosen);}};async function run(){const result=await Promise.resolve(value);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
flow_case!(
    i69_js_revocable_proxy_call_uses_target,
    i69_ts_revocable_proxy_call_uses_target,
    "function actual(){}function unused(){}function run(){const record=Proxy.revocable(actual,{});return record.proxy();}",
    &[("function run", "record.proxy()", &["function actual"])]
);

// Contract: [I22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i22)
flow_case!(
    i22_js_custom_replace_delegates_source_input,
    i22_ts_custom_replace_delegates_source_input,
    "function chosen(){}const pattern={[Symbol.replace]:function custom(input,replacement){return replacement;}};function run(){const result=\"x\".replace(pattern,chosen);return result();}",
    &[("function run", "result()", &["function chosen"])]
);

// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
hook_case!(
    i37_js_reverse_gets_and_sets_source_properties,
    i37_ts_reverse_gets_and_sets_source_properties,
    "const source={length:2,get 0(){return 1;},set 0(value){},get 1(){return 2;},set 1(value){}};",
    "Array.prototype.reverse.call(source)",
    "Array.prototype.reverse",
    &["get 0", "get 1", "set 0", "set 1"]
);

// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
hook_case!(
    i25_js_match_all_custom_exec_when_consumed,
    i25_ts_match_all_custom_exec_when_consumed,
    "const regex=/x/g;regex.exec=function selected(input){return null;};function Made(){return regex;}regex.constructor={[Symbol.species]:Made};const iterator=regex[Symbol.matchAll](\"x\");",
    "iterator.next()",
    "%RegExpStringIteratorPrototype%.next",
    &["function selected"]
);

// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
hook_case!(
    i69_js_proxy_construction_does_not_invoke_traps,
    i69_ts_proxy_construction_does_not_invoke_traps,
    "function target(){}const handler={apply:function unusedApply(){},get:function unusedGet(){}};",
    "new Proxy(target,handler)",
    "Proxy",
    &[]
);

// Contract: [I52](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i52)
hook_case!(
    i52_js_weak_ref_deref_does_not_call_target,
    i52_ts_weak_ref_deref_does_not_call_target,
    "function chosen(){}const weak=new WeakRef(chosen);",
    "weak.deref()",
    "WeakRef.prototype.deref",
    &[]
);

// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
hook_case!(
    i23_js_custom_match_all_selected_method,
    i23_ts_custom_match_all_selected_method,
    "function selected(input){return [];}const pattern={get [Symbol.matchAll](){return selected;}};",
    "\"x\".matchAll(pattern)",
    "String.prototype.matchAll",
    &["get [Symbol.matchAll]", "function selected"]
);

// Contract: [I24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24)
hook_case!(
    i24_js_global_match_generic_property_operations,
    i24_ts_global_match_generic_property_operations,
    "const regex={get global(){return true;},get unicode(){return false;},set lastIndex(value){},exec:function selected(input){return null;}};",
    "RegExp.prototype[Symbol.match].call(regex,\"x\")",
    "RegExp.prototype[Symbol.match]",
    &[
        "get global",
        "get unicode",
        "set lastIndex",
        "function selected"
    ]
);

// Contract: [I24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24)
hook_case!(
    i24_js_generic_replace_custom_exec_result_properties,
    i24_ts_generic_replace_custom_exec_result_properties,
    "const regex={global:false,exec:function selected(input){return {get 0(){return \"x\";},get index(){return 0;},get length(){return 1;}};}};",
    "RegExp.prototype[Symbol.replace].call(regex,\"x\",\"y\")",
    "RegExp.prototype[Symbol.replace]",
    &["function selected", "get 0", "get index", "get length"]
);

// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
hook_case!(
    i25_js_regexp_to_string_source_flags_getters,
    i25_ts_regexp_to_string_source_flags_getters,
    "const regex={get source(){return {toString:function patternText(){return \"x\";}};},get flags(){return {toString:function flagsText(){return \"g\";}};}};",
    "RegExp.prototype.toString.call(regex)",
    "RegExp.prototype.toString",
    &[
        "get source",
        "get flags",
        "function patternText",
        "function flagsText"
    ]
);

// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
hook_case!(
    i69_js_revocable_proxy_keeps_source_handler_refs,
    i69_ts_revocable_proxy_keeps_source_handler_refs,
    "function target(){}const handler={get:function unused(){}};",
    "Proxy.revocable(target,handler)",
    "Proxy.revocable",
    &[]
);

// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
// Default species clones the matcher; an own exec on the original is not copied.
hook_case!(
    i25_js_default_match_all_clone_excludes_original_exec,
    i25_ts_default_match_all_clone_excludes_original_exec,
    "const regex=/x/g;regex.exec=function unused(input){return null;};const iterator=regex[Symbol.matchAll](\"x\");",
    "iterator.next()",
    "%RegExpStringIteratorPrototype%.next",
    &[]
);
