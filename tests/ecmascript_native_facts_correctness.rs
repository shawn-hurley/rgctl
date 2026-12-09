//! Approved native inputs. Tests are reviewed and frozen before source implementation.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use rgctl_analysis::{
    call_bindings::ValueRef,
    cfg::ControlFlowGraph,
    cfg_builder::ParsedSourceFile,
    cfg_pdg_archive::{ARCHIVE_VERSION, CfgPdgArchive, CfgPdgRecord},
    environment::{
        EnvironmentFacts, EnvironmentLimits, EnvironmentModule, EnvironmentProcedure,
        link_environment_modules,
    },
    interprocedural_cfg::InterproceduralCFG,
    operands::{ExpressionId, FunctionOperands, StandardCallableValueFact},
    pdg::ProgramDependenceGraph,
    value_origins::{OriginAnalysis, OriginInputs, OriginLimits, OriginSeed},
};
use rgctl_graph::{
    CodeGraph,
    schema::{EdgeType, NodeType},
};
use rgctl_plugin_api::{StandardCallRole, StandardCallable};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};
use support::Graph;
fn language(ext: &str) -> &'static str {
    if ext == "ts" {
        "typescript"
    } else {
        "javascript"
    }
}
fn parsed(ext: &str, source: &str) -> ParsedSourceFile {
    let file = format!("case.{ext}");
    let registry = Graph::registry();
    let plugin = registry
        .get_plugin_for_file(std::path::Path::new(&file))
        .unwrap();
    ParsedSourceFile::parse_with_semantics(
        language(ext),
        source.as_bytes(),
        plugin.semantics().unwrap(),
    )
    .unwrap()
}
fn cfg(ext: &str, source: &str, marker: &str) -> ControlFlowGraph {
    assert_eq!(source.matches(marker).count(), 1);
    let start = source.find(marker).unwrap();
    parsed(ext, source)
        .build_cfg_for_byte_range(
            language(ext),
            source.as_bytes(),
            "value",
            start,
            start + marker.len(),
        )
        .unwrap()
}
fn facts_at(facts: &FunctionOperands, source: &str, text: &str) -> BTreeSet<&'static str> {
    let start = source.rfind(text).unwrap() as u32;
    facts
        .standard_callable_values
        .iter()
        .filter(|fact| {
            facts.expressions[fact.expression.0 as usize]
                .span
                .is_some_and(|span| span.start == start && span.end == start + text.len() as u32)
        })
        .map(|fact| fact.callable.qualified_name())
        .collect()
}
fn capability(ext: &str) {
    // O17: declaration capability, independently of receiver formals or new.target use.
    for (source, marker, expected) in [
        ("function value(){}", "function value(){}", true),
        ("function value(item=1){}", "function value(item=1){}", true),
        (
            "function value({item},...rest){}",
            "function value({item},...rest){}",
            true,
        ),
        ("const value=function(){};", "function(){}", true),
        ("const value=()=>{};", "()=>{}", false),
        ("const value=async()=>{};", "async()=>{}", false),
        (
            "async function value(){}",
            "async function value(){}",
            false,
        ),
        ("function* value(){}", "function* value(){}", false),
        (
            "async function* value(){}",
            "async function* value(){}",
            false,
        ),
        ("const object={value(){}};", "value(){}", false),
        ("const object={constructor(){}};", "constructor(){}", false),
        ("class C{value(){}}", "value(){}", false),
        ("class C{static value(){}}", "static value(){}", false),
        (
            "class C{get value(){return 1;}}",
            "get value(){return 1;}",
            false,
        ),
        ("class C{set value(item){}}", "set value(item){}", false),
        ("class C{constructor(){}}", "constructor(){}", true),
        ("class C{'constructor'(){}}", "'constructor'(){}", true),
        (
            "class C{static constructor(){}}",
            "static constructor(){}",
            false,
        ),
        ("class C{['constructor'](){}}", "['constructor'](){}", false),
    ] {
        assert_eq!(
            cfg(ext, source, marker).operands.source_constructible,
            Some(expected),
            "{source}"
        );
    }
    let source = "function value(){}";
    assert_eq!(
        parsed(ext, source)
            .build_module_cfg(language(ext), source.as_bytes())
            .unwrap()
            .operands
            .source_constructible,
        None
    );
}
macro_rules! pair {
    ($js:ident,$ts:ident,$helper:ident) => {
        #[test]
        fn $js() {
            $helper("js");
        }
        #[test]
        fn $ts() {
            $helper("ts");
        }
    };
}
// Contract [O17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o17), [I35](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35).
pair!(
    o17_js_source_constructibility_by_declaration_kind,
    o17_ts_source_constructibility_by_declaration_kind,
    capability
);
#[test]
fn o17_defaults_and_other_languages_preserve_unknown() {
    let manual = FunctionOperands::default();
    assert_eq!(manual.source_constructible, None);
    assert!(manual.standard_callable_values.is_empty());
    assert!(manual.valid_references());
    for (lang, source) in [
        ("cpp", "void value() {}"),
        ("python", "def value():\n    pass\n"),
    ] {
        let p = ParsedSourceFile::parse(lang, source.as_bytes()).unwrap();
        let c = p.build_cfg(lang, source.as_bytes(), "value").unwrap();
        assert_eq!(c.operands.source_constructible, None);
        assert!(c.operands.standard_callable_values.is_empty());
    }
}
fn malformed(ext: &str) {
    let source = "function value(a,,b){return 1;}";
    let p = parsed(ext, source);
    assert!(p.tree().root_node().has_error());
    if let Ok(c) =
        p.build_cfg_for_byte_range(language(ext), source.as_bytes(), "value", 0, source.len())
    {
        assert_eq!(
            c.operands.source_constructible, None,
            "a recovered malformed header cannot establish capability"
        );
    }
}
pair!(
    o17_js_malformed_header_cannot_establish_capability,
    o17_ts_malformed_header_cannot_establish_capability,
    malformed
);
#[test]
fn o17_known_header_survives_unsupported_body() {
    let source = "function value(){return function nested(){};}";
    let c = cfg("js", source, source);
    // Nested callable capture currently has a native diagnostic; future body support may improve independently.
    assert_eq!(c.operands.source_constructible, Some(true));
}
fn builtin_values(ext: &str) {
    for (source, marker, text, want) in [
        (
            "function value(){return Math.abs;}",
            "function value(){return Math.abs;}",
            "Math.abs",
            Some("Math.abs"),
        ),
        (
            "const selected=Math.abs;function value(){return selected;}",
            "function value(){return selected;}",
            "selected",
            Some("Math.abs"),
        ),
        (
            "function value(Math){return Math.abs;}",
            "function value(Math){return Math.abs;}",
            "Math.abs",
            None,
        ),
        (
            "Math.abs=function replacement(){};function value(){return Math.abs;}",
            "function value(){return Math.abs;}",
            "Math.abs",
            None,
        ),
        (
            "Array.prototype.pop=function replacement(){};function value(){return Array.prototype.pop;}",
            "function value(){return Array.prototype.pop;}",
            "Array.prototype.pop",
            None,
        ),
        (
            "function value(){return Array[Symbol.species];}",
            "function value(){return Array[Symbol.species];}",
            "Array[Symbol.species]",
            Some("Array"),
        ),
        (
            "function value(){return Array.length;}",
            "function value(){return Array.length;}",
            "Array.length",
            None,
        ),
        (
            "const map=new Map();function value(){return map.size;}",
            "function value(){return map.size;}",
            "map.size",
            None,
        ),
        (
            "function value(){return new Uint8Array(1).byteLength;}",
            "function value(){return new Uint8Array(1).byteLength;}",
            "new Uint8Array(1).byteLength",
            None,
        ),
    ] {
        let c = cfg(ext, source, marker);
        assert!(c.operands.valid_references());
        assert_eq!(
            facts_at(&c.operands, source, text),
            want.into_iter().collect(),
            "{source}"
        );
        let ids: BTreeSet<_> = c
            .operands
            .standard_callable_values
            .iter()
            .map(|f| f.expression.0)
            .collect();
        assert_eq!(
            ids.len(),
            c.operands.standard_callable_values.len(),
            "one canonical function value per expression"
        );
    }
}
// Contract [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [I3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3).
pair!(
    i1_js_runtime_builtin_values_and_exclusions,
    i1_ts_runtime_builtin_values_and_exclusions,
    builtin_values
);
fn reference(ext: &str) {
    let file = format!("case.{ext}");
    let source = "function run(){return Array.prototype.pop;}";
    let g = Graph::build(&[(&file, source)]);
    let run = g.declaration(&file, "function run");
    let api = g.standard("Array.prototype.pop");
    assert!(
        g.edges
            .iter()
            .any(|e| e.from == run.id && e.to == api.id && e.edge_type == EdgeType::Uses)
    );
    assert!(!g.edges.iter().any(|e| e.from == run.id
        && e.to == api.id
        && matches!(e.edge_type, EdgeType::Calls | EdgeType::Instantiates)));
    assert!(
        !g.edges
            .iter()
            .any(|e| matches!(e.edge_type, EdgeType::Calls | EdgeType::Instantiates)),
        "reference-only fixture has no invocations"
    );
    let at = source.find("Array.prototype.pop").unwrap() as u32;
    assert!(g.extractions.iter().flat_map(|f| &f.relations).any(|r| {
        r.standard_call.as_deref().is_some_and(|s| {
            s.role == StandardCallRole::Reference
                && s.callable.qualified_name() == "Array.prototype.pop"
                && s.invocation_start_byte == at
        })
    }));
}
pair!(
    i1_js_reference_uses_without_invocation,
    i1_ts_reference_uses_without_invocation,
    reference
);
#[test]
fn ts6_erased_type_queries_do_not_create_builtin_value_references() {
    let source = "type Handler=typeof Math.abs;interface Shape{value:typeof Math.max}declare const erased:typeof Math.min;function run(value:typeof Math.abs){return value;}";
    let g = Graph::build(&[("case.ts", source)]);
    assert!(
        !g.nodes
            .iter()
            .any(|n| n.labels.iter().any(|label| label == "standard_library")),
        "all builtin mentions are erased syntax"
    );
    let p = parsed("ts", source);
    let module = p.build_module_cfg("typescript", source.as_bytes()).unwrap();
    let start = source.find("function run").unwrap();
    let function = p
        .build_cfg_for_byte_range("typescript", source.as_bytes(), "run", start, source.len())
        .unwrap();
    assert!(module.operands.standard_callable_values.is_empty());
    assert!(function.operands.standard_callable_values.is_empty());
}
#[test]
fn g6_builtin_fact_references_and_conflicts_are_validated() {
    let source = "function value(){return Math.abs;}";
    let c = cfg("js", source, source);
    assert!(c.operands.valid_references());
    let first = &c.operands.standard_callable_values[0];
    let mut invalid = c.operands.clone();
    invalid
        .standard_callable_values
        .push(StandardCallableValueFact {
            expression: ExpressionId(u32::MAX),
            callable: first.callable,
        });
    assert!(!invalid.valid_references());
    let mut conflict = c.operands.clone();
    conflict
        .standard_callable_values
        .push(StandardCallableValueFact {
            expression: first.expression,
            callable: StandardCallable::from_qualified_name("Math.max").unwrap(),
        });
    assert!(!conflict.valid_references());
}
fn cached(ext: &str) {
    let source =
        "const alias=Math.abs;function first(){return alias;}function second(){return Math.max;}";
    let p = parsed(ext, source);
    let first = "function first(){return alias;}";
    let second = "function second(){return Math.max;}";
    for (name, marker, text, expected) in [
        ("first", first, "alias", "Math.abs"),
        ("second", second, "Math.max", "Math.max"),
    ] {
        let start = source.find(marker).unwrap();
        let by_bytes = p
            .build_cfg_for_byte_range(
                language(ext),
                source.as_bytes(),
                name,
                start,
                start + marker.len(),
            )
            .unwrap();
        let by_name = p.build_cfg(language(ext), source.as_bytes(), name).unwrap();
        let by_lines = p
            .build_cfg_for_node_span(language(ext), source.as_bytes(), name, 1, 1)
            .unwrap();
        for c in [&by_bytes, &by_name, &by_lines] {
            assert_eq!(
                facts_at(&c.operands, source, text),
                BTreeSet::from([expected])
            );
            assert_eq!(c.operands.source_constructible, Some(true));
        }
        let again = p
            .build_cfg_for_byte_range(
                language(ext),
                source.as_bytes(),
                name,
                start,
                start + marker.len(),
            )
            .unwrap();
        assert_eq!(
            by_bytes.operands, again.operands,
            "cached repeated lowering is deterministic"
        );
    }
    assert_eq!(
        facts_at(
            &p.build_module_cfg(language(ext), source.as_bytes())
                .unwrap()
                .operands,
            source,
            "Math.abs"
        ),
        BTreeSet::from(["Math.abs"])
    );
    // Behavior is observed here; once-per-file projection construction is independently reviewed in source.
}
pair!(
    g6_js_cached_entrypoints_preserve_native_facts,
    g6_ts_cached_entrypoints_preserve_native_facts,
    cached
);
struct Loaded {
    graph: Graph,
    storage: CodeGraph,
    icfg: InterproceduralCFG,
    environment: EnvironmentFacts,
    _temp: tempfile::TempDir,
}
fn loaded(ext: &str, source: &str) -> Loaded {
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(&file, source)]);
    let text = graph.source(&file);
    let p = parsed(ext, text);
    let path = graph.root.join(&file);
    let module = graph
        .nodes
        .iter()
        .find(|n| n.node_type == NodeType::File && n.file_path.as_deref() == path.to_str())
        .unwrap()
        .id;
    let mut cfgs = HashMap::from([(
        module,
        p.build_module_cfg(language(ext), text.as_bytes()).unwrap(),
    )]);
    for n in &graph.nodes {
        if n.node_type == NodeType::Function && n.file_path.as_deref() == path.to_str() {
            let (start, end) = (n.start_byte.unwrap() as usize, n.end_byte.unwrap() as usize);
            cfgs.insert(
                n.id,
                p.build_cfg_for_byte_range(
                    language(ext),
                    text.as_bytes(),
                    n.name.as_str(),
                    start,
                    end,
                )
                .unwrap(),
            );
        }
    }
    let procedures: Vec<_> = cfgs
        .iter()
        .map(|(&id, c)| EnvironmentProcedure {
            id,
            operands: &c.operands,
        })
        .collect();
    let facts = p
        .environment_facts(
            language(ext),
            text.as_bytes(),
            module,
            &procedures,
            EnvironmentLimits::default(),
        )
        .unwrap();
    let environment = link_environment_modules(
        vec![EnvironmentModule {
            path: path.to_string_lossy().into_owned(),
            language: language(ext).into(),
            facts,
        }],
        1_000_000,
    );
    let mut original = CodeGraph::new();
    original
        .load(graph.nodes.clone(), graph.edges.clone())
        .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let saved = original.save_snapshot(temp.path()).unwrap();
    let storage = CodeGraph::open_snapshot(&saved).unwrap();
    let icfg = InterproceduralCFG::from_cfg_archive(storage.backend(), cfgs).unwrap();
    Loaded {
        graph,
        storage,
        icfg,
        environment,
        _temp: temp,
    }
}
fn analyze(l: &Loaded) -> OriginAnalysis {
    // Load the caller using a real payload allocation, never an API identity or expected target.
    let caller = l
        .graph
        .nodes
        .iter()
        .find(|n| n.node_type == NodeType::Function && n.name.as_str() == "run")
        .unwrap()
        .id;
    let expressions = &l.icfg.function_cfgs[&caller].operands.expressions;
    let payload = expressions
        .iter()
        .position(|e| e.kind == rgctl_analysis::operands::ExpressionKind::Collection)
        .unwrap();
    let seeds = [OriginSeed {
        value: ValueRef {
            function: caller,
            expression: ExpressionId(payload as u32),
        },
        type_id: None,
    }];
    OriginAnalysis::build_with_environment(
        &l.icfg,
        OriginInputs {
            seeds: &seeds,
            targets: &[],
            members: &[],
            callables: &[],
            constructors: &[],
        },
        &l.environment,
        OriginLimits::default(),
    )
}
fn called(l: &Loaded, q: &OriginAnalysis, ext: &str, text: &str) -> BTreeSet<uuid::Uuid> {
    let file = format!("case.{ext}");
    let caller = l.graph.declaration(&file, "function run").id;
    let source = l.graph.source(&file);
    let ops = &l.icfg.function_cfgs[&caller].operands;
    let sites: Vec<_> = ops
        .calls
        .iter()
        .enumerate()
        .filter(|(_, c)| source.get(c.span.start as usize..c.span.end as usize) == Some(text))
        .map(|(i, _)| i as u32)
        .collect();
    assert_eq!(sites.len(), 1);
    q.callable_targets
        .iter()
        .chain(&q.receiver_targets)
        .filter(|r| r.target.call.caller == caller && r.target.call.site.0 == sites[0])
        .map(|r| r.target.callee)
        .collect()
}
fn wrappers(ext: &str) {
    for body in [
        "const held=[chosen].pop();return held();",
        "const held=Array.prototype.pop.call([chosen]);return held();",
        "const held=Array.prototype.shift.apply([chosen],[]);return held();",
        "const pop=Array.prototype.pop.bind([chosen]);const held=pop();return held();",
        "const held=Reflect.apply(Array.prototype.pop,[chosen],[]);return held();",
        "const result=Reflect.construct(Array,[chosen]);const held=result[0];return held();",
        "const held=Function.prototype.call.call(Array.prototype.pop,[chosen]);return held();",
    ] {
        let source = format!("function chosen(){{}}function decoy(){{}}function run(){{{body}}}");
        let l = loaded(ext, &source);
        let q = analyze(&l);
        let chosen = l
            .graph
            .declaration(&format!("case.{ext}"), "function chosen")
            .id;
        assert_eq!(
            called(&l, &q, ext, "held()"),
            BTreeSet::from([chosen]),
            "{body}"
        );
    }
}
// Contract [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17), [I37](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37): no injected API targets or per-site graph reconstruction.
pair!(
    c17_js_loaded_graph_builtin_adapter_paths,
    c17_ts_loaded_graph_builtin_adapter_paths,
    wrappers
);
fn correlation(ext: &str) {
    let source = "function left(){}function right(){}function decoy(){}function run(){const a=Array.prototype.pop.call([left]);const b=Array.prototype.shift.call([right]);a();b();}";
    let mut l = loaded(ext, source);
    for api in [
        "Array.prototype.pop",
        "Array.prototype.shift",
        "Function.prototype.call",
    ] {
        let id = l.graph.standard(api).id;
        let index = l.icfg.call_graph.id_to_index[&id] as usize;
        l.icfg.call_graph.names[index] = "display renamed".into();
        l.icfg.call_graph.file_paths[index] = "/display/renamed".into();
    }
    let q = analyze(&l);
    let file = format!("case.{ext}");
    assert_eq!(
        called(&l, &q, ext, "a()"),
        BTreeSet::from([l.graph.declaration(&file, "function left").id])
    );
    assert_eq!(
        called(&l, &q, ext, "b()"),
        BTreeSet::from([l.graph.declaration(&file, "function right").id])
    );
}
pair!(
    i1_js_actual_operand_identity_preserves_site_correlation,
    i1_ts_actual_operand_identity_preserves_site_correlation,
    correlation
);
fn factories(ext: &str) {
    for (source, wanted) in [
        (
            "function Maker(){return {owned:new.target};}function run(){const result=Array.from.call(Maker,[]);return result.owned();}",
            "function Maker",
        ),
        (
            "function chosen(){}function Maker(prefix){return {owned:prefix};}function run(){const Bound=Maker.bind(null,chosen);const result=Array.from.call(Bound,[]);return result.owned();}",
            "function chosen",
        ),
    ] {
        let l = loaded(ext, source);
        let q = analyze(&l);
        let expected = l.graph.declaration(&format!("case.{ext}"), wanted).id;
        assert_eq!(
            called(&l, &q, ext, "result.owned()"),
            BTreeSet::from([expected]),
            "{source}"
        );
    }
}
pair!(
    i35_js_effective_construction_and_bound_prefix,
    i35_ts_effective_construction_and_bound_prefix,
    factories
);
fn nonconstructors(ext: &str) {
    for (source, marker) in [
        (
            "function chosen(){}const Maker=()=>({owned:chosen});function run(){const result=Array.from.call(Maker,[chosen]);return result[0]();}",
            "()=>({owned:chosen})",
        ),
        (
            "function chosen(){}const object={Maker(){return {owned:chosen};}};function run(){const result=Array.from.call(object.Maker,[chosen]);return result[0]();}",
            "Maker(){",
        ),
    ] {
        let l = loaded(ext, source);
        let q = analyze(&l);
        let file = format!("case.{ext}");
        let maker = l.graph.declaration(&file, marker).id;
        assert!(
            !q.invocation_transfers
                .iter()
                .any(|r| r.target.callee == maker)
        );
        assert_eq!(
            called(&l, &q, ext, "result[0]()"),
            BTreeSet::from([l.graph.declaration(&file, "function chosen").id])
        );
    }
}
pair!(
    i35_js_nonconstructible_factories_fall_back_without_invocation,
    i35_ts_nonconstructible_factories_fall_back_without_invocation,
    nonconstructors
);
fn archive(ext: &str) {
    let source = "function chosen(){}function run(){const held=Array.prototype.pop.call([chosen]);return held();}";
    let l = loaded(ext, source);
    let mut archive = CfgPdgArchive::default();
    let file = format!("case.{ext}");
    let text = l.graph.source(&file);
    for (&id, cfg) in &l.icfg.function_cfgs {
        let node = l.graph.nodes.iter().find(|n| n.id == id).unwrap();
        let span = cfg.operands.span.unwrap();
        let code = &text[span.start as usize..span.end as usize];
        archive.insert(CfgPdgRecord {
            function_id: id,
            code_hash: rgctl_graph::code_index::hash_code(code),
            function_name: node.name.to_string(),
            file_path: node.file_path.as_deref().map(str::to_owned),
            cfg: Arc::new(cfg.clone()),
            pdg: Arc::new(ProgramDependenceGraph::build(cfg, text.as_bytes()).unwrap()),
        });
    }
    let temp = tempfile::tempdir().unwrap();
    let path = CfgPdgArchive::default_path(temp.path());
    archive.write_to_path(&path).unwrap();
    let reopened = CfgPdgArchive::load_from_path(&path).unwrap();
    for (&id, cfg) in &l.icfg.function_cfgs {
        assert_eq!(reopened.get_cfg(id).unwrap().operands, cfg.operands);
    }
    assert!(rgctl_analysis::cfg::CFG_SEMANTICS_VERSION > 22);
    assert!(ARCHIVE_VERSION > 18);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[4..8].copy_from_slice(&18u32.to_le_bytes());
    let old = path.with_extension("old");
    std::fs::write(&old, bytes).unwrap();
    assert!(
        CfgPdgArchive::load_from_path(&old).is_err(),
        "old positional native layout must be rejected"
    );
    let view = reopened
        .interprocedural_cfg_view(l.storage.backend())
        .unwrap();
    let caller = l.graph.declaration(&file, "function run").id;
    let expressions = &reopened.get_cfg(caller).unwrap().operands.expressions;
    let payload = expressions
        .iter()
        .position(|e| e.kind == rgctl_analysis::operands::ExpressionKind::Collection)
        .unwrap();
    let seeds = [OriginSeed {
        value: ValueRef {
            function: caller,
            expression: ExpressionId(payload as u32),
        },
        type_id: None,
    }];
    let q = OriginAnalysis::build_with_environment(
        &view,
        OriginInputs {
            seeds: &seeds,
            targets: &[],
            members: &[],
            callables: &[],
            constructors: &[],
        },
        &l.environment,
        OriginLimits::default(),
    );
    assert_eq!(
        called(&l, &q, ext, "held()"),
        BTreeSet::from([l.graph.declaration(&file, "function chosen").id])
    );
}
pair!(
    g6_js_native_facts_archive_and_loaded_adapter_roundtrip,
    g6_ts_native_facts_archive_and_loaded_adapter_roundtrip,
    archive
);

