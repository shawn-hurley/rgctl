//! I2/C17/I16: typed builtin-to-builtin callback endpoints.
//! Draft for independent review before freeze and production implementation.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/flow_support.rs"]
mod flow_support;
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use flow_support::Native;
use rgctl_analysis::{
    call_bindings::{CallRef, ReceiverSupply, ValueRef},
    callgraph::CallGraph,
    operands::CallSiteId,
};
use rgctl_graph::{CodeGraph, schema::EdgeType};
use rgctl_plugin_api::{StandardCall, StandardCallRole, StandardCallable};
use std::{collections::BTreeSet, sync::Arc};
use support::Graph;
fn api(name: &str) -> StandardCallable {
    StandardCallable::from_qualified_name(name).unwrap()
}
fn builtin_target(role: &StandardCallRole) -> Option<StandardCallable> {
    match role {
        StandardCallRole::BuiltinCallback { target } => Some(*target),
        _ => None,
    }
}
fn builtin_facts(graph: &Graph) -> Vec<StandardCall> {
    graph
        .extractions
        .iter()
        .flat_map(|file| &file.relations)
        .filter_map(|relation| relation.standard_call.as_deref())
        .filter(|fact| builtin_target(&fact.role).is_some())
        .copied()
        .collect()
}
fn topology(graph: &Graph, file: &str, target: &str) {
    let run = graph.declaration(file, "function run");
    let wrapper = graph.standard("Function.prototype.call");
    let target = graph.standard(target);
    graph.calls(run, &[wrapper]);
    assert!(
        graph
            .edges
            .iter()
            .any(|edge| edge.edge_type == EdgeType::Calls
                && edge.from == wrapper.id
                && edge.to == target.id)
    );
}
macro_rules! pair {
    ($js:ident,$ts:ident,$body:ident) => {
        #[test]
        fn $js() {
            $body("js");
        }
        #[test]
        fn $ts() {
            $body("ts");
        }
    };
}
fn typed_fact(ext: &str) {
    let call = "Error.prototype.toString.call(error)";
    let source = format!("const error={{name:'E',message:'M'}};function run(){{return {call};}}");
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(&file, &source)]);
    let facts = builtin_facts(&graph);
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].callable, StandardCallable::EcmaFunctionCall);
    assert_eq!(
        builtin_target(&facts[0].role),
        Some(api("Error.prototype.toString"))
    );
    assert_eq!(
        facts[0].invocation_start_byte,
        source.find(call).unwrap() as u32
    );
    topology(&graph, &file, "Error.prototype.toString");
}
// Contract: [I2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2), [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17).
pair!(
    i2_js_builtin_callback_retains_both_endpoints_and_site,
    i2_ts_builtin_callback_retains_both_endpoints_and_site,
    typed_fact
);

fn hooks(ext: &str) {
    for (setup, wanted) in [
        (
            "const name={toString:function nameText(){return 'E';}};const message={toString:function messageText(){return 'M';}};const error={get name(){return name;},get message(){return message;}};",
            vec![
                "get name",
                "get message",
                "function nameText",
                "function messageText",
            ],
        ),
        (
            "const error={get name(){return '';},get message(){return '';}};",
            vec!["get name", "get message"],
        ),
        (
            "const error={get name(){return undefined;},get message(){return undefined;}};",
            vec!["get name", "get message"],
        ),
        (
            "const error={get name(){throw 1;},get message(){return 'M';}};",
            vec!["get name"],
        ),
        (
            "const value={toString:function nameText(){throw 1;}};const error={get name(){return value;},get message(){return 'M';}};",
            vec!["get name", "function nameText"],
        ),
        (
            "const symbol=Symbol('s');const value={[Symbol.toPrimitive]:function nameText(){return symbol;}};const error={get name(){return value;},get message(){return 'M';}};",
            vec!["get name", "function nameText"],
        ),
    ] {
        let source =
            format!("{setup}function run(){{return Error.prototype.toString.call(error);}}");
        let file = format!("case.{ext}");
        let graph = Graph::build(&[(&file, &source)]);
        topology(&graph, &file, "Error.prototype.toString");
        let expected = wanted
            .iter()
            .map(|marker| graph.declaration(&file, marker))
            .collect::<Vec<_>>();
        graph.source_calls(graph.standard("Error.prototype.toString"), &expected);
    }
}
// Contract: [I16](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16). Base hooks only; returned string text is not an asserted native value.
pair!(
    i16_js_borrowed_error_hooks_and_abrupt_prefixes,
    i16_ts_borrowed_error_hooks_and_abrupt_prefixes,
    hooks
);

