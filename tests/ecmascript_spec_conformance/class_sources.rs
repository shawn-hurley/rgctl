//! Class source-effect identity and ownership through existing typed graph facts.
//! Order, super-triggering and initializer result transfer need separate witnesses.
use super::{flow_support::Native, support::Graph};
use rgctl_graph::schema::{EdgeType, NodeType};
use std::collections::BTreeSet;
fn fixture(ext: &str) -> (String, Graph) {
    let file = format!("case.{ext}");
    let source = "class Base{}function chooseBase(){return Base;}function chooseKey(){return 'method';}function staticFieldHook(){return 1;}function staticBlockHook(){}function instanceHook(){return 2;}function methodHook(){}class Item extends chooseBase(){static value=staticFieldHook();static {staticBlockHook();}value=instanceHook();[chooseKey()](){methodHook();}}function build(){return new Item();}";
    let graph = Graph::build(&[(&file, source)]);
    (file, graph)
}
fn effect(ext: &str, call: &str, target: &str, instance: bool) {
    let (file, graph) = fixture(ext);
    let source = graph.source(&file);
    let start = source.rfind(call).unwrap();
    let selected = graph.at_site(&file, start, start + call.len());
    let hook = selected.declaration(&file, target);
    let item = selected.declaration(&file, "class Item");
    let method = selected.declaration(&file, "[chooseKey()]()");
    let build = selected.declaration(&file, "function build");
    let calls: Vec<_> = selected
        .edges
        .iter()
        .filter(|e| e.edge_type == EdgeType::Calls)
        .collect();
    assert!(
        !calls.is_empty(),
        "initializer source call must survive extraction and resolution"
    );
    assert!(
        calls.iter().all(|e| e.to == hook.id),
        "exact site retains its source hook and no unrelated target"
    );
    let mut class_owned = BTreeSet::from([item.id]);
    loop {
        let before = class_owned.len();
        for edge in &selected.edges {
            if edge.edge_type == EdgeType::Contains && class_owned.contains(&edge.from) {
                class_owned.insert(edge.to);
            }
            if edge.edge_type == EdgeType::DefinedIn && class_owned.contains(&edge.to) {
                class_owned.insert(edge.from);
            }
        }
        if before == class_owned.len() {
            break;
        }
    }
    for edge in calls {
        assert_ne!(
            edge.from, method.id,
            "initializer effects do not belong to ordinary method execution"
        );
        assert_ne!(
            edge.from, build.id,
            "the written constructor call is distinct from the field initializer body"
        );
        let owner = selected.nodes.iter().find(|n| n.id == edge.from).unwrap();
        assert_eq!(
            owner.file_path.as_deref(),
            selected.root.join(&file).to_str()
        );
        if instance {
            assert!(
                class_owned.contains(&owner.id),
                "instance initializer retains class/field/constructor ownership rather than unconditional file evaluation"
            );
        } else if !class_owned.contains(&owner.id) {
            assert!(
                matches!(owner.node_type, NodeType::File | NodeType::Module),
                "class evaluation has a class or source evaluation owner"
            );
        }
    }
}
fn separate_bodies(ext: &str) {
    let (file, graph) = fixture(ext);
    let item = graph.declaration(&file, "class Item").id;
    let build = graph.declaration(&file, "function build").id;
    assert!(
        graph
            .edges
            .iter()
            .any(|e| e.from == build && e.to == item && e.edge_type == EdgeType::Instantiates)
    );
    let native = Native::from_graph(graph);
    for (marker, expression) in [
        ("[chooseKey()]()", "methodHook()"),
        ("function build", "new Item()"),
    ] {
        let function = native.function(&file, marker);
        let calls = &native.icfg.function_cfgs[&function].operands.calls;
        assert_eq!(
            calls.len(),
            1,
            "only the selected source body's own invocation"
        );
        assert_eq!(
            &native.graph.source(&file)[calls[0].span.start as usize..calls[0].span.end as usize],
            expression
        );
    }
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_js_heritage_source_owner() {
    effect("js", "chooseBase()", "function chooseBase", false);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_js_computed_key_source_owner() {
    effect("js", "chooseKey()", "function chooseKey", false);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_js_static_field_source_owner() {
    effect("js", "staticFieldHook()", "function staticFieldHook", false);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_js_static_block_source_owner() {
    effect("js", "staticBlockHook()", "function staticBlockHook", false);
}

// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o10_js_instance_field_source_owner() {
    effect("js", "instanceHook()", "function instanceHook", true);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
// Layer: positive native body boundaries and actual constructor target.
#[test]
fn o10_js_method_and_builder_native_body_boundaries() {
    separate_bodies("js");
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_ts_heritage_source_owner() {
    effect("ts", "chooseBase()", "function chooseBase", false);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_ts_computed_key_source_owner() {
    effect("ts", "chooseKey()", "function chooseKey", false);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_ts_static_field_source_owner() {
    effect("ts", "staticFieldHook()", "function staticFieldHook", false);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o9_ts_static_block_source_owner() {
    effect("ts", "staticBlockHook()", "function staticBlockHook", false);
}

// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
// Layer: site-selected source target and evaluation/initializer ownership only.
#[test]
fn o10_ts_instance_field_source_owner() {
    effect("ts", "instanceHook()", "function instanceHook", true);
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
// Layer: positive native body boundaries and actual constructor target.
#[test]
fn o10_ts_method_and_builder_native_body_boundaries() {
    separate_bodies("ts");
}