// Contract [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1): declaration names are not evaluated references.
fn binding_names(ext: &str) {
    let source = "function run(Array,Function,Number,String,Symbol,WeakRef){return Array;}";
    let file = format!("case.{ext}");
    let g = Graph::build(&[(&file, source)]);
    assert!(
        !g.nodes
            .iter()
            .any(|n| n.labels.iter().any(|x| x == "standard_library"))
    );
    let p = parsed(ext, source);
    let c = p
        .build_cfg_for_byte_range(language(ext), source.as_bytes(), "run", 0, source.len())
        .unwrap();
    assert!(c.operands.standard_callable_values.is_empty());
}
pair!(
    i1_js_binding_names_are_not_builtin_references,
    i1_ts_binding_names_are_not_builtin_references,
    binding_names
);
fn unknown_constructor(ext: &str) {
    let source = "function chosen(){}function Maker(){void this;void new.target;return {owned:chosen};}function run(){return Array.from.call(Maker,[]);}";
    let mut l = loaded(ext, source);
    let file = format!("case.{ext}");
    let maker = l.graph.declaration(&file, "function Maker").id;
    l.icfg
        .function_cfgs
        .get_mut(&maker)
        .unwrap()
        .operands
        .source_constructible = None;
    let q = analyze(&l);
    assert!(
        q.callable_values.iter().any(|v| v.callee == maker),
        "actual source function remains known as a value"
    );
    assert!(
        q.callable_values
            .iter()
            .any(|v| v.callee == l.graph.standard("Array.from").id),
        "actual factory value is available"
    );
    assert!(
        !q.invocation_transfers
            .iter()
            .any(|r| r.target.callee == maker),
        "UUID, this and new.target cannot replace missing constructor capability"
    );
    assert!(
        !q.diagnostics.is_empty(),
        "unknown construction remains qualified"
    );
}
pair!(
    i35_js_unknown_capability_never_guesses_custom_construction,
    i35_ts_unknown_capability_never_guesses_custom_construction,
    unknown_constructor
);
fn graph_identity(ext: &str) {
    let source = "function chosen(){}function run(){const held=Array.prototype.pop.call([chosen]);return held();}";
    for remove in [true, false] {
        let mut l = loaded(ext, source);
        let id = l.graph.standard("Array.prototype.pop").id;
        let mut nodes = l.graph.nodes.clone();
        let mut edges = l.graph.edges.clone();
        if remove {
            nodes.retain(|n| n.id != id);
            edges.retain(|e| e.from != id && e.to != id);
        } else {
            nodes.iter_mut().find(|n| n.id == id).unwrap().start_byte = Some(0);
        }
        let mut storage = CodeGraph::new();
        storage.load(nodes, edges).unwrap();
        l.icfg =
            InterproceduralCFG::from_cfg_archive(storage.backend(), l.icfg.function_cfgs.clone())
                .unwrap();
        let q = analyze(&l);
        assert!(
            q.callable_values
                .iter()
                .any(|v| v.callee == l.graph.standard("Function.prototype.call").id),
            "valid wrapper native fact still activates"
        );
        assert!(
            !q.callable_values.iter().any(|v| v.callee == id),
            "native fact cannot fabricate or bypass validated graph identity"
        );
        assert!(called(&l, &q, ext, "held()").is_empty());
    }
}
pair!(
    i1_js_missing_or_mismatched_graph_identity_stays_unknown,
    i1_ts_missing_or_mismatched_graph_identity_stays_unknown,
    graph_identity
);
// The approved standalone policy permits an ephemeral proof or explicit unknown; it never permits forged facts.
#[test]
fn i1_standalone_builder_has_explicit_safe_value_facts() {
    let source = "function value(){return Math.abs;}";
    let c =
        rgctl_analysis::cfg_builder::build_cfg_for_function("javascript", source, "value").unwrap();
    assert!(c.operands.valid_references());
    let actual = facts_at(&c.operands, source, "Math.abs");
    assert!(actual.is_empty() || actual == BTreeSet::from(["Math.abs"]));
    for fact in &c.operands.standard_callable_values {
        assert_eq!(fact.callable.qualified_name(), "Math.abs");
        let span = c.operands.expressions[fact.expression.0 as usize]
            .span
            .unwrap();
        assert_eq!(&source[span.start as usize..span.end as usize], "Math.abs");
    }
}