fn source_overrides(ext: &str) {
    for setup in [
        "const Error={prototype:{toString:function selected(){return 'source';}}};",
        "Error.prototype.toString.call=function selected(){return 'source';};",
    ] {
        let source =
            format!("{setup}function run(){{return Error.prototype.toString.call({{}});}}");
        let file = format!("case.{ext}");
        let graph = Graph::build(&[(&file, &source)]);
        assert!(
            !builtin_facts(&graph)
                .iter()
                .any(|fact| builtin_target(&fact.role) == Some(api("Error.prototype.toString")))
        );
        let selected = graph.declaration(&file, "function selected");
        let run = graph.declaration(&file, "function run");
        assert!(
            graph
                .edges
                .iter()
                .any(|edge| edge.edge_type == EdgeType::Calls
                    && edge.to == selected.id
                    && (edge.from == run.id
                        || graph.nodes.iter().any(|node| node.id == edge.from
                            && node.qualified_name.as_deref() == Some("Function.prototype.call")))),
            "the actual source callback/override is retained"
        );
        if setup.starts_with("const Error=") {
            assert!(
                graph
                    .extractions
                    .iter()
                    .flat_map(|file| &file.relations)
                    .any(|relation| relation
                        .standard_call
                        .as_deref()
                        .is_some_and(|fact| fact.callable == StandardCallable::EcmaFunctionCall
                            && fact.role == StandardCallRole::Callback)),
                "ordinary source callbacks retain the existing role"
            );
        }
    }
}
// Contract: [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17).
pair!(
    i2_js_source_overrides_are_not_builtin_callbacks,
    i2_ts_source_overrides_are_not_builtin_callbacks,
    source_overrides
);

fn syntax_roles(ext: &str) {
    for call in [
        "((Error.prototype.toString)).call(error)",
        "Error.prototype.toString.call(/*actual receiver*/error)",
        "method.call(error)",
    ] {
        let source = format!(
            "const method=Error.prototype.toString;const error={{get name(){{return 'E';}},get message(){{return 'M';}}}};function run(){{return {call};}}"
        );
        let file = format!("case.{ext}");
        let graph = Graph::build(&[(&file, &source)]);
        let facts = builtin_facts(&graph);
        assert_eq!(facts.len(), 1);
        assert_eq!(
            facts[0].invocation_start_byte,
            source.find(call).unwrap() as u32
        );
        topology(&graph, &file, "Error.prototype.toString");
        graph.source_calls(
            graph.standard("Error.prototype.toString"),
            &[
                graph.declaration(&file, "get name"),
                graph.declaration(&file, "get message"),
            ],
        );
    }
}
// Contract: [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17), [I16](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16).
pair!(
    i2_js_parentheses_comments_and_alias_roles,
    i2_ts_parentheses_comments_and_alias_roles,
    syntax_roles
);

fn unknown_target(ext: &str) {
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(
        &file,
        "function run(method,error){return method.call(error);}",
    )]);
    assert!(
        !builtin_facts(&graph)
            .iter()
            .any(|fact| builtin_target(&fact.role) == Some(api("Error.prototype.toString")))
    );
    // Referencing the API without calling it is still Uses, not a callback/invocation.
    let graph = Graph::build(&[(&file, "function run(){return Error.prototype.toString;}")]);
    assert!(builtin_facts(&graph).is_empty());
    let run = graph.declaration(&file, "function run");
    let target = graph.standard("Error.prototype.toString");
    assert!(
        graph
            .edges
            .iter()
            .any(|edge| edge.edge_type == EdgeType::Uses
                && edge.from == run.id
                && edge.to == target.id)
    );
    assert!(
        !graph
            .edges
            .iter()
            .any(|edge| edge.edge_type == EdgeType::Calls && edge.from == run.id)
    );
}
// Contract: [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17).
pair!(
    i2_js_unknown_or_uncalled_values_do_not_guess_targets,
    i2_ts_unknown_or_uncalled_values_do_not_guess_targets,
    unknown_target
);

