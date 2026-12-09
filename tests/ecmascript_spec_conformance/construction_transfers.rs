//! Construction dependencies use native operands and source-derived targets.
//! No guessed bind/call/apply convention or expected target enters analysis inputs.
use super::flow_support::Native;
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
fn bound_prefix(ext: &str) {
    let source = "const first={prefix:1};const boundThis={ignored:2};function Item(left,right){void this;}const Bound=Item.bind(boundThis,first);function run(){const second={actual:3};return new Bound(second);}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let item = native.function(&file, "function Item");
    let run = native.function(&file, "function run");
    let prefix = native.expression(module(&native, &file), "{prefix:1}");
    let actual = native.expression(run, "{actual:3}");
    let ignored = native.expression(module(&native, &file), "{ignored:2}");
    let query = native.origins(&[prefix, actual, ignored]);
    Native::assert_origins(&query, native.formal(item, "left"), &[prefix]);
    Native::assert_origins(&query, native.formal(item, "right"), &[actual]);
}
fn super_arguments(ext: &str) {
    let source = "class Base{constructor(left,right){}}class Derived extends Base{constructor(first,second){super(second,first);}}function run(){const first={first:1};const second={second:2};return new Derived(first,second);}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let base = native.function(&file, "constructor(left,right)");
    let derived = native.function(&file, "constructor(first,second)");
    let first = native.expression(run, "{first:1}");
    let second = native.expression(run, "{second:2}");
    let query = native.origins(&[first, second]);
    Native::assert_origins(&query, native.formal(derived, "first"), &[first]);
    Native::assert_origins(&query, native.formal(derived, "second"), &[second]);
    Native::assert_origins(&query, native.formal(base, "left"), &[second]);
    Native::assert_origins(&query, native.formal(base, "right"), &[first]);
}
fn reflect_actual(ext: &str) {
    let source = "function Executed(value){}function Other(value){}function run(){const actual={actual:1};const result=Reflect.construct(Executed,[actual],Other);return result;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let executed = native.function(&file, "function Executed");
    let other = native.function(&file, "function Other");
    let actual = native.expression(run, "{actual:1}");
    let query = native.origins(&[actual]);
    Native::assert_origins(&query, native.formal(executed, "value"), &[actual]);
    assert!(
        !query
            .labeled_origins(native.formal(other, "value"))
            .contains(&(actual.function, actual.expression.0)),
        "newTarget is not invoked with the target's argument list"
    );
}

// Contract: [C10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c10)
// Layer: actual/formal origins; source target discovery remains part of the observation.
#[test]
fn c10_js_bound_prefix_formals() {
    bound_prefix("js");
}

// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
// Layer: actual/formal origins; source target discovery remains part of the observation.
#[test]
fn o18_js_super_reordered_actual_formals() {
    super_arguments("js");
}

// Contract: [C18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c18)
// Layer: actual/formal origins; source target discovery remains part of the observation.
#[test]
fn c18_js_reflect_actual_not_new_target() {
    reflect_actual("js");
}

// Contract: [C10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c10)
// Layer: actual/formal origins; source target discovery remains part of the observation.
#[test]
fn c10_ts_bound_prefix_formals() {
    bound_prefix("ts");
}

// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
// Layer: actual/formal origins; source target discovery remains part of the observation.
#[test]
fn o18_ts_super_reordered_actual_formals() {
    super_arguments("ts");
}

// Contract: [C18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c18)
// Layer: actual/formal origins; source target discovery remains part of the observation.
#[test]
fn c18_ts_reflect_actual_not_new_target() {
    reflect_actual("ts");
}