// Contract [TS6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts6): value positions survive adjacent erased syntax.
#[test]
fn ts6_mixed_assertion_and_type_arguments_keep_only_runtime_builtin_values() {
    for source in [
        "function value(){return (<typeof Math.abs>Math.max);}",
        "function consume(value){return value;}function value(){return consume<typeof Math.abs>(Math.max);}",
    ] {
        let p = parsed("ts", source);
        let start = source.rfind("function value").unwrap();
        let c = p
            .build_cfg_for_byte_range(
                "typescript",
                source.as_bytes(),
                "value",
                start,
                source.len(),
            )
            .unwrap();
        assert!(facts_at(&c.operands, source, "Math.abs").is_empty());
        assert_eq!(
            facts_at(&c.operands, source, "Math.max"),
            BTreeSet::from(["Math.max"])
        );
        let g = Graph::build(&[("case.ts", source)]);
        g.standard("Math.max");
        assert!(
            !g.nodes
                .iter()
                .any(|n| n.labels.iter().any(|x| x == "standard_library")
                    && n.qualified_name.as_deref() == Some("Math.abs"))
        );
    }
}
fn reference_cache(ext: &str) {
    use rgctl_extraction::{Extractor, FactsCache, GraphBuilder};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(format!("case.{ext}"));
    let source = b"export function run(){return Array.prototype.pop;}";
    std::fs::write(&path, source).unwrap();
    let cache = Arc::new(FactsCache::new());
    let cold_extractor = Extractor::new(Arc::clone(Graph::registry()))
        .with_repo_root(temp.path())
        .with_facts_cache(Arc::clone(&cache));
    let cold = cold_extractor
        .extract_file_with_source(&path, source.to_vec())
        .unwrap();
    assert_eq!(cache.miss_count(), 1);
    let saved = temp.path().join("facts.bin");
    cache.save_to_path(&saved).unwrap();
    let loaded_cache = Arc::new(FactsCache::load_from_path(&saved).unwrap());
    let warm_extractor = Extractor::new(Arc::clone(Graph::registry()))
        .with_repo_root(temp.path())
        .with_facts_cache(Arc::clone(&loaded_cache));
    let warm = warm_extractor
        .extract_file_with_source(&path, source.to_vec())
        .unwrap();
    assert_eq!(loaded_cache.hit_count(), 1);
    let refs = |e: &rgctl_extraction::FileExtraction| {
        e.relations
            .iter()
            .filter(|r| {
                r.standard_call
                    .as_deref()
                    .is_some_and(|s| s.role == StandardCallRole::Reference)
            })
            .map(|r| {
                serde_json::to_string(&(r.from.as_str(), &r.standard_call, &r.location)).unwrap()
            })
            .collect::<BTreeSet<_>>()
    };
    let before = refs(&cold);
    assert!(
        before.iter().any(|s| s.contains("Reference")),
        "real reference evidence exists"
    );
    assert_eq!(before, refs(&warm));
    let mut a = GraphBuilder::new();
    cold_extractor.populate_graph(&[cold], &mut a).unwrap();
    let (an, ae) = a.into_graph();
    let mut b = GraphBuilder::new();
    warm_extractor.populate_graph(&[warm], &mut b).unwrap();
    let (bn, be) = b.into_graph();
    assert_eq!(
        an.iter().map(|n| n.id).collect::<BTreeSet<_>>(),
        bn.iter().map(|n| n.id).collect()
    );
    assert_eq!(
        ae.iter()
            .map(|e| (e.from, e.to, e.edge_type))
            .collect::<std::collections::HashSet<_>>(),
        be.iter().map(|e| (e.from, e.to, e.edge_type)).collect()
    );
    let mut bytes = std::fs::read(&saved).unwrap();
    let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    assert!(version > 33);
    bytes[8..12].copy_from_slice(&33u32.to_le_bytes());
    let old = temp.path().join("old-facts.bin");
    std::fs::write(&old, bytes).unwrap();
    assert!(FactsCache::load_from_path(&old).is_err());
}
// Contract [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6), [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1).
pair!(
    g6_js_reference_extraction_cache_roundtrip,
    g6_ts_reference_extraction_cache_roundtrip,
    reference_cache
);