fn typed_endpoint_over_text(ext: &str) {
    use rgctl_extraction::{Extractor, GraphBuilder};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(format!("case.{ext}"));
    let source=b"function decoy(){}const error={name:'E',message:'M'};function run(){return Error.prototype.toString.call(error);}";
    let extractor = Extractor::new(Arc::clone(Graph::registry())).with_repo_root(temp.path());
    let mut extraction = extractor
        .extract_file_with_source(&path, source.to_vec())
        .unwrap();
    let mut changed = 0;
    for relation in &mut extraction.relations {
        if relation
            .standard_call
            .as_deref()
            .is_some_and(|fact| builtin_target(&fact.role) == Some(api("Error.prototype.toString")))
        {
            relation.to = "decoy".into();
            relation.to_qualified_hint = Some("case.decoy".into());
            changed += 1;
        }
    }
    assert_eq!(
        changed, 1,
        "one actual typed callback fact to exercise canonical endpoint resolution"
    );
    let mut builder = GraphBuilder::new();
    extractor
        .populate_graph(&[extraction], &mut builder)
        .unwrap();
    let (nodes, edges) = builder.into_graph();
    let wrapper = nodes
        .iter()
        .find(|node| node.qualified_name.as_deref() == Some("Function.prototype.call"))
        .unwrap()
        .id;
    let target = nodes
        .iter()
        .find(|node| node.qualified_name.as_deref() == Some("Error.prototype.toString"))
        .unwrap()
        .id;
    assert!(
        edges.iter().any(|edge| edge.edge_type == EdgeType::Calls
            && edge.from == wrapper
            && edge.to == target),
        "the typed target wins over unrelated legacy textual endpoint hints"
    );
    let decoy = nodes
        .iter()
        .find(|node| node.name.as_str() == "decoy")
        .unwrap()
        .id;
    let run = nodes
        .iter()
        .find(|node| node.name.as_str() == "run")
        .unwrap()
        .id;
    assert!(
        !edges.iter().any(|edge| edge.edge_type == EdgeType::Calls
            && edge.from == wrapper
            && edge.to == decoy),
        "there is no competing textual callback endpoint"
    );
    assert!(
        !edges
            .iter()
            .any(|edge| edge.edge_type == EdgeType::Calls && edge.from == run && edge.to == target),
        "native binding keeps the written adapter invocation"
    );
}
// Contract: [I2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2).
pair!(
    i2_js_typed_callback_target_wins_over_text,
    i2_ts_typed_callback_target_wins_over_text,
    typed_endpoint_over_text
);

