//! Persistence is a separate responsibility: store/reopen must retain native
//! procedural facts and source-derived invocation mappings without reparsing.
use super::flow_support::Native;
use rgctl_analysis::{
    call_bindings::{CallBindings, TransferKind},
    cfg_pdg_archive::{CfgPdgArchive, CfgPdgRecord},
};
use rgctl_graph::backend::MemoryBackend;
use std::{collections::BTreeSet, sync::Arc};

fn procedural_roundtrip(ext: &str) {
    let source = "function choose(first,second){if(first){return second;}return first;} function run(){const left={left:1};const right={right:2};return choose(left,right);}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let choose = native.function(&file, "function choose");
    let targets: Vec<_> = native
        .targets
        .iter()
        .filter(|t| t.call.caller == run)
        .copied()
        .collect();
    assert_eq!(
        targets.len(),
        1,
        "source extraction supplies one site-specific target"
    );
    assert_eq!(targets[0].callee, choose);
    let mut backend = MemoryBackend::new();
    backend
        .insert_nodes_batch(native.graph.nodes.clone())
        .unwrap();
    backend
        .insert_edges_batch(native.graph.edges.clone())
        .unwrap();
    let mut archive = CfgPdgArchive::default();
    for (&id, cfg) in &native.icfg.function_cfgs {
        let node = native.graph.nodes.iter().find(|n| n.id == id).unwrap();
        let span = cfg.operands.span.expect("source-owned CFG");
        let bytes = &native.graph.source(&file).as_bytes()[span.start as usize..span.end as usize];
        archive.insert(CfgPdgRecord {
            function_id: id,
            code_hash: rgctl_graph::code_index::hash_code(std::str::from_utf8(bytes).unwrap()),
            function_name: node.name.to_string(),
            file_path: node.file_path.as_deref().map(str::to_owned),
            cfg: Arc::new(cfg.clone()),
            pdg: Arc::new(native.pdgs[&id].clone()),
        });
    }
    let temp = tempfile::tempdir().unwrap();
    let path = CfgPdgArchive::default_path(temp.path());
    archive.write_to_path(&path).unwrap();
    let loaded = CfgPdgArchive::load_from_path(&path).unwrap();
    for (&id, original) in &native.icfg.function_cfgs {
        let restored = loaded
            .get_cfg(id)
            .expect("same source owner is addressable after reopen");
        assert_eq!(
            restored.operands, original.operands,
            "call sites, native identities, local anchors, arguments and return operands survive"
        );
        assert_eq!(restored.entry, original.entry);
        assert_eq!(restored.exits, original.exits);
        assert_eq!(restored.edges, original.edges);
        assert_eq!(
            restored.blocks.keys().copied().collect::<BTreeSet<_>>(),
            original.blocks.keys().copied().collect()
        );
        for (&block, body) in &original.blocks {
            assert_eq!(restored.blocks[&block].statements, body.statements);
        }
        let before = &native.pdgs[&id];
        let after = loaded.get_pdg(id).expect("same source PDG is addressable");
        assert_eq!(after.data_deps, before.data_deps);
        assert_eq!(after.control_deps, before.control_deps);
        assert_eq!(
            after.nodes.keys().copied().collect::<BTreeSet<_>>(),
            before.nodes.keys().copied().collect()
        );
        for (&node, original) in &before.nodes {
            let restored = &after.nodes[&node];
            assert_eq!(restored.block, original.block);
            assert_eq!(restored.statement, original.statement);
            assert_eq!(restored.used_vars, original.used_vars);
            assert_eq!(restored.defined_vars, original.defined_vars);
        }
    }
    assert!(
        !native.pdgs[&choose].data_deps.is_empty(),
        "fixture has real dependencies to preserve"
    );
    assert!(
        !native.pdgs[&choose].control_deps.is_empty(),
        "fixture has real control dependence to preserve"
    );
    let view = loaded.interprocedural_cfg_view(&backend).unwrap();
    let mut fresh = CallBindings::new(&native.icfg);
    let mut reopened = view.call_bindings();
    let before = fresh.bind_invocation(targets[0]).unwrap();
    let after = reopened.bind_invocation(targets[0]).unwrap();
    let transfers = before.transfers.slice(fresh.transfers()).unwrap();
    assert_eq!(
        transfers
            .iter()
            .filter(|t| t.kind == TransferKind::ActualToFormal)
            .count(),
        2,
        "both actuals have real mappings"
    );
    assert!(
        transfers
            .iter()
            .any(|t| matches!(t.kind, TransferKind::ReturnToResult { .. })),
        "native return maps to this result"
    );
    assert_eq!(
        after.transfers.slice(reopened.transfers()).unwrap(),
        transfers
    );
    assert_eq!(
        after.diagnostics.slice(reopened.diagnostics()).unwrap(),
        before.diagnostics.slice(fresh.diagnostics()).unwrap()
    );
}
// Contract: [G6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6)
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Contract: [F7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f7)
// Layer: procedural persistence. Actual source extraction selects the invocation;
// archive reopen preserves CFG/PDG/operands and recomputed actual/formal/result
// transfers when the same source-selected target is supplied again. Target
// selection is retained by this test, not recovered from the procedural archive.
// This supplements supplied-target archive tests; no lazy/eager, graph-snapshot,
// environment-persistence, or incremental invalidation equivalence is claimed.
#[test]
fn g6_js_source_selected_procedural_archive_parity() {
    procedural_roundtrip("js");
}
// Contract: [G6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6)
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Contract: [F7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f7)
// Layer: procedural persistence; TypeScript counterpart with the same scoped assertions.
#[test]
fn g6_ts_source_selected_procedural_archive_parity() {
    procedural_roundtrip("ts");
}
