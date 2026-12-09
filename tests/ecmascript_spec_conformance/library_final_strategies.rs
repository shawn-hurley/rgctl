//! Container/value boundaries and consumer composition, without runtime state.
use super::{
    flow_support::{Native, flow_case},
    support::dual_case,
};
use rgctl_analysis::operands::ExpressionKind;
fn fresh_map(ext: &str) {
    let source = "function chosen(){}function selected(value){return value;}function run(){const input=[chosen];const result=input.map(selected);return result;}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let input = native.expression(run, "[chosen]");
    let result = native.expression(run, "input.map(selected)");
    let query = native.origins(&[input, result]);
    Native::assert_origins(&query, native.expression(run, "result"), &[result]);
}
fn no_callback_result_alias(ext: &str, kind: &str) {
    let (setup, expression, api) = match kind {
        "map" => (
            "const receiver=new Map([[1,2]]);",
            "receiver.forEach(selected)",
            "Map.prototype.forEach",
        ),
        "set" => (
            "const receiver=new Set([1]);",
            "receiver.forEach(selected)",
            "Set.prototype.forEach",
        ),
        "promise" => ("", "new Promise(selected)", "Promise"),
        _ => unreachable!(),
    };
    let source = format!(
        "function wrong(){{}}function selected(){{return wrong;}}{setup}function run(){{const result={expression};return result;}}"
    );
    let native = Native::build(ext, &source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    native.graph.source_calls(
        native.graph.standard(api),
        &[native.graph.declaration(&file, "function selected")],
    );
    let result = native.expression(run, expression);
    let query = native.origins(&[result]);
    let returned = native.expression(run, "result");
    Native::assert_origins(&query, returned, &[result]);
    let origins = query.origins(returned);
    let wrong = native.function(&file, "function wrong");
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == wrong && origins.contains(&c.origin)),
        "discarded callback return cannot become operation result"
    );
}
fn typed_numeric_output(ext: &str, constructor: bool) {
    let source = if constructor {
        "function wrong(){}const input=new Uint8Array([1]);input[Symbol.iterator]=function unused(){throw 1;};function run(){const result=new Uint8Array(input);return result[0];}"
    } else {
        "function wrong(){}function selected(value){return wrong;}function run(){const result=new Uint8Array([1]).map(selected);return result[0];}"
    };
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    if constructor {
        native
            .graph
            .source_calls(native.graph.declaration(&file, "function run"), &[]);
        native
            .graph
            .source_calls(native.graph.standard("Uint8Array"), &[]);
    } else {
        native.graph.source_calls(
            native.graph.standard("%TypedArray%.prototype.map"),
            &[native.graph.declaration(&file, "function selected")],
        );
    }
    let returned = native.expression(run, "result[0]");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let record = &facts.expressions[returned.expression.0 as usize];
    assert_eq!(record.kind, ExpressionKind::Element);
    assert!(
        !record.inputs.slice(&facts.inputs).unwrap().is_empty(),
        "numeric element keeps source container dependency"
    );
    let query = native.origins(&[]);
    let wrong = native.function(&file, "function wrong");
    let origins = query.origins(returned);
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == wrong && origins.contains(&c.origin)),
        "numeric typed storage is not a callable object alias"
    );
}
fn iterator_from_identity(ext: &str) {
    let source = "function* source(){yield 1;}function run(){const iterator=source();const result=Iterator.from(iterator);return result;}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let input = native.expression(run, "source()");
    let output = native.expression(run, "Iterator.from(iterator)");
    let query = native.origins(&[input, output]);
    Native::assert_origin_bounds(
        &query,
        native.expression(run, "result"),
        &[input],
        &[input, output],
    );
}
// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
#[test]
fn i27_js_map_fresh_result_container() {
    fresh_map("js");
}
#[test]
fn i27_ts_map_fresh_result_container() {
    fresh_map("ts");
}
// Contract: [I44](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i44)
#[test]
fn i44_js_map_foreach_discards_callback_return() {
    no_callback_result_alias("js", "map");
}
#[test]
fn i44_ts_map_foreach_discards_callback_return() {
    no_callback_result_alias("ts", "map");
}
#[test]
fn i44_js_set_foreach_discards_callback_return() {
    no_callback_result_alias("js", "set");
}
#[test]
fn i44_ts_set_foreach_discards_callback_return() {
    no_callback_result_alias("ts", "set");
}
// Contract: [I59](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i59)
#[test]
fn i59_js_executor_return_is_not_promise_result() {
    no_callback_result_alias("js", "promise");
}
#[test]
fn i59_ts_executor_return_is_not_promise_result() {
    no_callback_result_alias("ts", "promise");
}
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
#[test]
fn i40_js_typed_map_numeric_storage_not_callable_alias() {
    typed_numeric_output("js", false);
}
#[test]
fn i40_ts_typed_map_numeric_storage_not_callable_alias() {
    typed_numeric_output("ts", false);
}
#[test]
fn i40_js_typed_source_copy_does_not_use_user_iterator() {
    typed_numeric_output("js", true);
}
#[test]
fn i40_ts_typed_source_copy_does_not_use_user_iterator() {
    typed_numeric_output("ts", true);
}
// Contract: [I55](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i55)
#[test]
fn i55_js_iterator_from_preserves_proven_iterator_identity() {
    iterator_from_identity("js");
}
#[test]
fn i55_ts_iterator_from_preserves_proven_iterator_identity() {
    iterator_from_identity("ts");
}

// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    i54_js_call_spread_protocol_adapter,
    i54_ts_call_spread_protocol_adapter,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {get done(){return true;},get value(){return 1;}};},return:function close(){return {done:true};}};}};function sink(){}function run(){return sink(...source);}",
    &[(
        "function run",
        &[
            "function acquire",
            "function advance",
            "get done",
            "function sink"
        ]
    )]
);

// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    i54_js_array_spread_protocol_adapter,
    i54_ts_array_spread_protocol_adapter,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {get done(){return true;},get value(){return 1;}};},return:function close(){return {done:true};}};}};function run(){return [...source];}",
    &[(
        "function run",
        &["function acquire", "function advance", "get done"]
    )]
);

// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    i54_js_array_destructure_protocol_adapter,
    i54_ts_array_destructure_protocol_adapter,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {get done(){return false;},get value(){return 1;}};},return:function close(){return {done:true};}};}};function run(){const [held]=source;return held;}",
    &[(
        "function run",
        &[
            "function acquire",
            "function advance",
            "get done",
            "get value",
            "function close"
        ]
    )]
);

// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    i54_js_yield_delegate_protocol_adapter,
    i54_ts_yield_delegate_protocol_adapter,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {get done(){return true;},get value(){return 1;}};},return:function close(){return {done:true};}};}};function* run(){yield* source;}",
    &[(
        "function* run",
        &[
            "function acquire",
            "function advance",
            "get done",
            "get value"
        ]
    )]
);

// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
flow_case!(
    i27_js_map_stores_callback_result,
    i27_ts_map_stores_callback_result,
    "function chosen(){}function wrong(){}function selected(){return chosen;}function run(){const result=[wrong].map(selected);return result[0]();}",
    &[("function run", "result[0]()", &["function chosen"])]
);

// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
// Revocation closure is runtime-created; retain its real member use/site without
// inventing a source body or replaying the proxy's later revoked state.
fn revocation_use(ext: &str) {
    let source = "function actual(){}function revoke(){}function run(){const record=Proxy.revocable(actual,{});return record.revoke();}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let calls: Vec<_> = facts
        .calls
        .iter()
        .filter(|call| {
            source.get(call.span.start as usize..call.span.end as usize) == Some("record.revoke()")
        })
        .collect();
    assert_eq!(calls.len(), 1);
    let call = calls[0];
    assert!(call.arguments.slice(&facts.arguments).unwrap().is_empty());
    assert!(
        matches!(facts.expressions[call.callee.0 as usize].kind,ExpressionKind::Member(name) if facts.operand_name(name)==Some("revoke"))
    );
    let receiver = call.receiver.expect("actual revocation member receiver");
    let creation = native.expression(run, "Proxy.revocable(actual,{})");
    let origins = native.origins(&[creation]);
    Native::assert_origins(
        &origins,
        rgctl_analysis::call_bindings::ValueRef {
            function: run,
            expression: receiver,
        },
        &[creation],
    );
    let decoy = native.function(&file, "function revoke");
    assert!(
        !native
            .graph
            .at_site(&file, call.span.start as usize, call.span.end as usize)
            .edges
            .iter()
            .any(|edge| edge.edge_type == rgctl_graph::schema::EdgeType::Calls && edge.to == decoy),
        "same-name source declaration cannot impersonate runtime revocation closure"
    );
}
// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
#[test]
fn i69_js_revocable_revoke_member_use() {
    revocation_use("js");
}
#[test]
fn i69_ts_revocable_revoke_member_use() {
    revocation_use("ts");
}

// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [O28](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o28)
// A single Number creates length in Array, but is an element in Array.of.
// Track the actual source argument; no arithmetic or heap execution is needed.
fn array_number_role(ext: &str, of: bool) {
    let operation = if of {
        "Array.of(length)"
    } else {
        "new Array(length)"
    };
    let source =
        format!("function run(){{const length=3;const result={operation};return result[0];}}");
    let native = Native::build(ext, &source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let length = native.expression(run, "3");
    let output = native.expression(run, operation);
    let query = native.origins(&[length, output]);
    let facts = &native.icfg.function_cfgs[&run].operands;
    let calls: Vec<_> = facts
        .calls
        .iter()
        .filter(|call| {
            source.get(call.span.start as usize..call.span.end as usize) == Some(operation)
        })
        .collect();
    assert_eq!(calls.len(), 1);
    let arguments = calls[0].arguments.slice(&facts.arguments).unwrap();
    assert_eq!(arguments.len(), 1);
    Native::assert_origins(
        &query,
        rgctl_analysis::call_bindings::ValueRef {
            function: run,
            expression: arguments[0].value,
        },
        &[length],
    );
    let read = native.expression(run, "result[0]");
    let inputs = facts.expressions[read.expression.0 as usize]
        .inputs
        .slice(&facts.inputs)
        .unwrap();
    assert_eq!(inputs.len(), 2);
    Native::assert_origins(
        &query,
        rgctl_analysis::call_bindings::ValueRef {
            function: run,
            expression: inputs[0],
        },
        &[output],
    );
    if of {
        Native::assert_origins(&query, read, &[length]);
    } else {
        assert!(
            !query
                .labeled_origins(read)
                .contains(&(length.function, length.expression.0)),
            "length argument is not a stored element"
        );
    }
}
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
#[test]
fn i36_js_array_single_number_is_length() {
    array_number_role("js", false);
}
#[test]
fn i36_ts_array_single_number_is_length() {
    array_number_role("ts", false);
}
#[test]
fn i36_js_array_of_single_number_is_element() {
    array_number_role("js", true);
}
#[test]
fn i36_ts_array_of_single_number_is_element() {
    array_number_role("ts", true);
}