fn cache_and_snapshot(ext: &str) {
    use rgctl_extraction::{Extractor, FactsCache, GraphBuilder};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(format!("case.{ext}"));
    let source=b"const error={name:'E',message:'M'};export function run(){return Error.prototype.toString.call(error);}";
    let cache = Arc::new(FactsCache::new());
    let extractor = Extractor::new(Arc::clone(Graph::registry()))
        .with_repo_root(temp.path())
        .with_facts_cache(Arc::clone(&cache));
    let cold = extractor
        .extract_file_with_source(&path, source.to_vec())
        .unwrap();
    assert_eq!(cache.miss_count(), 1);
    let saved = temp.path().join("facts.bin");
    cache.save_to_path(&saved).unwrap();
    let warm_cache = Arc::new(FactsCache::load_from_path(&saved).unwrap());
    let warm_extractor = Extractor::new(Arc::clone(Graph::registry()))
        .with_repo_root(temp.path())
        .with_facts_cache(Arc::clone(&warm_cache));
    let warm = warm_extractor
        .extract_file_with_source(&path, source.to_vec())
        .unwrap();
    assert_eq!(warm_cache.hit_count(), 1);
    let facts = |extraction: &rgctl_extraction::FileExtraction| {
        extraction
            .relations
            .iter()
            .filter(|relation| {
                relation
                    .standard_call
                    .as_deref()
                    .is_some_and(|fact| builtin_target(&fact.role).is_some())
            })
            .map(|relation| {
                serde_json::to_string(&(
                    relation.from.as_str(),
                    relation.standard_call.as_deref(),
                    &relation.location,
                ))
                .unwrap()
            })
            .collect::<BTreeSet<_>>()
    };
    assert!(!facts(&cold).is_empty());
    assert_eq!(facts(&cold), facts(&warm));
    let mut builder = GraphBuilder::new();
    warm_extractor
        .populate_graph(&[warm], &mut builder)
        .unwrap();
    let (mut nodes, edges) = builder.into_graph();
    let wrapper = nodes
        .iter()
        .find(|node| node.qualified_name.as_deref() == Some("Function.prototype.call"))
        .unwrap()
        .id;
    let target = nodes
        .iter()
        .find(|node| node.qualified_name.as_deref() == Some("Error.prototype.toString"))
        .unwrap()
        .id;
    for node in &mut nodes {
        if node.labels.iter().any(|label| label == "standard_library") {
            node.name = "presentation".into();
            node.qualified_name = Some("display.changed".into());
        }
    }
    let mut graph = CodeGraph::new();
    graph.load(nodes, edges).unwrap();
    let snapshot = graph.save_snapshot(&temp.path().join("snapshot")).unwrap();
    let restored = CodeGraph::open_snapshot(&snapshot).unwrap();
    let calls = CallGraph::from_backend(restored.backend()).unwrap();
    assert!(calls.callees(wrapper).contains(&target));
    let mut bytes = std::fs::read(saved).unwrap();
    let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    assert!(
        version > 34,
        "extraction role layout invalidates the prior facts cache"
    );
    bytes[8..12].copy_from_slice(&34u32.to_le_bytes());
    let old = temp.path().join("old.bin");
    std::fs::write(&old, bytes).unwrap();
    assert!(FactsCache::load_from_path(&old).is_err());
}
// Contract: [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6), [I2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2).
pair!(
    i2_js_builtin_callback_cache_and_snapshot_roundtrip,
    i2_ts_builtin_callback_cache_and_snapshot_roundtrip,
    cache_and_snapshot
);

fn native_actuals(ext: &str) {
    for renamed in [false, true] {
        let source = "function run(){const seed=[];const left={name:'L',message:'a'};const right={name:'R',message:'b'};Error.prototype.toString.call(left);return Error.prototype.toString.call(right);}";
        let mut native = Native::build(ext, source);
        let owner = native.function(&format!("case.{ext}"), "function run");
        let target = native.graph.standard("Error.prototype.toString").id;
        if renamed {
            for name in ["Function.prototype.call", "Error.prototype.toString"] {
                let id = native.graph.standard(name).id;
                let index = native.icfg.call_graph.id_to_index[&id] as usize;
                native.icfg.call_graph.names[index] = "presentation changed".into();
                native.icfg.call_graph.file_paths[index] = "/display/changed".into();
            }
        }

        let result = native.origins(&[native.expression(owner, "[]")]);
        let cfg = &native.icfg.function_cfgs[&owner];
        let mut actual_receivers = Vec::new();
        for text in [
            "Error.prototype.toString.call(left)",
            "Error.prototype.toString.call(right)",
        ] {
            let (site, call) = cfg
                .operands
                .calls
                .iter()
                .enumerate()
                .find(|(_, call)| {
                    source.get(call.span.start as usize..call.span.end as usize) == Some(text)
                })
                .unwrap();
            let args = call.arguments.slice(&cfg.operands.arguments).unwrap();
            actual_receivers.push((
                CallRef {
                    caller: owner,
                    site: CallSiteId(site as u32),
                },
                ValueRef {
                    function: owner,
                    expression: args[0].value,
                },
            ));
        }
        assert_ne!(actual_receivers[0].1, actual_receivers[1].1);
        for (index, (call, receiver)) in actual_receivers.iter().enumerate() {
            let selected = result
                .callable_targets
                .iter()
                .chain(&result.receiver_targets)
                .filter(|record| record.target.call == *call && record.target.callee == target)
                .collect::<Vec<_>>();
            assert!(
                !selected.is_empty(),
                "the real builtin target is reached through native adapter values"
            );
            assert!(
                selected
                    .iter()
                    .all(|record| record.target.receiver == ReceiverSupply::BoundValue(*receiver)),
                "underlying receiver is the actual wrapper argument, never the function value or the other site"
            );
            assert!(selected.iter().all(|record| record.target.receiver
                != ReceiverSupply::BoundValue(actual_receivers[1 - index].1)));
        }
    }
} // Contract: [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17), [I2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2).
pair!(
    i2_js_builtin_callback_keeps_native_site_actuals,
    i2_ts_builtin_callback_keeps_native_site_actuals,
    native_actuals
);

