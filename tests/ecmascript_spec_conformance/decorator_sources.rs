//! Modern decorator source effects under TypeScript 5.9.3 standard decorators.
//! Application/replacement dispatch and initializer timing remain separate gaps.
use super::{flow_support::Native, support::Graph};
use rgctl_analysis::call_bindings::ValueRef;
use rgctl_graph::schema::{EdgeType, NodeType};
fn fixture() -> Graph {
    let source = "function leaf(){}function body(){}function replacement(){}function factory(){return function decorate(value,context){context.addInitializer(function initialize(){leaf();});return replacement;};}class Item{@factory() method(){body();}}";
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","experimentalDecorators":false}}"#,
        ),
        ("case.ts", source),
    ]);
    graph
}
// Contract: [X2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x2)
// Layer: source factory ownership, registered callable uses and return origins.
// addInitializer registers the source callable; it does not directly invoke it.
#[test]
fn x2_modern_factory_has_evaluation_owner_not_method_body() {
    let graph = fixture();
    let source = graph.source("case.ts");
    let factory = graph.declaration("case.ts", "function factory").id;
    let method = graph.declaration("case.ts", "method(){").id;
    let start = source.find("@factory()").unwrap() as u32 + 1;
    let end = start + "factory()".len() as u32;
    let owners: Vec<_> = graph
        .edges
        .iter()
        .filter(|e| e.to == factory && e.edge_type == EdgeType::Calls)
        .collect();
    assert!(
        !owners.is_empty(),
        "written decorator factory call retains a source owner"
    );
    for edge in owners {
        assert_ne!(
            edge.from, method,
            "decoration is not part of method execution"
        );
        let owner = graph.nodes.iter().find(|n| n.id == edge.from).unwrap();
        assert_eq!(
            owner.file_path.as_deref(),
            graph.root.join("case.ts").to_str()
        );
        match owner.start_byte.zip(owner.end_byte) {
            Some((first, last)) => assert!(
                first <= start && last >= end,
                "source owner contains the factory invocation"
            ),
            None => assert!(
                matches!(owner.node_type, NodeType::File | NodeType::Module)
                    && end as usize <= source.len(),
                "a spanless owner must represent this entire source module"
            ),
        }
    }
    graph.source_calls(
        graph.declaration("case.ts", "method(){"),
        &[graph.declaration("case.ts", "function body")],
    );
}
// Contract: [X2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x2)
// Layer: native registration arguments and source callable return origins.
#[test]
fn x2_modern_registered_initializer_and_returned_replacement_values() {
    let graph = fixture();
    let source = graph.source("case.ts").to_owned();
    graph.source_calls(
        graph.declaration("case.ts", "method(){"),
        &[graph.declaration("case.ts", "function body")],
    );
    graph.source_calls(graph.declaration("case.ts", "function factory"), &[]);
    graph.source_calls(graph.declaration("case.ts", "function decorate"), &[]);
    graph.source_calls(
        graph.declaration("case.ts", "function initialize"),
        &[graph.declaration("case.ts", "function leaf")],
    );
    let native = Native::from_graph(graph);
    let decorate = native.function("case.ts", "function decorate");
    let initialize = native.function("case.ts", "function initialize");
    let replacement = native.function("case.ts", "function replacement");
    let facts = &native.icfg.function_cfgs[&decorate].operands;
    assert_eq!(facts.calls.len(), 1);
    let registration = &facts.calls[0];
    assert_eq!(
        &source[registration.span.start as usize..registration.span.end as usize],
        "context.addInitializer(function initialize(){leaf();})"
    );
    let args = registration.arguments.slice(&facts.arguments).unwrap();
    assert_eq!(args.len(), 1);
    let query = native.origins(&[]);
    let has_callable = |expression, callee| {
        let origins = query.origins(ValueRef {
            function: decorate,
            expression,
        });
        assert!(
            query
                .callable_values
                .iter()
                .any(|c| c.callee == callee && origins.contains(&c.origin)),
            "source callable identity is preserved without supplying an expected target"
        );
    };
    has_callable(args[0].value, initialize);
    let returns: Vec<_> = facts
        .returns
        .iter()
        .flat_map(|r| r.values.slice(&facts.inputs).unwrap())
        .copied()
        .collect();
    assert_eq!(returns.len(), 1);
    has_callable(returns[0], replacement);
}
