//! JavaScript control-flow contracts with required self-contained fixtures.
use rgctl::analysis::build_cfg_for_function;
use rgctl_analysis::cfg::{BlockId, CfgEdgeType, ControlFlowGraph};
use std::collections::BTreeSet;

fn block(cfg: &ControlFlowGraph, source: &str, marker: &str) -> BlockId {
    let lines: Vec<_> = source
        .lines()
        .enumerate()
        .filter(|(_, line)| line.trim() == marker)
        .map(|(n, _)| n + 1)
        .collect();
    assert_eq!(lines.len(), 1, "unique source statement {marker}");
    let matches: Vec<_> = cfg
        .blocks
        .values()
        .filter(|block| block.statements.iter().any(|s| s.line == lines[0]))
        .map(|b| b.id)
        .collect();
    assert_eq!(matches.len(), 1, "one block owns {marker}; {cfg:#?}");
    matches[0]
}

fn reaches(cfg: &ControlFlowGraph, from: BlockId, to: BlockId) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![from];
    while let Some(at) = pending.pop() {
        if at == to {
            return true;
        }
        if !seen.insert(at.0) {
            continue;
        }
        pending.extend(cfg.edges.iter().filter(|e| e.from == at).map(|e| e.to));
    }
    false
}

// Contract: [F1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f1)
// Native CFG: each branch reaches its own return, never the opposite arm.
#[test]
fn f1_if_branches_select_distinct_return_paths() {
    let source = r#"
function choose(flag) {
    if (flag) {
        return 1;
    } else {
        return 2;
    }
}
"#;
    let cfg = build_cfg_for_function("javascript", source, "choose").unwrap();
    let yes = block(&cfg, source, "return 1;");
    let no = block(&cfg, source, "return 2;");
    let branch = cfg
        .blocks
        .values()
        .find(|b| {
            cfg.edges
                .iter()
                .any(|e| e.from == b.id && e.edge_type == CfgEdgeType::IfTrue)
                && cfg
                    .edges
                    .iter()
                    .any(|e| e.from == b.id && e.edge_type == CfgEdgeType::IfFalse)
        })
        .expect("conditional branch");
    let targets: Vec<_> = cfg.edges.iter().filter(|e| e.from == branch.id).collect();
    assert_eq!(targets.len(), 2, "exact two-way branch");
    for (kind, expected, forbidden) in [
        (CfgEdgeType::IfTrue, yes, no),
        (CfgEdgeType::IfFalse, no, yes),
    ] {
        let edge = targets.iter().find(|e| e.edge_type == kind).unwrap();
        assert!(
            reaches(&cfg, edge.to, expected),
            "{kind:?} must reach its own arm"
        );
        assert!(
            !reaches(&cfg, edge.to, forbidden),
            "{kind:?} reached opposite return"
        );
    }
}

// Contract: [F4](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f4)
// Native CFG: a while body loops to its predicate; the false path exits.
#[test]
fn f4_while_body_returns_to_its_condition_and_false_path_exits() {
    let source = r#"
function repeat(flag, value) {
    while (flag) {
        value = next(value);
    }
    return value;
}
"#;
    let cfg = build_cfg_for_function("javascript", source, "repeat").unwrap();
    let condition = block(&cfg, source, "while (flag) {");
    let body = block(&cfg, source, "value = next(value);");
    let result = block(&cfg, source, "return value;");
    assert!(
        reaches(&cfg, body, condition),
        "body must loop to predicate"
    );
    let false_edge = cfg
        .edges
        .iter()
        .find(|e| e.from == condition && e.edge_type == CfgEdgeType::IfFalse)
        .expect("false exit");
    assert!(reaches(&cfg, false_edge.to, result));
    assert!(!reaches(&cfg, false_edge.to, body));
    let true_edge = cfg
        .edges
        .iter()
        .find(|e| e.from == condition && e.edge_type == CfgEdgeType::IfTrue)
        .expect("true body");
    assert!(reaches(&cfg, true_edge.to, body));
}

// Contract: [F7](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f7)
// Native CFG: return cannot fall through to a later written call.
#[test]
fn f7_return_does_not_fall_through_into_later_source() {
    let source = r#"
function stop(value) {
    return value;
    unreachable(value);
}
"#;
    let cfg = build_cfg_for_function("javascript", source, "stop").unwrap();
    let returned = block(&cfg, source, "return value;");
    let after_line = source
        .lines()
        .position(|l| l.trim() == "unreachable(value);")
        .unwrap()
        + 1;
    for after in cfg
        .blocks
        .values()
        .filter(|b| b.statements.iter().any(|s| s.line == after_line))
    {
        assert!(
            !reaches(&cfg, returned, after.id),
            "return fell through into unreachable source"
        );
    }
    assert!(
        cfg.edges
            .iter()
            .any(|e| e.from == returned && e.edge_type == CfgEdgeType::Return),
        "explicit return completion"
    );
}
