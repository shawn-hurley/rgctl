//! Cold extraction regressions for shared descriptor, alias and call selection.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use rgctl_graph::schema::EdgeType;
use support::Graph;

fn excludes_intrinsic(graph: &Graph, caller: uuid::Uuid, name: &str) {
    let identities: std::collections::BTreeSet<_> = graph
        .nodes
        .iter()
        .filter(|node| {
            node.qualified_name.as_deref() == Some(name)
                && node
                    .file_path
                    .as_deref()
                    .is_some_and(|path| path.starts_with("<ecmascript:"))
        })
        .map(|node| node.id)
        .collect();
    assert!(
        !graph.edges.iter().any(|edge| edge.from == caller
            && edge.edge_type == EdgeType::Calls
            && identities.contains(&edge.to)),
        "a property descriptor does not prove this intrinsic: {name}"
    );
}
fn getter_result(ext: &str) {
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(
        &file,
        "const box={get f(){return 0;}};function run(){box.f.bind(null);}",
    )]);
    let run = graph.declaration(&file, "function run");
    let getter = graph.declaration(&file, "get f");
    graph.source_calls(run, &[getter]);
    excludes_intrinsic(&graph, run.id, "Function.prototype.bind");
}
fn setter_read(ext: &str) {
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(
        &file,
        "const box={set f(value){}};function run(){box.f.call(null);}",
    )]);
    let run = graph.declaration(&file, "function run");
    // A setter exists, but a Get of this setter-only property never invokes it.
    graph.declaration(&file, "set f");
    graph.source_calls(run, &[]);
    excludes_intrinsic(&graph, run.id, "Function.prototype.call");
}
fn replacement(ext: &str, prototype: bool) {
    let file = format!("case.{ext}");
    let source = if prototype {
        "class C{m(){}}function actual(){}C.prototype.m=actual;const o=new C();function run(){o.m();}"
    } else {
        "class C{m(){}}function actual(){}const o=new C();const alias=o;alias.m=actual;function run(){o.m();}"
    };
    let graph = Graph::build(&[(&file, source)]);
    let run = graph.declaration(&file, "function run");
    let actual = graph.declaration(&file, "function actual");
    graph.declaration(&file, "m(){}");
    graph.source_calls(run, &[actual]);
}

// Contract [O11](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11), [C8](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c8): Get invokes the getter; its declaration is not the yielded callable.
#[test]
fn o11_c8_js_getter_result_does_not_prove_bind() {
    getter_result("js");
}
#[test]
fn o11_c8_ts_getter_result_does_not_prove_bind() {
    getter_result("ts");
}
// Contract [O11](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11), [C6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c6): setter-only Get supplies neither a setter call nor a callable adapter.
#[test]
fn o11_c6_js_setter_read_does_not_prove_call() {
    setter_read("js");
}
#[test]
fn o11_c6_ts_setter_read_does_not_prove_call() {
    setter_read("ts");
}
// Contract [O2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o2), [O15](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o15): aliases retain object identity and an unconditional own write masks the prototype method.
#[test]
fn o2_o15_js_alias_write_selects_actual_property() {
    replacement("js", false);
}
#[test]
fn o2_o15_ts_alias_write_selects_actual_property() {
    replacement("ts", false);
}
// Contract [O4](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o4), [O15](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o15): source prototype writes replace the selected ordinary method value.
#[test]
fn o4_o15_js_prototype_write_selects_actual_property() {
    replacement("js", true);
}
#[test]
fn o4_o15_ts_prototype_write_selects_actual_property() {
    replacement("ts", true);
}
