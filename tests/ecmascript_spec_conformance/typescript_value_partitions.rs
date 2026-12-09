//! TypeScript5.9 source type/value separation and runtime declaration effects.
use super::{flow_support::Native, support::Graph};
use rgctl_graph::schema::{EdgeType, NodeType};
// Contract: [TS2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts2)
#[test]
fn ts2_legal_same_name_type_and_value_select_runtime_body() {
    let source = "type chosen={value:number};function chosen(){return 1;}function run(value:chosen){return chosen();}";
    let graph = Graph::build(&[("case.ts", source)]);
    let implementation = graph.declaration("case.ts", "function chosen");
    graph.calls(
        graph.declaration("case.ts", "function run"),
        &[implementation],
    );
    assert!(
        graph.nodes.iter().any(|n| n.name.as_str() == "chosen"
            && n.id != implementation.id
            && n.node_type == NodeType::TypeAlias),
        "type declaration retains distinct identity"
    );
}
// Contract: [TS3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts3)
#[test]
fn ts3_assertion_preserves_opaque_receiver_without_constructing_nominal_type() {
    let source = "class Item{step(){return 1;}}function run(opaque:unknown){return (opaque as Item).step();}";
    let native = Native::build("ts", source);
    let run = native.function("case.ts", "function run");
    let opaque = native.formal(run, "opaque");
    let asserted = native.expression(run, "opaque as Item");
    let query = native.origins(&[opaque]);
    Native::assert_origins(&query, asserted, &[opaque]);
    assert!(
        !native
            .graph
            .edges
            .iter()
            .any(|e| e.edge_type == EdgeType::Instantiates),
        "an erased assertion supplies no actual construction"
    );
    // A static may-call candidate is not itself proof of a concrete instance.
}
// Contract: [TS6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts6)
#[test]
fn ts6_parameter_property_actual_reaches_field_read_callable() {
    let source = "function chosen(){}class Item{constructor(public value:()=>void){}}function run(){const item=new Item(chosen);return item.value();}";
    let native = Native::build("ts", source);
    let constructor = native.function("case.ts", "constructor(");
    let formal = native.formal(constructor, "value");
    let facts = &native.icfg.function_cfgs[&constructor].operands;
    let stores: Vec<_> = facts
        .field_writes
        .iter()
        .filter(|w| facts.operand_name(w.member) == Some("value"))
        .collect();
    assert_eq!(stores.len(), 1);
    assert_eq!(
        stores[0].value, formal.expression,
        "parameter supplies the implicit field write"
    );
    let run = native.function("case.ts", "function run");
    let chosen = native.function("case.ts", "function chosen");
    let query = native.origins(&[]);
    assert_eq!(
        native.refined_calls(&query, run, Some("item.value()")),
        std::collections::BTreeSet::from([chosen])
    );
}
// Contract: [TS20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts20)
#[test]
fn ts20_namespace_source_initializer_separate_from_exported_body() {
    let source = "function initialize(){return 1;}function deferred(){}namespace Space{export const value=initialize();export function body(){deferred();}}";
    let native = Native::build("ts", source);
    let init = native.function("case.ts", "function initialize");
    let body = native.function("case.ts", "function body");
    native.graph.source_calls(
        native.graph.declaration("case.ts", "function body"),
        &[native.graph.declaration("case.ts", "function deferred")],
    );
    let owners: Vec<_> = native
        .graph
        .edges
        .iter()
        .filter(|e| e.to == init && e.edge_type == EdgeType::Calls)
        .collect();
    assert!(
        !owners.is_empty(),
        "namespace source initialization retains an evaluation owner"
    );
    assert!(owners.iter().all(|e| e.from != body));
    let start = source.rfind("initialize()").unwrap() as u32;
    for edge in owners {
        let owner = native
            .graph
            .nodes
            .iter()
            .find(|n| n.id == edge.from)
            .unwrap();
        assert_eq!(
            owner.file_path.as_deref(),
            native.graph.root.join("case.ts").to_str()
        );
        match owner.start_byte.zip(owner.end_byte) {
            Some((first, last)) => assert!(
                first <= start && start + "initialize()".len() as u32 <= last,
                "source evaluation owner contains the actual namespace initializer site"
            ),
            None => assert!(matches!(owner.node_type, NodeType::File | NodeType::Module)),
        }
    }
    let module = native
        .graph
        .nodes
        .iter()
        .find(|n| n.node_type == NodeType::File)
        .unwrap()
        .id;
    let calls = &native.icfg.function_cfgs[&module].operands.calls;
    assert_eq!(
        calls.len(),
        1,
        "namespace initializer is module-evaluation source work, exported body remains separate"
    );
    assert_eq!(
        &source[calls[0].span.start as usize..calls[0].span.end as usize],
        "initialize()"
    );
}
