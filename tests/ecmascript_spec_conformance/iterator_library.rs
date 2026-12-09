//! Allocation/reference versus consumption effects for ES2025 iterator APIs.
//! Known source hooks are real declarations; no engine CFG or execution counter.
use super::{
    builtin_hooks::hook_case,
    flow_support::{Native, flow_case},
};
fn iterator_creation(ext: &str, helper: bool) {
    let source = if helper {
        "function selected(value){return value;}const source=[1].values();function run(){const unused=source.map(selected);return 0;}"
    } else {
        "function selected(){}function run(){const unused=[selected].values();return 0;}"
    };
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(
        facts.calls.len(),
        1,
        "one source factory invocation, no written call of selected"
    );
    let reference = native.expression(run, "selected");
    let query = native.origins(&[]);
    assert!(
        query
            .callable_values
            .iter()
            .any(|c| c.callee == selected && query.origins(reference).contains(&c.origin)),
        "factory input retains its actual source callable value"
    );
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function run"), &[]);
    let factory = if helper {
        "Iterator.prototype.map"
    } else {
        "Array.prototype.values"
    };
    assert!(
        !native.graph.edges.iter().any(|e| e.to == selected
            && e.edge_type == rgctl_graph::schema::EdgeType::Calls
            && native
                .graph
                .nodes
                .iter()
                .any(|n| n.id == e.from && n.qualified_name.as_deref() == Some(factory))),
        "factory acquisition alone does not invoke its retained source value"
    );
}
// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
// Layer: source factory operands/callable reference and no eager element call.
#[test]
fn i39_js_values_creation_keeps_callable_without_call() {
    iterator_creation("js", false);
}
// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
#[test]
fn i39_ts_values_creation_keeps_callable_without_call() {
    iterator_creation("ts", false);
}
// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
// Layer: source-derived iterator result/element callable flow. A singleton next
// value is distinct from its iterator and iterator-result containers.
flow_case!(
    i39_js_values_next_element_source_target,
    i39_ts_values_next_element_source_target,
    "function chosen(){}const source=[chosen];function run(){const iterator=source.values();const result=iterator.next();return result.value();}",
    &[("function run", "result.value()", &["function chosen"])]
);
// Contract: [I56](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i56)
// A closed, unused mapper helper retains the source callback without consuming.
#[test]
fn i56_js_unused_mapper_helper_keeps_callback_reference() {
    iterator_creation("js", true);
}
// Contract: [I56](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i56)
#[test]
fn i56_ts_unused_mapper_helper_keeps_callback_reference() {
    iterator_creation("ts", true);
}
// Contract: [I56](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i56)
// The returned helper's next, rather than its creation, invokes the mapper.
hook_case!(
    i56_js_consumed_mapper_helper_target,
    i56_ts_consumed_mapper_helper_target,
    "function selected(value,index){return value;}function decoy(){}const source=[1].values();const helper=source.map(selected);",
    "helper.next()",
    "%IteratorHelperPrototype%.next",
    &["function selected"]
);
// Contract: [I57](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i57)
// Limit coercion happens during take creation; underlying next/return do not.
hook_case!(
    i57_js_take_creation_coerces_limit_without_step,
    i57_ts_take_creation_coerces_limit_without_step,
    "const source=Iterator.from({next:function advance(){return {done:false,value:1};},return:function close(){return {done:true};}});const limit={valueOf:function convert(){return 1;}};",
    "source.take(limit)",
    "Iterator.prototype.take",
    &["function convert"]
);
// Contract: [I57](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i57)
// Consuming take(0) closes without stepping. No exact execution count is claimed.
hook_case!(
    i57_js_take_zero_consumption_closes_without_next,
    i57_ts_take_zero_consumption_closes_without_next,
    "const source=Iterator.from({next:function advance(){return {done:false,value:1};},return:function close(){return {done:true};}});const helper=source.take(0);",
    "helper.next()",
    "%IteratorHelperPrototype%.next",
    &["function close"]
);
// Contract: [I57](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i57)
hook_case!(
    i57_js_drop_consumption_steps_source,
    i57_ts_drop_consumption_steps_source,
    "const source=Iterator.from({next:function advance(){return {done:false,value:1};},return:function close(){return {done:true};}});const helper=source.drop(1);",
    "helper.next()",
    "%IteratorHelperPrototype%.next",
    &["function advance"]
);
// Contract: [I58](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i58)
// A terminal predicate consumer invokes its source predicate and applicable close.
hook_case!(
    i58_js_some_predicate_and_short_circuit_close,
    i58_ts_some_predicate_and_short_circuit_close,
    "function selected(value,index){return true;}function decoy(){}const source=Iterator.from({next:function advance(){return {done:false,value:1};},return:function close(){return {done:true};}});",
    "source.some(selected)",
    "Iterator.prototype.some",
    &["function advance", "function selected", "function close"]
);
// Contract: [I58](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i58)
// Source callback result reaches the terminal reduction result; input functions
// are data until the explicit held() invocation.
flow_case!(
    i58_js_reduce_result_source_callable,
    i58_ts_reduce_result_source_callable,
    "function chosen(){}function select(accumulator,value){return value;}const iterator=[chosen].values();function run(){const held=iterator.reduce(select,undefined);return held();}",
    &[("function run", "held()", &["function chosen"])]
);
// Contract: [I58](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i58)
flow_case!(
    i58_js_to_array_element_source_callable,
    i58_ts_to_array_element_source_callable,
    "function chosen(){}const iterator=[chosen].values();function run(){const result=iterator.toArray();return result[0]();}",
    &[("function run", "result[0]()", &["function chosen"])]
);
// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
// All four combinators consume the actual source iterator. Callable elements are
// stored values, not arbitrary callbacks. Settlement order/winners remain unknown.
hook_case!(
    i63_js_all_iterator_not_element_call,
    i63_ts_all_iterator_not_element_call,
    "function stored(){}const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:stored};}};}};",
    "Promise.all(source)",
    "Promise.all",
    &["function acquire", "function advance"]
);
// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
hook_case!(
    i63_js_all_settled_iterator_not_element_call,
    i63_ts_all_settled_iterator_not_element_call,
    "function stored(){}const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:stored};}};}};",
    "Promise.allSettled(source)",
    "Promise.allSettled",
    &["function acquire", "function advance"]
);
// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
hook_case!(
    i63_js_any_iterator_not_element_call,
    i63_ts_any_iterator_not_element_call,
    "function stored(){}const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:stored};}};}};",
    "Promise.any(source)",
    "Promise.any",
    &["function acquire", "function advance"]
);
// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
hook_case!(
    i63_js_race_iterator_not_element_call,
    i63_ts_race_iterator_not_element_call,
    "function stored(){}const source={[Symbol.iterator]:function acquire(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:stored};}};}};",
    "Promise.race(source)",
    "Promise.race",
    &["function acquire", "function advance"]
);
