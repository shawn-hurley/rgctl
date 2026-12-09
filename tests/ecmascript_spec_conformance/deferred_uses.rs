//! Registration and shared/external operations retain source uses and data
//! dependencies without a queue, garbage collector or memory-outcome interpreter.
use super::flow_support::Native;
use rgctl_analysis::{
    call_bindings::ValueRef,
    operands::{ExpressionId, FunctionOperands, InvocationKind},
    pdg::DataDepType,
};
use rgctl_graph::schema::EdgeType;
fn text<'a>(source: &'a str, facts: &FunctionOperands, id: ExpressionId) -> &'a str {
    let span = facts.expressions[id.0 as usize].span.unwrap();
    &source[span.start as usize..span.end as usize]
}
fn callable_at(
    query: &rgctl_analysis::value_origins::OriginAnalysis,
    value: ValueRef,
    callee: uuid::Uuid,
) {
    let origins = query.origins(value);
    assert!(
        query
            .callable_values
            .iter()
            .any(|c| c.callee == callee && origins.contains(&c.origin)),
        "argument value associates with its actual source callable"
    );
}
fn finalization_uses(ext: &str) {
    let source = "function leaf(){}function cleanup(value){leaf();}function target(){}function run(){const registry=new FinalizationRegistry(cleanup);const held={held:1};const token={token:2};registry.register(target,held,token);registry.unregister(token);return registry;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let cleanup = native.function(&file, "function cleanup");
    let target = native.function(&file, "function target");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let selected = |expression: &str| {
        let calls: Vec<_> = facts
            .calls
            .iter()
            .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some(expression))
            .collect();
        assert_eq!(calls.len(), 1);
        calls[0]
    };
    let ctor = selected("new FinalizationRegistry(cleanup)");
    assert_eq!(ctor.kind, InvocationKind::Construction);
    let ctor_args = ctor.arguments.slice(&facts.arguments).unwrap();
    assert_eq!(ctor_args.len(), 1);
    assert_eq!(text(source, facts, ctor.callee), "FinalizationRegistry");
    assert_eq!(text(source, facts, ctor_args[0].value), "cleanup");
    let register = selected("registry.register(target,held,token)");
    let args = register.arguments.slice(&facts.arguments).unwrap();
    assert_eq!(
        args.iter()
            .map(|a| text(source, facts, a.value))
            .collect::<Vec<_>>(),
        vec!["target", "held", "token"]
    );
    let unregister = selected("registry.unregister(token)");
    let removal = unregister.arguments.slice(&facts.arguments).unwrap();
    assert_eq!(removal.len(), 1);
    assert_eq!(text(source, facts, register.receiver.unwrap()), "registry");
    assert_eq!(
        text(source, facts, unregister.receiver.unwrap()),
        "registry"
    );
    let held = native.expression(run, "{held:1}");
    let token = native.expression(run, "{token:2}");
    let query = native.origins(&[held, token]);
    callable_at(
        &query,
        ValueRef {
            function: run,
            expression: ctor_args[0].value,
        },
        cleanup,
    );
    callable_at(
        &query,
        ValueRef {
            function: run,
            expression: args[0].value,
        },
        target,
    );
    for (expression, expected) in [
        (args[1].value, held),
        (args[2].value, token),
        (removal[0].value, token),
    ] {
        Native::assert_origins(
            &query,
            ValueRef {
                function: run,
                expression,
            },
            &[expected],
        );
    }
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function run"), &[]);
    native.graph.source_calls(
        native.graph.declaration(&file, "function cleanup"),
        &[native.graph.declaration(&file, "function leaf")],
    );
    assert!(
        !native.graph.edges.iter().any(|e| e.to == cleanup
            && e.edge_type == EdgeType::Calls
            && native.graph.nodes.iter().any(|n| n.id == e.from
                && (n.name.as_str() == "FinalizationRegistry"
                    || n.qualified_name.as_deref() == Some("FinalizationRegistry")))),
        "constructor registration is not a cleanup invocation"
    );
}
// Contract: [I53](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i53)
// Contract: [F23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f23)
// Layer: native arguments/callable references and local value dependencies.
// No cleanup trigger, retention-strength or collection-timing claim is made.
#[test]
fn i53_js_registry_callback_held_and_token_uses() {
    finalization_uses("js");
}
// Contract: [I53](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i53)
// Contract: [F23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f23)
#[test]
fn i53_ts_registry_callback_held_and_token_uses() {
    finalization_uses("ts");
}
fn resolver_uses(ext: &str) {
    let source = "function resolve(value){}function reject(reason){}function unrelatedReaction(){}function Maker(executor){executor(resolve,reject);}Maker.withResolvers=Promise.withResolvers;function run(){const capability=Maker.withResolvers();capability.resolve(1);return capability.promise;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let api = native.graph.standard("Promise.withResolvers");
    native
        .graph
        .source_calls(api, &[native.graph.declaration(&file, "function Maker")]);
    let maker = native.function(&file, "function Maker");
    let facts = &native.icfg.function_cfgs[&maker].operands;
    assert_eq!(facts.calls.len(), 1);
    let call = &facts.calls[0];
    assert_eq!(text(source, facts, call.callee), "executor");
    let args = call.arguments.slice(&facts.arguments).unwrap();
    assert_eq!(args.len(), 2);
    assert_eq!(
        args.iter()
            .map(|a| text(source, facts, a.value))
            .collect::<Vec<_>>(),
        vec!["resolve", "reject"]
    );
    let query = native.origins(&[]);
    callable_at(
        &query,
        ValueRef {
            function: maker,
            expression: args[0].value,
        },
        native.function(&file, "function resolve"),
    );
    callable_at(
        &query,
        ValueRef {
            function: maker,
            expression: args[1].value,
        },
        native.function(&file, "function reject"),
    );
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function Maker"), &[]);
    let run = native.function(&file, "function run");
    let reaction = native.function(&file, "function unrelatedReaction");
    assert!(
        !native
            .graph
            .edges
            .iter()
            .any(|e| e.from == run && e.to == reaction && e.edge_type == EdgeType::Calls)
    );
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert!(
        facts
            .calls
            .iter()
            .any(|c| source.get(c.span.start as usize..c.span.end as usize)
                == Some("capability.resolve(1)")),
        "source resolver use remains observable"
    );
}
// Contract: [I65](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i65)
// Layer: API-selected custom constructor + source resolver argument identities.
// This does not certify promise capability state or eventual reaction execution.
#[test]
fn i65_js_custom_constructor_resolver_references() {
    resolver_uses("js");
}
// Contract: [I65](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i65)
#[test]
fn i65_ts_custom_constructor_resolver_references() {
    resolver_uses("ts");
}
fn atomic_dependencies(ext: &str) {
    let source = "function run(shared,index,value){\n const before=Atomics.load(shared,index);\n const previous=Atomics.add(shared,index,value);\n return [before,previous];\n}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let cfg = &native.icfg.function_cfgs[&run];
    let facts = &cfg.operands;
    let pdg = &native.pdgs[&run];
    let mut results = Vec::new();
    for (span, expected, line) in [
        ("Atomics.load(shared,index)", vec!["shared", "index"], 2),
        (
            "Atomics.add(shared,index,value)",
            vec!["shared", "index", "value"],
            3,
        ),
    ] {
        let calls: Vec<_> = facts
            .calls
            .iter()
            .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some(span))
            .collect();
        assert_eq!(calls.len(), 1);
        let call = calls[0];
        assert_eq!(text(source, facts, call.receiver.unwrap()), "Atomics");
        assert_eq!(
            call.arguments
                .slice(&facts.arguments)
                .unwrap()
                .iter()
                .map(|a| text(source, facts, a.value))
                .collect::<Vec<_>>(),
            expected
        );
        let use_nodes = pdg.nodes_at_line(line);
        assert_eq!(use_nodes.len(), 1, "actual source statement");
        for parameter in expected {
            let defs: Vec<_> = pdg
                .formal_definitions()
                .filter(|(id, _)| {
                    facts.operand_name(facts.formals[id.0 as usize].name) == Some(parameter)
                })
                .collect();
            assert_eq!(defs.len(), 1);
            assert!(
                pdg.data_deps.iter().any(|e| e.from == defs[0].1.id
                    && e.to == use_nodes[0]
                    && e.dep_type == DataDepType::Flow),
                "{parameter} reaches its actual Atomics statement"
            );
        }
        results.push(ValueRef {
            function: run,
            expression: call.result,
        });
    }
    assert_ne!(results[0], results[1]);
    let query = native.origins(&results);
    Native::assert_origins(&query, native.expression(run, "before"), &[results[0]]);
    Native::assert_origins(&query, native.expression(run, "previous"), &[results[1]]);
    // No assertion about a concrete load/add value or cross-agent order.
}
// Contract: [I71](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i71)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
// Layer: actual source operands, distinct results and native PDG dependencies.
#[test]
fn i71_js_atomic_arguments_results_and_dependencies() {
    atomic_dependencies("js");
}
// Contract: [I71](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i71)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
#[test]
fn i71_ts_atomic_arguments_results_and_dependencies() {
    atomic_dependencies("ts");
}
