//! TypeScript5.9.3 transform profiles with source-owned runtime implementations.
//! These witnesses observe source calls/value flow, not emitted engine lifecycles.
use super::{flow_support::Native, support::Graph};
use rgctl_graph::schema::EdgeType;
fn classic_jsx(file: &str) {
    let source = "function Component(props){return props;}function factory(type,props,child){return props.value;}function run(){const actual={actual:1};const child={child:2};return <Component value={actual}>{child}factory() Component()</Component>;}";
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","jsx":"react","jsxFactory":"factory","allowJs":true}}"#,
        ),
        (file, source),
    ]);
    graph.calls(
        graph.declaration(file, "function run"),
        &[graph.declaration(file, "function factory")],
    );
    let native = Native::from_graph(graph);
    let run = native.function(file, "function run");
    let factory = native.function(file, "function factory");
    let component = native.function(file, "function Component");
    let actual = native.expression(run, "{actual:1}");
    let child = native.expression(run, "{child:2}");
    let query = native.origins(&[actual, child]);
    let type_origins = query.origins(native.formal(factory, "type"));
    assert!(
        query
            .callable_values
            .iter()
            .any(|c| c.callee == component && type_origins.contains(&c.origin)),
        "component is a supplied type value, not a directly invoked body"
    );
    // Two children (expression and text) occupy distinct source actuals. The
    // first explicit child remains third actual; text does not become a call.
    Native::assert_origins(&query, native.formal(factory, "child"), &[child]);
    Native::assert_origins(&query, native.expression(factory, "props.value"), &[actual]);
}
fn automatic_jsx(file: &str) {
    let source = "function Component(props){return props;}function jsx(){return 0;}function run(){const actual={actual:1};return <Component value={actual}/>;}";
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","moduleResolution":"Bundler","jsx":"react-jsx","jsxImportSource":"runtime","allowJs":true}}"#,
        ),
        (
            "node_modules/runtime/package.json",
            r#"{"name":"runtime","type":"module","exports":{"./jsx-runtime":"./jsx-runtime.js"}}"#,
        ),
        (
            "node_modules/runtime/jsx-runtime.js",
            "export function jsx(type,props){return props.value;}export function jsxs(type,props){return props.children;}",
        ),
        (file, source),
    ]);
    let runtime = "node_modules/runtime/jsx-runtime.js";
    graph.calls(
        graph.declaration(file, "function run"),
        &[graph.declaration(runtime, "function jsx(")],
    );
    let native = Native::from_graph(graph);
    let run = native.function(file, "function run");
    let helper = native.function(runtime, "function jsx(");
    let actual = native.expression(run, "{actual:1}");
    let query = native.origins(&[actual]);
    Native::assert_origins(&query, native.expression(helper, "props.value"), &[actual]);
}
fn decorator_replacement(modern: bool) {
    let profile = if modern {
        r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","experimentalDecorators":false}}"#
    } else {
        r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","experimentalDecorators":true}}"#
    };
    let decorator = if modern {
        "function decorate(value,context){return replacement;}"
    } else {
        "function decorate(target,key,descriptor){return {value:replacement};}"
    };
    let source = format!(
        "function replacement(){{return 1;}}{decorator}function factory(){{return decorate;}}class Item{{@factory() method(){{return 2;}}}}function run(){{const item=new Item();return item.method();}}"
    );
    let (_root, graph) = Graph::project(&[("tsconfig.json", profile), ("case.ts", &source)]);
    let decorate = graph.declaration("case.ts", "function decorate").id;
    let method = graph.declaration("case.ts", "method(){").id;
    let factory = graph.declaration("case.ts", "function factory").id;
    let application: Vec<_> = graph
        .edges
        .iter()
        .filter(|e| e.to == decorate && e.edge_type == EdgeType::Calls)
        .collect();
    assert!(
        !application.is_empty(),
        "factory-returned decorator is actually applied"
    );
    assert!(
        application
            .iter()
            .all(|e| e.from != method && e.from != factory),
        "application belongs to declaration evaluation, not method/factory body"
    );
    let native = Native::from_graph(graph);
    let run = native.function("case.ts", "function run");
    let replacement = native.function("case.ts", "function replacement");
    let query = native.origins(&[]);
    let targets = native.refined_calls(&query, run, Some("item.method()"));
    assert!(
        targets.contains(&replacement),
        "decorator's source replacement reaches member use"
    );
    assert!(
        targets.is_subset(&std::collections::BTreeSet::from([replacement, method])),
        "merged analysis admits original/replacement, no unrelated body"
    );
}
fn parameter_property_define(define: bool) {
    let config = format!(
        r#"{{"compilerOptions":{{"target":"ES2022","module":"ESNext","useDefineForClassFields":{define}}}}}"#
    );
    let source = "class Base{}Object.defineProperty(Base.prototype,'value',{set:function inheritedSetter(value){}});class Item extends Base{constructor(public value:number){super();}}function run(){return new Item(1);}";
    let (_root, graph) = Graph::project(&[("tsconfig.json", &config), ("case.ts", source)]);
    let constructor = graph.declaration("case.ts", "constructor(public");
    let setter = graph.declaration("case.ts", "function inheritedSetter");
    let invokes = graph
        .edges
        .iter()
        .any(|e| e.from == constructor.id && e.to == setter.id && e.edge_type == EdgeType::Calls);
    assert_eq!(
        invokes, !define,
        "define creates an own data field; assignment uses the known inherited setter"
    );
}

// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
#[test]
fn x1_jsx_classic_factory_source_props_and_children() {
    classic_jsx("case.jsx");
}

// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
#[test]
fn x1_jsx_automatic_imported_helper_source_props_and_children() {
    automatic_jsx("case.jsx");
}

// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
#[test]
fn x1_tsx_classic_factory_source_props_and_children() {
    classic_jsx("case.tsx");
}

// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
#[test]
fn x1_tsx_automatic_imported_helper_source_props_and_children() {
    automatic_jsx("case.tsx");
}

// Contract: [X2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x2)
#[test]
fn x2_factory_application_and_method_replacement_source_flow() {
    decorator_replacement(true);
}

// Contract: [X3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x3)
#[test]
fn x3_factory_application_and_method_replacement_source_flow() {
    decorator_replacement(false);
}

// Contract: [TS6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts6)
#[test]
fn ts6_assignment_parameter_property_inherited_setter_effect() {
    parameter_property_define(false);
}

// Contract: [TS6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts6)
#[test]
fn ts6_define_parameter_property_inherited_setter_effect() {
    parameter_property_define(true);
}

// Contract: [X3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x3)
#[test]
fn x3_legacy_parameter_decorator_applied_outside_constructor_body() {
    let source = "function mark(target,key,index){}class Item{constructor(@mark value:number){}}";
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","experimentalDecorators":true}}"#,
        ),
        ("case.ts", source),
    ]);
    let decorator = graph.declaration("case.ts", "function mark");
    let constructor = graph.declaration("case.ts", "constructor(");
    let calls: Vec<_> = graph
        .edges
        .iter()
        .filter(|e| e.to == decorator.id && e.edge_type == EdgeType::Calls)
        .collect();
    assert!(!calls.is_empty());
    assert!(
        calls.iter().all(|e| e.from != constructor.id),
        "parameter decoration happens at class evaluation, not construction body entry"
    );
}

// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
// Two children select jsxs; lowercase tag text never calls an ordinary function
// named div. The runtime helper receives children as element values.
fn automatic_multiple_children(file: &str) {
    let source = "function div(){throw 1;}function jsxs(){throw 2;}function run(){const first={first:1};const second={second:2};return <div>{first}{second}</div>;}";
    let runtime = "node_modules/runtime/jsx-runtime.js";
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","moduleResolution":"Bundler","jsx":"react-jsx","jsxImportSource":"runtime","allowJs":true}}"#,
        ),
        (
            "node_modules/runtime/package.json",
            r#"{"name":"runtime","type":"module","exports":{"./jsx-runtime":"./jsx-runtime.js"}}"#,
        ),
        (
            runtime,
            "export function jsx(type,props){return 0;}export function jsxs(type,props){void props.children[1];return props.children[0];}",
        ),
        (file, source),
    ]);
    graph.calls(
        graph.declaration(file, "function run"),
        &[graph.declaration(runtime, "function jsxs(")],
    );
    let native = Native::from_graph(graph);
    let run = native.function(file, "function run");
    let helper = native.function(runtime, "function jsxs(");
    let first = native.expression(run, "{first:1}");
    let second = native.expression(run, "{second:2}");
    let query = native.origins(&[first, second]);
    // Existing aggregate policy may merge children indices. Both source
    // children must contribute to the actual supplied children container.
    Native::assert_origin_bounds(
        &query,
        native.expression(helper, "props.children[0]"),
        &[first],
        &[first, second],
    );
    Native::assert_origin_bounds(
        &query,
        native.expression(helper, "props.children[1]"),
        &[second],
        &[first, second],
    );
    let type_origins = query.origins(native.formal(helper, "type"));
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == native.function(file, "function div")
                && type_origins.contains(&c.origin)),
        "lowercase tag supplies text, not the same-name function"
    );
}
// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
#[test]
fn x1_jsx_automatic_multiple_children_and_lowercase_tag() {
    automatic_multiple_children("case.jsx");
}
#[test]
fn x1_tsx_automatic_multiple_children_and_lowercase_tag() {
    automatic_multiple_children("case.tsx");
}
