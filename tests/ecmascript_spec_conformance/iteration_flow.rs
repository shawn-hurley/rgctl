//! Protocol endpoints and native yield/await values supplement iteration flow.
//! No source graph of abstract iterator machinery is required.
use super::{
    flow_support::{Native, flow_case},
    support::dual_case,
};
use rgctl_analysis::operands::ExpressionKind;
// Contract: [F13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f13)
// Layer: source-derived value/callable flow. A one-element array's for-of value
// can be callable; this uses actual iteration lowering rather than supplied targets.
flow_case!(
    f13_js_for_of_element_callable_origin,
    f13_ts_for_of_element_callable_origin,
    "function chosen(){}function run(){const values=[chosen];for(const value of values){value();}}",
    &[("function run", "value()", &["function chosen"])]
);
// Contract: [F13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f13)
// Contract: [O25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o25)
// For-in enumerates keys without reading ordinary getter values or acquiring
// Symbol.iterator. Generated key-value provenance needs a derived-value model;
// noncallability of the source array would not prove the type of those keys.
dual_case!(
    f13_js_for_in_does_not_read_values_or_iterate,
    f13_ts_for_in_does_not_read_values_or_iterate,
    "const source={get value(){return 1;},[Symbol.iterator]:function unused(){return {next(){return {done:true};}};}};function run(){for(const key in source){}}",
    &[("function run", &[])]
);
// Contract: [F13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f13)
// Contract: [O25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o25)
// A proven proxy exposes own-key/descriptor hooks during for-in enumeration;
// the value get trap is excluded because this loop never reads source[key].
dual_case!(
    f13_js_for_in_proxy_keys_not_values,
    f13_ts_for_in_proxy_keys_not_values,
    "const source=new Proxy({value:1},{ownKeys:function keys(){return ['value'];},getOwnPropertyDescriptor:function descriptor(){return {enumerable:true,configurable:true,value:1};},get:function getValue(){return 1;}});function run(){for(const key in source){}}",
    &[("function run", &["function keys", "function descriptor"])]
);
// Contract: [F17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f17)
// Layer: base implicit source hooks. Empty async iteration acquires and steps
// its async iterator without invoking unrelated return hooks on normal exhaustion.
dual_case!(
    f17_js_async_iteration_source_hooks,
    f17_ts_async_iteration_source_hooks,
    "const source={[Symbol.asyncIterator]:function acquire(){return {next:async function advance(){return {done:true};},return:async function close(){return {done:true};}};}};async function run(){for await(const value of source){}}",
    &[("function run", &["function acquire", "function advance"])]
);
// Contract: [F25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f25)
// Layer: base sync fallback hooks only. The async-from-sync wrapper is not a
// fabricated source function. Awaited value/completion adaptation remains open.
dual_case!(
    f25_js_async_iteration_sync_fallback_hooks,
    f25_ts_async_iteration_sync_fallback_hooks,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {done:true};},return:function close(){return {done:true};}};}};async function run(){for await(const value of source){}}",
    &[("function run", &["function acquire", "function advance"])]
);
fn async_yield(ext: &str) {
    let source = "async function* run(input){yield await input;return 0;}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function* run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert!(
        facts.generator,
        "async generator body is identified as such"
    );
    assert_eq!(
        facts.yields.len(),
        1,
        "one source yield, distinct from terminal return"
    );
    let awaited = native.expression(run, "await input");
    let expression = &facts.expressions[awaited.expression.0 as usize];
    assert_eq!(expression.kind, ExpressionKind::AwaitedValue);
    // Select the body read, independently of the distinct parameter-entry value.
    let inputs: Vec<_> = facts
        .expressions
        .iter()
        .enumerate()
        .filter(|(_, operand)| {
            matches!(operand.kind, ExpressionKind::Name(name)
                if facts.operand_name(name) == Some("input"))
        })
        .map(|(index, _)| rgctl_analysis::operands::ExpressionId(index as u32))
        .collect();
    assert_eq!(inputs.len(), 1, "one body read of input");
    assert_eq!(
        expression.inputs.slice(&facts.inputs).unwrap(),
        &[inputs[0]]
    );
    let zero = native.expression(run, "0");
    assert!(
        facts.returns.iter().any(|r| r
            .values
            .slice(&facts.inputs)
            .unwrap()
            .contains(&zero.expression)),
        "terminal return retains its own source value"
    );
}
// Contract: [F17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f17)
// Contract: [I67](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i67)
// Layer: native generator/yield/await/return records. Resume queues, promise
// settlement, and injected abrupt completions remain separate requirements.
#[test]
fn f17_js_async_generator_await_and_terminal_return_operands() {
    async_yield("js");
}
// Contract: [F17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f17)
// Contract: [I67](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i67)
#[test]
fn f17_ts_async_generator_await_and_terminal_return_operands() {
    async_yield("ts");
}