// Contract: [I2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2), [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6).
#[test]
fn i2_builtin_callback_role_serializes_both_api_identities() {
    let fact = StandardCall {
        callable: StandardCallable::EcmaFunctionCall,
        role: StandardCallRole::BuiltinCallback {
            target: api("Error.prototype.toString"),
        },
        invocation_start_byte: 17,
    };
    let decoded: StandardCall =
        serde_json::from_value(serde_json::to_value(fact).unwrap()).unwrap();
    assert_eq!(decoded, fact);
    assert_eq!(
        builtin_target(&decoded.role),
        Some(api("Error.prototype.toString"))
    );
    assert_eq!(decoded.callable, StandardCallable::EcmaFunctionCall);
}

fn spread_receiver_positions(ext: &str) {
    let setup = "const error={get name(){return 'E';},get message(){return 'M';}};";
    for (call, wanted) in [
        ("Error.prototype.toString.call(...[{},{}],error)", vec![]),
        (
            "Error.prototype.toString.call(error,...[{},{}])",
            vec!["get name", "get message"],
        ),
    ] {
        let source = format!("{setup}function run(){{return {call};}}");
        let file = format!("case.{ext}");
        let graph = Graph::build(&[(&file, &source)]);
        topology(&graph, &file, "Error.prototype.toString");
        let targets = wanted
            .iter()
            .map(|marker| graph.declaration(&file, marker))
            .collect::<Vec<_>>();
        graph.source_calls(graph.standard("Error.prototype.toString"), &targets);
    }
}
// Contract: [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17), [I16](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16).
pair!(
    i16_js_spreads_do_not_guess_receiver_positions,
    i16_ts_spreads_do_not_guess_receiver_positions,
    spread_receiver_positions
);

fn primitive_receiver(ext: &str) {
    let setup = "Object.defineProperty(Number.prototype,'name',{get:function observed(){return 'boxed';}});";
    let file = format!("case.{ext}");
    for (receiver, wanted) in [("1", vec![]), ("new Number(1)", vec!["function observed"])] {
        let source = format!(
            "{setup}const receiverValue={receiver};function run(){{return Error.prototype.toString.call(receiverValue);}}"
        );
        let graph = Graph::build(&[(&file, &source)]);
        topology(&graph, &file, "Error.prototype.toString");
        let expected = wanted
            .iter()
            .map(|marker| graph.declaration(&file, marker))
            .collect::<Vec<_>>();
        graph.source_calls(graph.standard("Error.prototype.toString"), &expected);
    }
}
// Contract: [I16](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16).
pair!(
    i16_js_nonobject_receiver_fails_before_property_get,
    i16_ts_nonobject_receiver_fails_before_property_get,
    primitive_receiver
);
