//! Library callbacks require actual value transfers as well as call endpoints.
//! Seeds label existing source values; they do not supply callback targets.
use super::flow_support::Native;
use rgctl_graph::schema::NodeType;
fn map_roles(ext: &str, receiver_role: bool) {
    let file = format!("case.{ext}");
    let source = "const item={element:1};const receiver={receiver:2};function selected(value,index,source){void this;return value;}function run(){const input=[item];return input.map(selected,receiver);}";
    let native = Native::build(ext, source);
    let module = native
        .graph
        .nodes
        .iter()
        .find(|n| {
            n.node_type == NodeType::File
                && n.file_path.as_deref() == native.graph.root.join(&file).to_str()
        })
        .unwrap()
        .id;
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let item = native.expression(module, "{element:1}");
    let receiver = native.expression(module, "{receiver:2}");
    let input = native.expression(run, "[item]");
    let query = native.origins(&[item, receiver, input]);
    if receiver_role {
        Native::assert_origins(&query, native.formal(selected, "this"), &[receiver]);
    } else {
        Native::assert_origins(&query, native.formal(selected, "value"), &[item]);
        Native::assert_origins(&query, native.formal(selected, "source"), &[input]);
    }
    // A generated numeric index is not a source literal seed. These tests do
    // not certify the index value from an empty explicit-origin projection.
}
fn reduce_roles(ext: &str) {
    let file = format!("case.{ext}");
    let source = "const item={element:1};const initial={initial:2};function selected(accumulator,value,index,source){return accumulator;}function run(){const input=[item];const result=input.reduce(selected,initial);return result;}";
    let native = Native::build(ext, source);
    let module = native
        .graph
        .nodes
        .iter()
        .find(|n| {
            n.node_type == NodeType::File
                && n.file_path.as_deref() == native.graph.root.join(&file).to_str()
        })
        .unwrap()
        .id;
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let item = native.expression(module, "{element:1}");
    let initial = native.expression(module, "{initial:2}");
    let input = native.expression(run, "[item]");
    let query = native.origins(&[item, initial, input]);
    Native::assert_origins(&query, native.formal(selected, "accumulator"), &[initial]);
    Native::assert_origins(&query, native.formal(selected, "value"), &[item]);
    Native::assert_origins(&query, native.formal(selected, "source"), &[input]);
    Native::assert_origins(&query, native.expression(run, "result"), &[initial]);
    // Returning the accumulator unchanged keeps this singleton fixture exact
    // even under merged possible origins; no iteration-state model is assumed.
}

// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Layer: actual native callback formal/result origins; distinct source value roles.
#[test]
fn i27_js_map_element_and_source_roles() {
    map_roles("js", false);
}

// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Layer: actual native callback formal/result origins; distinct source value roles.
#[test]
fn i27_js_map_ordinary_callback_this_arg() {
    map_roles("js", true);
}

// Contract: [I32](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i32)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Layer: actual native callback formal/result origins; distinct source value roles.
#[test]
fn i32_js_reduce_accumulator_element_and_result_roles() {
    reduce_roles("js");
}

// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Layer: actual native callback formal/result origins; distinct source value roles.
#[test]
fn i27_ts_map_element_and_source_roles() {
    map_roles("ts", false);
}

// Contract: [I27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Layer: actual native callback formal/result origins; distinct source value roles.
#[test]
fn i27_ts_map_ordinary_callback_this_arg() {
    map_roles("ts", true);
}

// Contract: [I32](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i32)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Layer: actual native callback formal/result origins; distinct source value roles.
#[test]
fn i32_ts_reduce_accumulator_element_and_result_roles() {
    reduce_roles("ts");
}
