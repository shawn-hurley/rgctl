//! Distinct object capability, key, and masking semantic branches.
use super::{flow_support::flow_case, support::dual_case};

// Contract: [O4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o4)
dual_case!(
    o4_js_own_data_masks_inherited_method,
    o4_ts_own_data_masks_inherited_method,
    "class Base{step(){}}class Item extends Base{step=0;}const item=new Item();function run(){item.step();}",
    &[("function run", &[])]
);

// Contract: [O17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17)
#[test]
fn o17_js_concise_method_not_constructible() {
    super::objects::invalid_capability(
        "js",
        "const object={chosen(){}};function run(){return new object.chosen();}",
    );
}
// Contract: [O17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17)
#[test]
fn o17_ts_concise_method_not_constructible() {
    super::objects::invalid_capability(
        "ts",
        "const object={chosen(){}};function run(){return new object.chosen();}",
    );
}

// Contract: [O17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17)
#[test]
fn o17_js_generator_not_constructible() {
    super::objects::invalid_capability(
        "js",
        "function* chosen(){}function run(){return new chosen();}",
    );
}
// Contract: [O17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17)
#[test]
fn o17_ts_generator_not_constructible() {
    super::objects::invalid_capability(
        "ts",
        "function* chosen(){}function run(){return new chosen();}",
    );
}

// Contract: [O17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17)
#[test]
fn o17_js_async_not_constructible() {
    super::objects::invalid_capability(
        "js",
        "async function chosen(){}function run(){return new chosen();}",
    );
}
// Contract: [O17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17)
#[test]
fn o17_ts_async_not_constructible() {
    super::objects::invalid_capability(
        "ts",
        "async function chosen(){}function run(){return new chosen();}",
    );
}

// Contract: [O21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o21)
dual_case!(
    o21_js_registered_symbol_same_key,
    o21_ts_registered_symbol_same_key,
    "const one=Symbol.for('step');const two=Symbol.for('step');const object={[one]:function actual(){}};function run(){return object[two]();}",
    &[("function run", &["function actual"])]
);

// Contract: [O22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o22)
dual_case!(
    o22_js_proto_shorthand_is_ordinary,
    o22_ts_proto_shorthand_is_ordinary,
    "const __proto__=function actual(){};const object={__proto__};function run(){return object.__proto__();}",
    &[("function run", &["function actual"])]
);

// Contract: [O22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o22)
dual_case!(
    o22_js_proto_method_is_ordinary,
    o22_ts_proto_method_is_ordinary,
    "const object={__proto__(){}};function run(){return object.__proto__();}",
    &[("function run", &["__proto__(){"])]
);

// Contract: [O26](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o26)
dual_case!(
    o26_js_ordinary_instanceof_not_constructor_call,
    o26_ts_ordinary_instanceof_not_constructor_call,
    "class Item{}const value={};function run(){return value instanceof Item;}",
    &[("function run", &[])]
);

// Contract: [O8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o8)
// Layer: source-derived value/receiver target flow, not a supplied callee.
flow_case!(
    o8_js_primitive_return_keeps_instance_method,
    o8_ts_primitive_return_keeps_instance_method,
    "class Item{constructor(){return 0;}step(){return 1;}}function run(){const item=new Item();return item.step();}",
    &[("function run", "item.step()", &["step(){"])]
);

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: source-derived value/receiver target flow, not a supplied callee.
flow_case!(
    o9_js_static_initializer_result_callable,
    o9_ts_static_initializer_result_callable,
    "function chosen(){}function initialize(){return chosen;}class Item{static value=initialize();}function run(){return Item.value();}",
    &[("function run", "Item.value()", &["function chosen"])]
);

// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
// Layer: source-derived value/receiver target flow, not a supplied callee.
flow_case!(
    o10_js_instance_initializer_result_callable,
    o10_ts_instance_initializer_result_callable,
    "function chosen(){}function initialize(){return chosen;}class Item{value=initialize();}function run(){const item=new Item();return item.value();}",
    &[("function run", "item.value()", &["function chosen"])]
);

// Contract: [O11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11)
// Layer: source-derived value/receiver target flow, not a supplied callee.
flow_case!(
    o11_js_getter_result_callable,
    o11_ts_getter_result_callable,
    "function chosen(){}class Item{get value(){return chosen;}}const item=new Item();function run(){const held=item.value;return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [O15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o15)
// Layer: source-derived value/receiver target flow, not a supplied callee.
flow_case!(
    o15_js_object_spread_callable_value,
    o15_ts_object_spread_callable_value,
    "function chosen(){}const first={value:chosen};function run(){const object={...first};return object.value();}",
    &[("function run", "object.value()", &["function chosen"])]
);
