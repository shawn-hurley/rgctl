//! Eager native construction and lazy selected-source construction must agree.
//! A same-named nested callable makes source selection observable, beyond counts.
use super::flow_support::Native;
use rgctl_analysis::{
    cfg::ControlFlowGraph,
    cfg_pdg_archive::{EnsureCfgPdgOpts, ensure_cfg_pdg_for_source},
    pdg::ProgramDependenceGraph,
};
use std::collections::BTreeSet;
fn same_procedure(
    before: &ControlFlowGraph,
    after: &ControlFlowGraph,
    left: &ProgramDependenceGraph,
    right: &ProgramDependenceGraph,
) {
    assert_eq!(
        before.operands, after.operands,
        "native operands and statement anchors agree"
    );
    assert_eq!(before.entry, after.entry);
    assert_eq!(before.exits, after.exits);
    let edges = |cfg: &ControlFlowGraph| {
        cfg.edges
            .iter()
            .map(|e| (e.from, e.to, e.edge_type as u8))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        edges(before),
        edges(after),
        "control-flow relationships, not only block counts"
    );
    assert_eq!(
        before.blocks.keys().copied().collect::<BTreeSet<_>>(),
        after.blocks.keys().copied().collect()
    );
    for (&id, block) in &before.blocks {
        assert_eq!(block.statements, after.blocks[&id].statements);
    }
    assert_eq!(
        left.nodes.keys().copied().collect::<BTreeSet<_>>(),
        right.nodes.keys().copied().collect()
    );
    for (&id, node) in &left.nodes {
        let other = &right.nodes[&id];
        assert_eq!(node.statement, other.statement);
        assert_eq!(node.block, other.block);
        assert_eq!(node.used_vars, other.used_vars);
        assert_eq!(node.defined_vars, other.defined_vars);
    }
    let data = |pdg: &ProgramDependenceGraph| {
        pdg.data_deps
            .iter()
            .map(|e| {
                (
                    e.from,
                    e.to,
                    e.variable.clone(),
                    e.dep_type as u8,
                    e.loop_carried,
                )
            })
            .collect::<BTreeSet<_>>()
    };
    let control = |pdg: &ProgramDependenceGraph| {
        pdg.control_deps
            .iter()
            .map(|e| (e.controller, e.dependent))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(data(left), data(right));
    assert_eq!(control(left), control(right));
}
fn selected_entry_paths(ext: &str, language: &str) {
    let source = "function holder(){function run(){return noise();}return run;}function run(first,second){function nested(){return hidden();}return consume(first,second);}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let selected = native
        .graph
        .declaration(&file, "function run(first,second)");
    let eager = &native.icfg.function_cfgs[&selected.id];
    assert_eq!(
        eager.operands.calls.len(),
        1,
        "selected outer body excludes both nested bodies"
    );
    let call = &eager.operands.calls[0];
    let source = native.graph.source(&file);
    assert_eq!(
        &source[call.span.start as usize..call.span.end as usize],
        "consume(first,second)"
    );
    let arguments = call.arguments.slice(&eager.operands.arguments).unwrap();
    let texts: Vec<_> = arguments
        .iter()
        .map(|a| {
            let span = eager.operands.expressions[a.value.0 as usize].span.unwrap();
            &source[span.start as usize..span.end as usize]
        })
        .collect();
    assert_eq!(
        texts,
        vec!["first", "second"],
        "semantic actual order is independently checked"
    );
    assert!(
        eager.operands.returns.iter().any(|r| r
            .values
            .slice(&eager.operands.inputs)
            .unwrap()
            .contains(&call.result)),
        "return uses this invocation result"
    );
    let temp = tempfile::tempdir().unwrap();
    let lazy = ensure_cfg_pdg_for_source(EnsureCfgPdgOpts {
        repo_root: temp.path(),
        language,
        source,
        function_name: "run",
        file_path: Some(&file),
        start_byte: selected.start_byte.map(|n| n as usize),
        end_byte: selected.end_byte.map(|n| n as usize),
        function_id: Some(selected.id),
        persist: false,
    })
    .unwrap();
    assert_eq!(
        lazy.function_id, selected.id,
        "selected canonical source owner is retained"
    );
    same_procedure(eager, &lazy.cfg, &native.pdgs[&selected.id], &lazy.pdg);
}
// Contract: [G8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g8)
// Contract: [G4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g4)
// Layer: selected-source eager/lazy CFG/PDG/operand parity with independent
// ownership/argument/return witnesses. No equality-only whole-language claim.
#[test]
fn g8_js_selected_eager_lazy_procedural_parity() {
    selected_entry_paths("js", "javascript");
}
// Contract: [G8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g8)
// Contract: [G4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g4)
#[test]
fn g8_ts_selected_eager_lazy_procedural_parity() {
    selected_entry_paths("ts", "typescript");
}
