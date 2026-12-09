//! CFG/PDG assertions observe execution and dependencies directly. They do not
//! require the base symbol graph to encode reaching definitions or path order.
use super::flow_support::Native;
use rgctl_analysis::pdg::{DataDepType, PdgNodeId, ProgramDependenceGraph};
use std::collections::BTreeSet;
fn statement(pdg: &ProgramDependenceGraph, source: &str, marker: &str) -> PdgNodeId {
    let lines: Vec<_> = source
        .lines()
        .enumerate()
        .filter(|(_, line)| line.trim() == marker)
        .map(|(i, _)| i + 1)
        .collect();
    assert_eq!(lines.len(), 1, "unique source statement");
    let nodes = pdg.nodes_at_line(lines[0]);
    assert_eq!(
        nodes.len(),
        1,
        "one native PDG statement owns {marker}; {pdg:#?}"
    );
    nodes[0]
}
fn reaching_store(ext: &str) {
    let source = "function first(){}\nfunction second(){}\nfunction run(){\n let selected=first;\n selected=second;\n return selected();\n}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let pdg = &native.pdgs[&run];
    let old = statement(pdg, source, "let selected=first;");
    let new = statement(pdg, source, "selected=second;");
    let read = statement(pdg, source, "return selected();");
    let definitions: BTreeSet<_> = pdg
        .data_deps
        .iter()
        .filter(|e| e.to == read && e.dep_type == DataDepType::Flow)
        .map(|e| e.from)
        .collect();
    assert_eq!(
        definitions,
        BTreeSet::from([new]),
        "the last definite store reaches this read"
    );
    assert!(
        !definitions.contains(&old),
        "the initial store was killed before invocation"
    );
}
// Contract: [C16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c16)
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Layer: PDG. A definite overwrite replaces the reaching value at this call.
#[test]
fn f12_js_reaching_definition_after_overwrite() {
    reaching_store("js");
}
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f12_ts_reaching_definition_after_overwrite() {
    reaching_store("ts");
}
fn branch_join(ext: &str) {
    let source = "function first(){}\nfunction second(){}\nfunction run(flag){\n let selected;\n if(flag){\n  selected=first;\n } else {\n  selected=second;\n }\n return selected();\n}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let pdg = &native.pdgs[&run];
    let first = statement(pdg, source, "selected=first;");
    let second = statement(pdg, source, "selected=second;");
    let read = statement(pdg, source, "return selected();");
    let definitions: BTreeSet<_> = pdg
        .data_deps
        .iter()
        .filter(|e| e.to == read && e.dep_type == DataDepType::Flow)
        .map(|e| e.from)
        .collect();
    assert_eq!(
        definitions,
        BTreeSet::from([first, second]),
        "both feasible branch definitions reach the join"
    );
    for branch in [first, second] {
        let controllers: Vec<_> = pdg
            .control_deps
            .iter()
            .filter(|e| e.dependent == branch)
            .map(|e| e.controller)
            .collect();
        assert!(
            !controllers.is_empty(),
            "branch writes retain control dependence"
        );
        assert!(
            controllers.iter().any(|id| pdg.nodes[id]
                .used_vars
                .iter()
                .any(|name| name == "flag" || name.starts_with("flag#"))),
            "flag controls the selected write"
        );
    }
}
// Contract: [F1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f1)
// Layer: CFG + PDG. Branch definitions merge at a later use, and each conditional
// store is control-dependent on the source predicate rather than sequential.
#[test]
fn f1_js_branch_join_data_and_control_dependence() {
    branch_join("js");
}
// Contract: [F1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f1)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f1_ts_branch_join_data_and_control_dependence() {
    branch_join("ts");
}

