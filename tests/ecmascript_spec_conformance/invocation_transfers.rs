//! Intrinsic invocation adapters must retain source actual/receiver/result roles.
use super::flow_support::Native;
fn adapted(ext: &str, form: &str) {
    let expression = match form {
        "call" => "selected.call(receiver,left,right)",
        "apply" => "selected.apply(receiver,[left,right])",
        "reflect" => "Reflect.apply(selected,receiver,[left,right])",
        "bind" => "selected.bind(receiver,left)(right)",
        "double_bind" => "selected.bind(receiver,left).bind(ignored)(right)",
        _ => unreachable!(),
    };
    let source = format!(
        "function selected(first,second){{void this;return second;}}function run(){{const receiver={{receiver:1}};const ignored={{ignored:2}};const left={{left:3}};const right={{right:4}};const result={expression};return result;}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let receiver = native.expression(run, "{receiver:1}");
    let ignored = native.expression(run, "{ignored:2}");
    let left = native.expression(run, "{left:3}");
    let right = native.expression(run, "{right:4}");
    let query = native.origins(&[receiver, ignored, left, right]);
    Native::assert_origins(&query, native.formal(selected, "first"), &[left]);
    Native::assert_origins(&query, native.formal(selected, "second"), &[right]);
    Native::assert_origins(&query, native.formal(selected, "this"), &[receiver]);
    Native::assert_origins(&query, native.expression(run, "result"), &[right]);
}
fn custom_recipient(ext: &str) {
    let source = "function selected(value){return value;}function recipient(callback,input){return callback(input);}function run(){const input={input:1};const result=recipient(selected,input);return result;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let input = native.expression(run, "{input:1}");
    let query = native.origins(&[input]);
    Native::assert_origins(&query, native.formal(selected, "value"), &[input]);
    Native::assert_origins(&query, native.expression(run, "result"), &[input]);
    // Positive formal and returned-value dependencies require actual callback invocation,
    // unlike opaque registration. Expected callback IDs never enter analysis inputs.
}

// Contract: [C6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c6)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c6_js_call_receiver_actual_and_result_transfers() {
    adapted("js", "call");
}

// Contract: [C7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c7)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c7_js_apply_receiver_actual_and_result_transfers() {
    adapted("js", "apply");
}

// Contract: [C17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c17_js_reflect_receiver_actual_and_result_transfers() {
    adapted("js", "reflect");
}

// Contract: [C9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c9)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c9_js_bind_receiver_actual_and_result_transfers() {
    adapted("js", "bind");
}

// Contract: [C9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c9)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c9_js_double_bind_receiver_actual_and_result_transfers() {
    adapted("js", "double_bind");
}

// Contract: [C15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c15)
// Contract: [C19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c19)
#[test]
fn c15_js_custom_recipient_callback_input_and_return_flow() {
    custom_recipient("js");
}

// Contract: [C6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c6)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c6_ts_call_receiver_actual_and_result_transfers() {
    adapted("ts", "call");
}

// Contract: [C7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c7)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c7_ts_apply_receiver_actual_and_result_transfers() {
    adapted("ts", "apply");
}

// Contract: [C17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c17_ts_reflect_receiver_actual_and_result_transfers() {
    adapted("ts", "reflect");
}

// Contract: [C9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c9)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c9_ts_bind_receiver_actual_and_result_transfers() {
    adapted("ts", "bind");
}

// Contract: [C9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c9)
// Layer: source-discovered actual/formal, receiver and return origins.
#[test]
fn c9_ts_double_bind_receiver_actual_and_result_transfers() {
    adapted("ts", "double_bind");
}

// Contract: [C15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c15)
// Contract: [C19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c19)
#[test]
fn c15_ts_custom_recipient_callback_input_and_return_flow() {
    custom_recipient("ts");
}
