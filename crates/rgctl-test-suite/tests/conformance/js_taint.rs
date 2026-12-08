//! Phase 13-style JavaScript/TypeScript analysis: CFG depth, taint, and call relations.

use rgctl::analysis::{
    ProgramDependenceGraph, TaintAnalyzer, TaintSink, TaintSource, build_cfg_for_function,
    canonical_language_id, cfg_language_id_from_path,
};
use rgctl_lang_javascript::JavaScriptPlugin;
use rgctl_lang_typescript::TypeScriptPlugin;
use rgctl_plugin_api::{LanguagePlugin, Relation, RelationType, Symbol, SymbolType};
use std::path::Path;

fn assert_plugin_direct_call_targets(symbols: &[Symbol], relations: &[Relation]) {
    let declaration = |name: &str| {
        symbols
            .iter()
            .find(|symbol| symbol.symbol_type == SymbolType::Function && symbol.name == name)
            .unwrap_or_else(|| panic!("missing {name} declaration"))
            .qualified_name
            .as_deref()
            .expect("module-qualified declaration")
    };
    let calls: Vec<_> = relations
        .iter()
        .filter(|relation| relation.relation_type == RelationType::Calls)
        .collect();
    assert_eq!(
        calls.len(),
        2,
        "expected exactly the two source calls: {calls:?}"
    );
    for target in ["validate", "persist"] {
        assert!(
            calls.iter().any(|relation| {
                relation.from == declaration("register")
                    && relation.to == declaration(target)
                    && !relation.indirect_call
            }),
            "missing exact direct call to {}: {calls:?}",
            declaration(target)
        );
    }
}

#[test]
fn javascript_cfg_language_profile_maps_extension() {
    assert_eq!(canonical_language_id("js"), Some("javascript"));
    assert_eq!(
        cfg_language_id_from_path(Path::new("src/routes/auth.js")),
        Some("javascript")
    );
}

#[test]
fn typescript_cfg_language_profile_maps_extension() {
    assert_eq!(canonical_language_id("ts"), Some("typescript"));
    assert_eq!(
        cfg_language_id_from_path(Path::new("src/routes/auth.ts")),
        Some("typescript")
    );
}

// Contract: [F12](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Native CFG/PDG: exact JavaScript source/sink nodes, vulnerable path and clean-data control.
#[test]
fn f12_javascript_taint_detects_http_to_sql_flow() {
    let code = r#"
function bad(req, db) {
    const id = req.params.id;
    db.query("SELECT * FROM users WHERE id = " + id);
}
"#;
    let cfg = build_cfg_for_function("javascript", code, "bad").unwrap();
    let pdg = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();
    let mut analyzer = TaintAnalyzer::new(&pdg, &cfg);
    analyzer.detect_patterns("javascript");
    let flows = analyzer.analyze();
    assert_eq!(flows.len(), 1, "one exact source-to-sink flow: {flows:?}");
    let flow = &flows[0];
    assert_eq!(flow.source_type, TaintSource::HttpParameter);
    assert_eq!(flow.sink_type, TaintSink::SqlQuery);
    assert_eq!(
        pdg.nodes[&flow.source].statement.text.trim(),
        "const id = req.params.id;"
    );
    assert_eq!(
        pdg.nodes[&flow.sink].statement.text.trim(),
        r#"db.query("SELECT * FROM users WHERE id = " + id)"#
    );
    assert!(flow.path.contains(&flow.source) && flow.path.contains(&flow.sink));
    assert!(flow.is_vulnerable());

    let clean = code.replace("\"SELECT * FROM users WHERE id = \" + id", "\"SELECT 1\"");
    assert_ne!(clean, code, "negative control changes the sink argument");
    let clean_cfg = build_cfg_for_function("javascript", &clean, "bad").unwrap();
    let clean_pdg = ProgramDependenceGraph::build(&clean_cfg, clean.as_bytes()).unwrap();
    let mut clean_analyzer = TaintAnalyzer::new(&clean_pdg, &clean_cfg);
    clean_analyzer.detect_patterns("javascript");
    assert!(
        clean_analyzer.analyze().is_empty(),
        "unrelated HTTP read must not taint a constant query"
    );
}

