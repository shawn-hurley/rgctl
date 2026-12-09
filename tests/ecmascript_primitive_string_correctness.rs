//! Approved primitive String input proof; review and freeze before implementation.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/flow_support.rs"]
mod flow_support;
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use flow_support::Native;
use rgctl_analysis::{
    cfg::ControlFlowGraph,
    cfg_builder::{ParsedSourceFile, build_cfg_for_function},
    cfg_pdg_archive::{ARCHIVE_VERSION, CfgPdgArchive, CfgPdgRecord},
    operands::{ExpressionId, ExpressionKind, FunctionOperands, OperandLanguage},
    pdg::ProgramDependenceGraph,
    value_origins::{OriginAnalysis, OriginInputs, OriginLimits, OriginSeed},
};
use rgctl_graph::{CodeGraph, schema::NodeType};
use std::{collections::BTreeSet, sync::Arc};
use support::Graph;
fn language(ext: &str) -> &'static str {
    if ext == "ts" {
        "typescript"
    } else {
        "javascript"
    }
}
fn parsed(ext: &str, source: &str) -> ParsedSourceFile {
    let registry = Graph::registry();
    let file = format!("case.{ext}");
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
fn cfg(ext: &str, source: &str) -> ControlFlowGraph {
    parsed(ext, source)
        .build_cfg(language(ext), source.as_bytes(), "run")
        .unwrap()
}
fn strings(facts: &FunctionOperands, source: &str) -> BTreeSet<String> {
    assert!(facts.valid_references());
    assert!(
        facts
            .primitive_string_literals
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0)
    );
    facts
        .primitive_string_literals
        .iter()
        .map(|id| {
            let expression = &facts.expressions[id.0 as usize];
            assert_eq!(expression.kind, ExpressionKind::Literal);
            let span = expression
                .span
                .expect("actual primitive String source span");
            source[span.start as usize..span.end as usize].to_owned()
        })
        .collect()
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
fn classification(ext: &str) {
    let source =
        r#"function run(){const first='one';const empty="";const escaped='\u0061';return first;}"#;
    let facts = cfg(ext, source).operands;
    assert_eq!(facts.primitive_string_literals.len(), 3);
    assert_eq!(
        strings(&facts, source),
        BTreeSet::from(["'one'".into(), "\"\"".into(), "'\\u0061'".into()])
    );
}
// Contracts: [L2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2), [I24](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24).
pair!(
    l2_i24_js_primitive_string_literals_keep_actual_source_identity,
    l2_i24_ts_primitive_string_literals_keep_actual_source_identity,
    classification
);
fn exclusions(ext: &str) {
    let source = "function run(){const number=1;const flag=true;const missing=null;const big=1n;const regex=/x/;const template=`word`;const boxed=new String();return [number,flag,missing,big,regex,template,boxed];}";
    let facts = cfg(ext, source).operands;
    assert!(
        facts.primitive_string_literals.is_empty(),
        "non-String-literal values stay unproved"
    );
    assert!(facts.valid_references());
}
// Contract: [L2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2). This contract initially excludes template and boxed String values.
pair!(
    l2_js_other_literals_and_boxed_strings_are_not_literal_string_proof,
    l2_ts_other_literals_and_boxed_strings_are_not_literal_string_proof,
    exclusions
);
// Contract: [T1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#t1). Erased strings do not denote runtime values.
#[test]
fn t1_i24_ts_erased_type_import_and_assertion_strings_do_not_gain_proof() {
    let source = r#"export {};function run(): "runtime" | "returnType" | "assertedType" {type Local="localType";type Query=typeof import("./case");const value="runtime" as "runtime" | "assertedType";return value;}"#;
    assert_eq!(
        cfg("ts", source).operands.primitive_string_literals.len(),
        1
    );
    assert_eq!(
        strings(&cfg("ts", source).operands, source),
        BTreeSet::from(["\"runtime\"".into()])
    );
}
fn entrypoints(ext: &str) {
    let source = "const moduleValue='module';\nfunction run(){return 'function';}\nclass Item{constructor(){this.value='constructor';}}";
    let file = parsed(ext, source);
    assert_eq!(
        strings(
            &file
                .build_module_cfg(language(ext), source.as_bytes())
                .unwrap()
                .operands,
            source
        ),
        BTreeSet::from(["'module'".into()])
    );
    let marker = "function run(){return 'function';}";
    let start = source.find(marker).unwrap();
    let functions = [
        file.build_cfg(language(ext), source.as_bytes(), "run")
            .unwrap(),
        file.build_cfg_for_byte_range(
            language(ext),
            source.as_bytes(),
            "run",
            start,
            start + marker.len(),
        )
        .unwrap(),
        file.build_cfg_for_node_span(language(ext), source.as_bytes(), "run", 2, 2)
            .unwrap(),
        build_cfg_for_function(language(ext), source, "run").unwrap(),
    ];
    for function in functions {
        assert_eq!(
            strings(&function.operands, source),
            BTreeSet::from(["'function'".into()])
        );
    }
    let marker = "constructor(){this.value='constructor';}";
    let start = source.find(marker).unwrap();
    let constructor = file
        .build_cfg_for_byte_range(
            language(ext),
            source.as_bytes(),
            "constructor",
            start,
            start + marker.len(),
        )
        .unwrap();
    assert_eq!(
        strings(&constructor.operands, source),
        BTreeSet::from(["'constructor'".into()])
    );
}
// Contracts: [L2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2), [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6).
pair!(
    g6_js_string_proof_is_consistent_across_native_build_entrypoints,
    g6_ts_string_proof_is_consistent_across_native_build_entrypoints,
    entrypoints
);
// Contract: [L2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2). Equal contents do not collapse distinct source occurrences.
#[test]
fn l2_duplicate_literal_occurrences_keep_distinct_expression_ids_and_spans() {
    for ext in ["js", "ts"] {
        let source =
            "function run(){const first='same';const second='same';return [first,second];}";
        let facts = cfg(ext, source).operands;
        assert_eq!(facts.primitive_string_literals.len(), 2);
        let spans: BTreeSet<_> = facts
            .primitive_string_literals
            .iter()
            .map(|id| {
                let span = facts.expressions[id.0 as usize].span.unwrap();
                (span.start, span.end)
            })
            .collect();
        assert_eq!(spans.len(), 2);
        assert!(facts.valid_references());
    }
}
// Contract: [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6). Missing proof remains Unknown.
#[test]
fn g6_default_and_foreign_native_facts_have_no_string_literal_proof() {
    let manual = FunctionOperands::default();
    assert!(manual.primitive_string_literals.is_empty());
    assert!(manual.valid_references());
    for (lang, source) in [
        ("python", "def run():\n    return 'text'\n"),
        ("cpp", "void run(){const char* value=\"text\";}"),
    ] {
        let facts = build_cfg_for_function(lang, source, "run")
            .unwrap()
            .operands;
        assert!(facts.primitive_string_literals.is_empty());
    }
}
// Contract: [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6). Validate the new proof separately from ordinary Literal facts.
#[test]
fn g6_malformed_and_foreign_string_literal_proof_is_rejected() {
    let original = cfg("js", "function run(){return ['left','right'];}").operands;
    assert_eq!(original.primitive_string_literals.len(), 2);
    assert!(original.valid_references());
    let mut invalid = original.clone();
    invalid.primitive_string_literals = vec![ExpressionId(u32::MAX)];
    assert!(!invalid.valid_references());
    let mut invalid = original.clone();
    invalid
        .primitive_string_literals
        .push(invalid.primitive_string_literals[0]);
    assert!(!invalid.valid_references());
    let mut invalid = original.clone();
    invalid.primitive_string_literals.reverse();
    assert!(!invalid.valid_references());
    let collection = original
        .expressions
        .iter()
        .position(|e| e.kind == ExpressionKind::Collection)
        .unwrap();
    let mut invalid = original.clone();
    invalid.primitive_string_literals = vec![ExpressionId(collection as u32)];
    assert!(!invalid.valid_references());
    let mut invalid = original.clone();
    let literal = invalid.primitive_string_literals[0];
    invalid.expressions[literal.0 as usize].span = None;
    assert!(!invalid.valid_references());
    for span in [
        rgctl_analysis::operands::OperandSpan { start: 1, end: 1 },
        rgctl_analysis::operands::OperandSpan { start: 2, end: 1 },
    ] {
        let mut invalid = original.clone();
        let literal = invalid.primitive_string_literals[0];
        invalid.expressions[literal.0 as usize].span = Some(span);
        assert!(!invalid.valid_references());
    }
    let mut foreign = original.clone();
    foreign.language = OperandLanguage::Python;
    foreign.source_constructible = None;
    foreign.standard_callable_values.clear();
    foreign.dense_array_literals.clear();
    assert!(!foreign.valid_references());
    foreign.primitive_string_literals.clear();
    assert!(foreign.valid_references());
}
// Contract: [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6). Named-format omission is Unknown; positional archives use explicit version rejection.
#[test]
fn g6_named_serde_missing_string_proof_defaults_empty() {
    let original = cfg("js", "function run(){return 'value';}").operands;
    assert_eq!(original.primitive_string_literals.len(), 1);
    let mut encoded = serde_json::to_value(&original).unwrap();
    assert!(
        encoded
            .as_object_mut()
            .unwrap()
            .remove("primitive_string_literals")
            .is_some()
    );
    let decoded: FunctionOperands = serde_json::from_value(encoded).unwrap();
    let mut expected = original;
    expected.primitive_string_literals.clear();
    assert_eq!(decoded, expected);
    assert!(decoded.valid_references());
}
const EXEC: &str = "{exec:function selected(input){void this;return null;}}";
fn module(native: &Native, ext: &str) -> uuid::Uuid {
    let path = native.graph.root.join(format!("case.{ext}"));
    native
        .graph
        .nodes
        .iter()
        .find(|n| n.node_type == NodeType::File && n.file_path.as_deref() == path.to_str())
        .unwrap()
        .id
}
fn alias_input(ext: &str) {
    let source = format!(
        "const regex={EXEC};function run(){{const text='x';const alias=text;return RegExp.prototype.test.call(regex,alias);}}"
    );
    let native = Native::build(ext, &source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let regex = native.expression(module(&native, ext), EXEC);
    let input = native.expression(run, "'x'");
    let origins = native.origins(&[regex, input]);
    Native::assert_origins(&origins, native.formal(selected, "input"), &[input]);
    Native::assert_origins(&origins, native.formal(selected, "this"), &[regex]);
}
// Contract: [I24](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24). Native aliases retain actual String identity, without source reparsing.
pair!(
    i24_js_aliased_string_reaches_selected_exec_input,
    i24_ts_aliased_string_reaches_selected_exec_input,
    alias_input
);
fn mixed_input(ext: &str, string_indirect: bool) {
    // Different producer/return paths exercise initial and replayed origins.
    // No queue ordering or source-level branch outcome is part of the oracle.
    let (producer, first, second) = if string_indirect {
        ("function produce(){return 'x';}", "produce()", "{marker:1}")
    } else {
        ("function produce(){return {marker:1};}", "'x'", "produce()")
    };
    let source = format!(
        "{producer}const regex={EXEC};function run(flag){{const first={first};const second={second};const input=flag?first:second;return RegExp.prototype.test.call(regex,input);}}"
    );
    let native = Native::build(ext, &source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let produce = native.function(&file, "function produce");
    let regex = native.expression(module(&native, ext), EXEC);
    let string = native.expression(if string_indirect { produce } else { run }, "'x'");
    let object = native.expression(if string_indirect { run } else { produce }, "{marker:1}");
    let origins = native.origins(&[regex, string, object]);
    Native::assert_origins(&origins, native.formal(selected, "input"), &[string]);
    Native::assert_origins(&origins, native.formal(selected, "this"), &[regex]);
}
// Contract: [I24](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24). Generated string values never alias their converted input objects.
#[test]
fn i24_mixed_string_direct_and_object_return_origins_are_filtered() {
    for ext in ["js", "ts"] {
        mixed_input(ext, false);
    }
}
// Contract: [I24](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24). A later String producer must not create an unconditional transfer for other origins.
#[test]
fn i24_mixed_string_return_and_object_direct_origins_are_filtered() {
    for ext in ["js", "ts"] {
        mixed_input(ext, true);
    }
}
// Contract: [I24](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24). Clearing a proof does not turn every Literal into a String.
#[test]
fn i24_missing_literal_proof_retains_unknown_without_value_identity_fallback() {
    for ext in ["js", "ts"] {
        let source = format!(
            "const regex={EXEC};function run(){{const text='x';return RegExp.prototype.test.call(regex,text);}}"
        );
        let mut native = Native::build(ext, &source);
        let file = format!("case.{ext}");
        let run = native.function(&file, "function run");
        let selected = native.function(&file, "function selected");
        let regex = native.expression(module(&native, ext), EXEC);
        let input = native.expression(run, "'x'");
        for cfg in native.icfg.function_cfgs.values_mut() {
            cfg.operands.primitive_string_literals.clear();
        }
        let origins = native.origins(&[regex, input]);
        Native::assert_origins(&origins, native.formal(selected, "input"), &[]);
        assert!(
            origins.diagnostics.iter().any(|d| matches!(
                d,
                rgctl_analysis::value_origins::OriginDiagnostic::UnsupportedCallableArguments(_)
            )),
            "missing identity proof remains qualified"
        );
    }
}
fn archive(ext: &str) {
    let source = format!(
        "const regex={EXEC};function run(){{const text='x';return RegExp.prototype.test.call(regex,text);}}"
    );
    let native = Native::build(ext, &source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let selected = native.function(&file, "function selected");
    let text = native.graph.source(&file);
    let regex = native.expression(module(&native, ext), EXEC);
    let input = native.expression(run, "'x'");
    let seeds = [
        OriginSeed {
            value: regex,
            type_id: None,
        },
        OriginSeed {
            value: input,
            type_id: None,
        },
    ];
    let mut archive = CfgPdgArchive::default();
    for (&id, cfg) in &native.icfg.function_cfgs {
        let node = native.graph.nodes.iter().find(|n| n.id == id).unwrap();
        let span = cfg.operands.span.unwrap();
        archive.insert(CfgPdgRecord {
            function_id: id,
            code_hash: rgctl_graph::code_index::hash_code(
                &text[span.start as usize..span.end as usize],
            ),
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
    assert!(rgctl_analysis::cfg::CFG_SEMANTICS_VERSION > 25);
    assert!(ARCHIVE_VERSION > 19);
    for (&id, cfg) in &native.icfg.function_cfgs {
        assert_eq!(reopened.get_cfg(id).unwrap().operands, cfg.operands);
    }
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[4..8].copy_from_slice(&19u32.to_le_bytes());
    let old = path.with_extension("old");
    std::fs::write(&old, bytes).unwrap();
    assert!(CfgPdgArchive::load_from_path(&old).is_err());
    let mut graph = CodeGraph::new();
    graph
        .load(native.graph.nodes.clone(), native.graph.edges.clone())
        .unwrap();
    let snapshot = graph.save_snapshot(temp.path()).unwrap();
    let storage = CodeGraph::open_snapshot(&snapshot).unwrap();
    let view = reopened
        .interprocedural_cfg_view(storage.backend())
        .unwrap();
    let origins = OriginAnalysis::build_with_environment(
        &view,
        OriginInputs {
            seeds: &seeds,
            targets: &native.targets,
            members: &[],
            callables: &[],
            constructors: &[],
        },
        &native.environment,
        OriginLimits::default(),
    );
    assert!(
        origins
            .origins(native.formal(selected, "input"))
            .iter()
            .any(|id| origins.seeds[id.0 as usize].value == input)
    );
    assert!(
        !origins
            .origins(native.formal(selected, "input"))
            .iter()
            .any(|id| origins.seeds[id.0 as usize].value == regex)
    );
}
// Contracts: [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6), [I24](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24). Query the loaded graph/native archive without source input.
pair!(
    g6_i24_js_primitive_string_archive_and_loaded_binding_roundtrip,
    g6_i24_ts_primitive_string_archive_and_loaded_binding_roundtrip,
    archive
);
