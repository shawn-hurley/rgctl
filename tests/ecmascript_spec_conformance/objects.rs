//! Source-to-final-graph object selection and implicit source-code hooks.
//! Receiver/value/descriptor effects not asserted here remain separate obligations.
use super::support::dual_case;

// Contract: [O2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o2)
// Exact instance/static source methods despite equal simple names.
dual_case!(
    o2_js_instance_static,
    o2_ts_instance_static,
    "class Item {step(){return 1;} static step(){return 2;}} const item=new Item(); function instance(){item.step();} function statics(){Item.step();}",
    &[
        ("function instance", &["step(){return 1"]),
        ("function statics", &["static step"])
    ]
);
// Contract: [O4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o4)
// Inherited method belongs to its real defining ancestor.
dual_case!(
    o4_js_inherited_method,
    o4_ts_inherited_method,
    "class Base {step(){return 1;}} class Item extends Base {} class Decoy {step(){return 2;}} const item=new Item(); function run(){item.step();}",
    &[("function run", &["step(){return 1"])]
);
// Contract: [O6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o6)
// super retains the defining method's home object rather than a simple-name peer.
dual_case!(
    o6_js_super_method,
    o6_ts_super_method,
    "class Base {step(){return 1;}} class Item extends Base {step(){return super.step();}} class Decoy {step(){return 2;}}",
    &[("step(){return super", &["step(){return 1"])]
);
// Contract: [O11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11)
// Read invokes the getter; write invokes the setter; neither is a method-name guess.
dual_case!(
    o11_js_getter_read,
    o11_ts_getter_read,
    "class Item {get value(){return 1;}} const item=new Item(); function value(){} function run(){return item.value;}",
    &[("function run", &["get value"])]
);
dual_case!(
    o11_js_setter_write,
    o11_ts_setter_write,
    "class Item {set value(v){}} const item=new Item(); function value(){} function run(){item.value=1;}",
    &[("function run", &["set value"])]
);
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Constant computed key selects the matching member, excluding the variable's name.
dual_case!(
    o12_js_constant_computed_key,
    o12_ts_constant_computed_key,
    "class Item {step(){return 1;} key(){return 2;}} const item=new Item(); const key='step'; function run(){item[key]();}",
    &[("function run", &["step(){return 1"])]
);
// Contract: [O15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o15)
// Contract: [C3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c3)
// Object literal member values select real source function expressions.
dual_case!(
    o15_js_object_member_value,
    o15_ts_object_member_value,
    "function step(){} const item={step:function actual(){}}; function run(){item.step();}",
    &[("function run", &["function actual"])]
);
// Contract: [O20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o20)
// Equivalent numeric/string ordinary keys identify one proven function-valued slot.
dual_case!(
    o20_js_numeric_property_key,
    o20_ts_numeric_property_key,
    "const item={'1':function actual(){}}; function run(){item[1]();}",
    &[("function run", &["function actual"])]
);
// Contract: [O21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o21)
// Fresh equal-description Symbols are distinct; no spelling-derived target.
dual_case!(
    o21_js_distinct_symbol_keys,
    o21_ts_distinct_symbol_keys,
    "const one=Symbol('step'); const two=Symbol('step'); const item={[one]:function actual(){}}; function run(){item[two]();}",
    &[("function run", &[])]
);
// Contract: [O22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o22)
// Literal prototype setter and computed ordinary __proto__ property are distinct.
dual_case!(
    o22_js_literal_prototype,
    o22_ts_literal_prototype,
    "const base={step:function actual(){}}; const item={__proto__:base}; function run(){item.step();}",
    &[("function run", &["function actual"])]
);
dual_case!(
    o22_js_computed_proto_is_data,
    o22_ts_computed_proto_is_data,
    "function step(){} const base={step:function actual(){}}; const item={['__proto__']:base}; function run(){item.step();}",
    &[("function run", &[])]
);
// Contract: [O26](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o26)
// instanceof invokes a proven hasInstance hook, rather than the class constructor.
dual_case!(
    o26_js_has_instance_hook,
    o26_ts_has_instance_hook,
    "class Item {static [Symbol.hasInstance](value){return true;}} function run(value){return value instanceof Item;}",
    &[("function run", &["static [Symbol.hasInstance]"])]
);
// Contract: [O27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o27)
// Ordinary membership is not a getter read or member invocation.
dual_case!(
    o27_js_in_does_not_read_getter,
    o27_ts_in_does_not_read_getter,
    "class Item {get value(){return 1;}} const item=new Item(); function run(){return 'value' in item;}",
    &[("function run", &[])]
);
// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// A proven Proxy has trap is an implicit source call; its get trap is not selected.
dual_case!(
    o30_js_proxy_has_not_get,
    o30_ts_proxy_has_not_get,
    "const handler={has:function hasTrap(){return true;},get:function getTrap(){return 0;}}; const item=new Proxy({},handler); function run(){return 'value' in item;}",
    &[("function run", &["function hasTrap"])]
);