// Contract: [F12](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Native CFG/PDG: exact TypeScript source/sink nodes, vulnerable path and clean-data control.
#[test]
fn f12_typescript_taint_detects_http_to_sql_flow() {
    let code = r#"
function bad(req: any, db: any) {
    const id = req.body.id;
    db.execute("SELECT * FROM users WHERE id = " + id);
}
"#;
    let cfg = build_cfg_for_function("typescript", code, "bad").unwrap();
    let pdg = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();
    let mut analyzer = TaintAnalyzer::new(&pdg, &cfg);
    analyzer.detect_patterns("typescript");
    let flows = analyzer.analyze();
    assert_eq!(flows.len(), 1, "one exact source-to-sink flow: {flows:?}");
    let flow = &flows[0];
    assert_eq!(flow.source_type, TaintSource::HttpParameter);
    assert_eq!(flow.sink_type, TaintSink::SqlQuery);
    assert_eq!(
        pdg.nodes[&flow.source].statement.text.trim(),
        "const id = req.body.id;"
    );
    assert_eq!(
        pdg.nodes[&flow.sink].statement.text.trim(),
        r#"db.execute("SELECT * FROM users WHERE id = " + id)"#
    );
    assert!(flow.path.contains(&flow.source) && flow.path.contains(&flow.sink));
    assert!(flow.is_vulnerable());

    let clean = code.replace("\"SELECT * FROM users WHERE id = \" + id", "\"SELECT 1\"");
    assert_ne!(clean, code, "negative control changes the sink argument");
    let clean_cfg = build_cfg_for_function("typescript", &clean, "bad").unwrap();
    let clean_pdg = ProgramDependenceGraph::build(&clean_cfg, clean.as_bytes()).unwrap();
    let mut clean_analyzer = TaintAnalyzer::new(&clean_pdg, &clean_cfg);
    clean_analyzer.detect_patterns("typescript");
    assert!(
        clean_analyzer.analyze().is_empty(),
        "unrelated HTTP read must not taint a constant query"
    );
}

// Contract: [C1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c1)
// Plugin extraction: JavaScript exact qualified register/validate/persist
// declarations and call pairs.
#[test]
fn c1_javascript_plugin_extracts_call_relations() {
    let source = br#"
function register() {
    validate();
    persist();
}

function validate() {}
function persist() {}
"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let path = Path::new("svc.js");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    assert_plugin_direct_call_targets(&symbols, &relations);
    let calls: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| r.relation_type == RelationType::Calls)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(
        calls,
        [
            ("svc.register", "svc.validate"),
            ("svc.register", "svc.persist")
        ]
        .into_iter()
        .collect()
    );
    let functions: std::collections::BTreeSet<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Function)
        .map(|s| s.qualified_name.as_deref().expect("source function name"))
        .collect();
    assert_eq!(
        functions,
        ["svc.register", "svc.validate", "svc.persist"]
            .into_iter()
            .collect()
    );
}

// Contract: [C1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c1)
// Plugin extraction: TypeScript exact qualified register/validate/persist
// declarations and call pairs.
#[test]
fn c1_typescript_plugin_extracts_call_relations() {
    let source = br#"
function register(): void {
    validate();
    persist();
}

function validate(): void {}
function persist(): void {}
"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let path = Path::new("svc.ts");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    assert_plugin_direct_call_targets(&symbols, &relations);
    let calls: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| r.relation_type == RelationType::Calls)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(
        calls,
        [
            ("svc.register", "svc.validate"),
            ("svc.register", "svc.persist")
        ]
        .into_iter()
        .collect()
    );
    let functions: std::collections::BTreeSet<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Function)
        .map(|s| s.qualified_name.as_deref().expect("source function name"))
        .collect();
    assert_eq!(
        functions,
        ["svc.register", "svc.validate", "svc.persist"]
            .into_iter()
            .collect()
    );
}

// Contract: [F6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f6)
// Native CFG: exact return values and case branch predicates; fallthrough
// variants separate.
#[test]
fn f6_javascript_switch_cfg_has_multiple_branches() {
    let code = r#"
function classify(v) {
    switch (v) {
        case 1:
            return "one";
        case 2:
            return "two";
        default:
            return "other";
    }
}
"#;
    let cfg = build_cfg_for_function("javascript", code, "classify").unwrap();
    let returns: Vec<_> = cfg
        .blocks
        .values()
        .flat_map(|b| b.statements.iter())
        .filter(|s| s.kind == rgctl_analysis::cfg::StatementKind::Return)
        .map(|s| s.text.trim())
        .collect();
    assert_eq!(
        returns
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
        [r#"return "one";"#, r#"return "two";"#, r#"return "other";"#]
            .into_iter()
            .collect()
    );
    let branches = cfg
        .edges
        .iter()
        .filter(|e| e.edge_type == rgctl_analysis::cfg::CfgEdgeType::IfTrue)
        .count();
    assert_eq!(branches, 2, "one equality branch for each non-default case");
}