type Point = (rgctl_analysis::cfg::BlockId, usize);
fn reachable(
    cfg: &rgctl_analysis::cfg::ControlFlowGraph,
    from: Point,
    to: Point,
    without: &BTreeSet<Point>,
) -> bool {
    let mut pending = vec![from];
    let mut seen = BTreeSet::new();
    while let Some(point) = pending.pop() {
        if without.contains(&point) || !seen.insert(point) {
            continue;
        }
        if point == to {
            return true;
        }
        let block = &cfg.blocks[&point.0];
        assert!(point.1 <= block.statements.len());
        if point.1 < block.statements.len() {
            pending.push((point.0, point.1 + 1));
        } else {
            pending.extend(
                cfg.edges
                    .iter()
                    .filter(|e| e.from == point.0)
                    .map(|e| (e.to, 0)),
            );
        }
    }
    false
}
fn conditional_rhs(ext: &str, operator: &str) {
    use rgctl_analysis::cfg::StatementKind;
    // A RHS predicate statement has a native program position. An assignment
    // containing the whole logical expression is not an RHS execution event.
    let source = if operator.ends_with('=') {
        format!("function run(left,compute){{\n left {operator} compute();\n return left;\n}}")
    } else {
        format!(
            "function run(left,compute){{\n if(left {operator} compute()){{return 1;}}\n return 0;\n}}"
        )
    };
    let native = Native::build(ext, &source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let cfg = &native.icfg.function_cfgs[&run];
    let pdg = &native.pdgs[&run];
    let calls: Vec<_> = cfg
        .operands
        .calls
        .iter()
        .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some("compute()"))
        .collect();
    assert_eq!(calls.len(), 1, "one actual source RHS invocation");
    let positions: BTreeSet<_> = cfg
        .operands
        .local_uses
        .iter()
        .filter(|u| u.value == calls[0].callee)
        .map(|u| (u.statement.block, u.statement.index as usize))
        .filter(|(block, index)| {
            let stmt = &cfg.blocks[block].statements[*index];
            if operator.ends_with('=') {
                matches!(
                    stmt.kind,
                    StatementKind::Branch
                        | StatementKind::Expression
                        | StatementKind::FunctionCall
                        | StatementKind::Assignment
                )
            } else {
                matches!(
                    stmt.kind,
                    StatementKind::Branch | StatementKind::Expression | StatementKind::FunctionCall
                ) && stmt.text.trim() == "compute()"
            }
        })
        .collect();
    assert!(
        !positions.is_empty(),
        "RHS needs its actual native statement position; an enclosing unconditional expression is not enough"
    );
    let none = BTreeSet::new();
    for &position in &positions {
        assert!(
            reachable(cfg, (cfg.entry, 0), position, &none),
            "RHS is feasible"
        );
        let rhs = pdg
            .find_node_by_block_and_index(position.0, position.1)
            .unwrap();
        assert!(
            pdg.control_deps
                .iter()
                .filter(|d| d.dependent == rhs.id)
                .any(|d| pdg.nodes[&d.controller]
                    .used_vars
                    .iter()
                    .any(|name| name.split('#').next() == Some("left"))),
            "left controls the RHS predicate"
        );
    }
    assert!(
        cfg.blocks
            .values()
            .filter(|b| !cfg.edges.iter().any(|e| e.from == b.id))
            .any(|b| reachable(cfg, (cfg.entry, 0), (b.id, b.statements.len()), &positions)),
        "a complete short-circuit path skips all RHS predicate positions"
    );
}
fn logical_assignment_operands(ext: &str, operator: &str) {
    use rgctl_analysis::cfg::StatementKind;
    let source =
        format!("function run(left,compute){{\n left {operator}= compute();\n return left;\n}}");
    let native = Native::build(ext, &source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let cfg = &native.icfg.function_cfgs[&run];
    let facts = &cfg.operands;
    let calls: Vec<_> = facts
        .calls
        .iter()
        .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some("compute()"))
        .collect();
    assert_eq!(calls.len(), 1, "one actual RHS invocation");
    let writes: Vec<_> = facts
        .local_writes
        .iter()
        .filter(|w| {
            facts.operand_name(facts.local_slots[w.slot.0 as usize]) == Some("left")
                && !matches!(
                    cfg.blocks[&w.statement.block].statements[w.statement.index as usize].kind,
                    StatementKind::Parameter(_)
                )
        })
        .collect();
    assert_eq!(
        writes.len(),
        1,
        "one source write to left, separate from its formal entry"
    );
    let mut pending = vec![writes[0].value.expect("source store value is retained")];
    let mut seen = BTreeSet::new();
    while let Some(value) = pending.pop() {
        if !seen.insert(value.0) {
            continue;
        }
        pending.extend(
            facts.expressions[value.0 as usize]
                .inputs
                .slice(&facts.inputs)
                .unwrap(),
        );
    }
    assert!(
        seen.contains(&calls[0].result.0),
        "the stored value retains a dependency on the actual RHS result"
    );
    assert!(
        facts
            .local_uses
            .iter()
            .any(
                |u| facts.operand_name(facts.local_slots[u.slot.0 as usize]) == Some("left")
                    && cfg.blocks[&u.statement.block].statements[u.statement.index as usize].line
                        == 2
            ),
        "logical assignment reads the old left value"
    );
    // These are source operand/store facts. They do not certify conditional
    // execution when the only statement anchor is the entire assignment.
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: CFG + PDG. Logical operators in an if condition retain a real RHS
// predicate and a skip path, with control dependence. Value selection is separate.
#[test]
fn f2_js_and_rhs_control() {
    conditional_rhs("js", "&&");
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_ts_and_rhs_control() {
    conditional_rhs("ts", "&&");
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_js_or_rhs_control() {
    conditional_rhs("js", "||");
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_ts_or_rhs_control() {
    conditional_rhs("ts", "||");
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_js_nullish_rhs_control() {
    conditional_rhs("js", "??");
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_ts_nullish_rhs_control() {
    conditional_rhs("ts", "??");
}
// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: native read/RHS/store footprint; conditional execution remains separate.
// The control tests below separately require a RHS position and bypass path.
#[test]
fn f3_js_and_assignment_native_operands() {
    logical_assignment_operands("js", "&&");
}
// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: native read/RHS/store footprint; conditional execution remains separate.
#[test]
fn f3_ts_and_assignment_native_operands() {
    logical_assignment_operands("ts", "&&");
}
// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: native read/RHS/store footprint; conditional execution remains separate.
#[test]
fn f3_js_or_assignment_native_operands() {
    logical_assignment_operands("js", "||");
}
// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: native read/RHS/store footprint; conditional execution remains separate.
#[test]
fn f3_ts_or_assignment_native_operands() {
    logical_assignment_operands("ts", "||");
}
// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: native read/RHS/store footprint; conditional execution remains separate.
#[test]
fn f3_js_nullish_assignment_native_operands() {
    logical_assignment_operands("js", "??");
}
// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: native read/RHS/store footprint; conditional execution remains separate.
#[test]
fn f3_ts_nullish_assignment_native_operands() {
    logical_assignment_operands("ts", "??");
}

fn reaching_for(
    pdg: &ProgramDependenceGraph,
    use_site: PdgNodeId,
    name: &str,
) -> BTreeSet<PdgNodeId> {
    pdg.data_deps
        .iter()
        .filter(|edge| {
            edge.to == use_site
                && edge.dep_type == DataDepType::Flow
                && edge.variable.split('#').next() == Some(name)
        })
        .map(|edge| edge.from)
        .collect()
}
fn loop_definitions(ext: &str) {
    let source = "function run(condition,initial,next,consume){\n let selected=initial;\n while(condition()){\n consume(selected);\n selected=next;\n }\n return selected;\n}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let pdg = &native.pdgs[&run];
    let initial = statement(pdg, source, "let selected=initial;");
    let next = statement(pdg, source, "selected=next;");
    let body = statement(pdg, source, "consume(selected);");
    let returned = statement(pdg, source, "return selected;");
    assert_eq!(
        reaching_for(pdg, body, "selected"),
        BTreeSet::from([initial, next]),
        "first and later loop iterations have distinct reaching stores"
    );
    assert_eq!(
        reaching_for(pdg, returned, "selected"),
        BTreeSet::from([initial, next]),
        "zero iterations and executed iterations reach the exit"
    );
}
// Contract: [F4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f4)
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Layer: PDG. A use before a loop store receives entry and backedge definitions.
// This tests native reaching definitions, not activation-sensitive value origins.
#[test]
fn f4_js_loop_entry_and_backedge_definitions() {
    loop_definitions("js");
}
// Contract: [F4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f4)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f4_ts_loop_entry_and_backedge_definitions() {
    loop_definitions("ts");
}

fn scoped_definitions(ext: &str) {
    let source = "function run(outer,inner,useInner,useOuter){\n let value=outer;\n {\n let value=inner;\n useInner(value);\n }\n useOuter(value);\n}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let pdg = &native.pdgs[&run];
    let outer = statement(pdg, source, "let value=outer;");
    let inner = statement(pdg, source, "let value=inner;");
    let inner_use = statement(pdg, source, "useInner(value);");
    let outer_use = statement(pdg, source, "useOuter(value);");
    assert_eq!(
        reaching_for(pdg, inner_use, "value"),
        BTreeSet::from([inner]),
        "inner read uses the block-local definition"
    );
    assert_eq!(
        reaching_for(pdg, outer_use, "value"),
        BTreeSet::from([outer]),
        "block-local store does not kill the outer cell"
    );
}
// Contract: [B2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b2)
// Layer: PDG. Same-spelled local definitions stay scoped through def/use joins;
// this complements base-graph shadowed callable selection rather than repeating it.
#[test]
fn b2_js_shadowed_local_definition_identity() {
    scoped_definitions("js");
}
// Contract: [B2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b2)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn b2_ts_shadowed_local_definition_identity() {
    scoped_definitions("ts");
}

fn compound_reads_prior_store(ext: &str) {
    let source =
        "function run(initial,delta){\n let total=initial;\n total+=delta;\n return total;\n}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let pdg = &native.pdgs[&run];
    let initial = statement(pdg, source, "let total=initial;");
    let update = statement(pdg, source, "total+=delta;");
    let returned = statement(pdg, source, "return total;");
    assert_eq!(
        reaching_for(pdg, update, "total"),
        BTreeSet::from([initial]),
        "compound assignment reads its old value before writing"
    );
    assert_eq!(
        reaching_for(pdg, returned, "total"),
        BTreeSet::from([update]),
        "the new definition supplies the following read"
    );
    assert!(
        pdg.nodes[&update]
            .used_vars
            .iter()
            .any(|name| name.split('#').next() == Some("delta")),
        "RHS remains a dependency"
    );
}
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Layer: PDG. Compound assignment consumes the old local and RHS, then defines
// the following value. Exact arithmetic and prefix/postfix result selection are separate.
#[test]
fn f12_js_compound_assignment_old_and_new_definitions() {
    compound_reads_prior_store("js");
}
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Layer: CFG/PDG; same helper and semantic subset as the paired fixture above.
#[test]
fn f12_ts_compound_assignment_old_and_new_definitions() {
    compound_reads_prior_store("ts");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: CFG/PDG. The RHS invocation is conditional on the old left value;
// the whole assignment statement cannot stand in for the RHS execution point.
#[test]
fn f3_js_and_assignment_rhs_control() {
    conditional_rhs("js", "&&=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: CFG/PDG. The RHS invocation is conditional on the old left value;
// the whole assignment statement cannot stand in for the RHS execution point.
#[test]
fn f3_ts_and_assignment_rhs_control() {
    conditional_rhs("ts", "&&=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: CFG/PDG. The RHS invocation is conditional on the old left value;
// the whole assignment statement cannot stand in for the RHS execution point.
#[test]
fn f3_js_or_assignment_rhs_control() {
    conditional_rhs("js", "||=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: CFG/PDG. The RHS invocation is conditional on the old left value;
// the whole assignment statement cannot stand in for the RHS execution point.
#[test]
fn f3_ts_or_assignment_rhs_control() {
    conditional_rhs("ts", "||=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: CFG/PDG. The RHS invocation is conditional on the old left value;
// the whole assignment statement cannot stand in for the RHS execution point.
#[test]
fn f3_js_nullish_assignment_rhs_control() {
    conditional_rhs("js", "??=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Layer: CFG/PDG. The RHS invocation is conditional on the old left value;
// the whole assignment statement cannot stand in for the RHS execution point.
#[test]
fn f3_ts_nullish_assignment_rhs_control() {
    conditional_rhs("ts", "??=");
}