// Contract: [O7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o7)
// An ordinary function's constructed value retains that Function identity;
// a fabricated Class cannot replace either its Calls or Instantiates endpoint.
fn ordinary_constructor(ext: &str) {
    let file = format!("case.{ext}");
    let graph = super::support::Graph::build(&[(
        &file,
        "function Item(){} function run(){return new Item();}",
    )]);
    let item = graph.declaration(&file, "function Item");
    let run = graph.declaration(&file, "function run");
    assert_eq!(item.node_type, rgctl_graph::schema::NodeType::Function);
    graph.calls(run, &[item]);
    let actual: std::collections::BTreeSet<_> = graph
        .edges
        .iter()
        .filter(|e| e.from == run.id && e.edge_type == rgctl_graph::schema::EdgeType::Instantiates)
        .map(|e| e.to)
        .collect();
    assert_eq!(actual, std::collections::BTreeSet::from([item.id]));
    assert!(
        !graph
            .nodes
            .iter()
            .any(|n| n.node_type == rgctl_graph::schema::NodeType::Class
                && n.name.as_str() == "Item"),
        "no constructor Class wrapper"
    );
}
#[test]
fn o7_js_function_constructor_identity() {
    ordinary_constructor("js");
}
#[test]
fn o7_ts_function_constructor_identity() {
    ordinary_constructor("ts");
}

// Contract: [O17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17)
// Valid ECMAScript syntax with intentionally invalid runtime capability uses.
// TypeScript checks shared extraction semantics, not acceptance by its type checker.
pub(super) fn invalid_capability(ext: &str, source: &str) {
    let file = format!("case.{ext}");
    let graph = super::support::Graph::build(&[(&file, source)]);
    let run = graph.declaration(&file, "function run");
    graph.source_calls(run, &[]);
    assert!(!graph.edges.iter().any(|e|e.from==run.id && e.edge_type==rgctl_graph::schema::EdgeType::Instantiates),"invalid capability cannot instantiate a source target");
}
#[test]
fn o17_js_arrow_not_constructible() {
    invalid_capability(
        "js",
        "const chosen=()=>1; function run(){return new chosen();}",
    );
}
#[test]
fn o17_ts_arrow_not_constructible() {
    invalid_capability(
        "ts",
        "const chosen=()=>1; function run(){return new chosen();}",
    );
}
#[test]
fn o17_js_class_not_callable() {
    invalid_capability("js", "class Item {constructor(){}} function run(){Item();}");
}
#[test]
fn o17_ts_class_not_callable() {
    invalid_capability("ts", "class Item {constructor(){}} function run(){Item();}");
}

fn implicit_constructor_not_source_body(ext: &str) {
    let file = format!("case.{ext}");
    let graph = super::support::Graph::build(&[(
        &file,
        "class Base{}class Child extends Base{}function run(){return new Child();}",
    )]);
    let base = graph.declaration(&file, "class Base");
    let child = graph.declaration(&file, "class Child");
    assert!(graph.edges.iter().any(|e| e.from == child.id
        && e.to == base.id
        && e.edge_type == rgctl_graph::schema::EdgeType::Extends));
    let source_functions: Vec<_> = graph
        .nodes
        .iter()
        .filter(|n| {
            n.node_type == rgctl_graph::schema::NodeType::Function
                && n.file_path.as_deref() == graph.root.join(&file).to_str()
        })
        .collect();
    assert_eq!(
        source_functions.len(),
        1,
        "only source-written run has a function declaration/body"
    );
    assert_eq!(
        source_functions[0].id,
        graph.declaration(&file, "function run").id
    );
}
// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
// Layer: base source identity. Implicit forwarding does not fabricate a source
// constructor body. Forwarding arguments/newTarget/initialization are still open.
#[test]
fn o18_js_default_constructor_has_no_fabricated_source_body() {
    implicit_constructor_not_source_body("js");
}
// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
#[test]
fn o18_ts_default_constructor_has_no_fabricated_source_body() {
    implicit_constructor_not_source_body("ts");
}

// Contract: [O23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o23)
// Layer: lexical private accessor calls. Equal private/public spellings in a
// peer class never substitute for the defining class's getter or setter.
dual_case!(
    o23_js_private_getter_identity,
    o23_ts_private_getter_identity,
    "class Item{get #value(){return 1;}read(){return this.#value;}}class Other{get #value(){return 2;}}function value(){}",
    &[("read(){", &["get #value(){return 1"])]
);
// Contract: [O23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o23)
dual_case!(
    o23_js_private_setter_identity,
    o23_ts_private_setter_identity,
    "class Item{set #value(v){this.stored=v;}write(){this.#value=1;}}class Other{set #value(v){this.other=v;}}function value(){}",
    &[("write(){", &["set #value(v){this.stored"])]
);
// Contract: [O23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o23)
// Contract: [O27](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o27)
// Brand membership does not invoke the private getter. Actual brand outcome
// for an opaque argument remains unknown; no concrete brand-state test is claimed.
dual_case!(
    o23_js_private_in_not_getter_call,
    o23_ts_private_in_not_getter_call,
    "class Item{get #value(){return 1;}has(object){return #value in object;}}",
    &[("has(object)", &[])]
);
