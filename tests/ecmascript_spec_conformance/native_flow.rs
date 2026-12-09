//! Native CFG/operand assertions, without resolver-supplied targets or fake CFGs.
use rgctl_analysis::{
    cfg::{BlockId, ControlFlowGraph},
    cfg_builder::build_cfg_for_function,
    operands::{ArgumentKind, ExpressionKind},
};
use std::collections::BTreeSet;
fn cfg(language: &str, source: &str) -> ControlFlowGraph {
    build_cfg_for_function(language, &format!("{source}\nexport {{}};"), "run").unwrap()
}
fn block(graph: &ControlFlowGraph, source: &str, marker: &str) -> BlockId {
    let lines: Vec<_> = source
        .lines()
        .enumerate()
        .filter(|(_, line)| line.trim() == marker)
        .map(|(n, _)| n + 1)
        .collect();
    assert_eq!(lines.len(), 1, "unique statement {marker}");
    let blocks: Vec<_> = graph
        .blocks
        .values()
        .filter(|block| block.statements.iter().any(|s| s.line == lines[0]))
        .map(|b| b.id)
        .collect();
    assert_eq!(blocks.len(), 1, "one block owns {marker}; {graph:#?}");
    blocks[0]
}
fn reaches(graph: &ControlFlowGraph, from: BlockId, to: BlockId, without: Option<BlockId>) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![from];
    while let Some(at) = pending.pop() {
        if Some(at) == without || !seen.insert(at) {
            continue;
        }
        if at == to {
            return true;
        }
        pending.extend(graph.edges.iter().filter(|e| e.from == at).map(|e| e.to));
    }
    false
}
fn finally_before_exit(language: &str) {
    let source = "function run(){\n try {\n  return produce();\n } finally {\n  cleanup();\n }\n}";
    let graph = cfg(language, source);
    let cleanup = block(&graph, source, "cleanup();");
    let returned = block(&graph, source, "return produce();");
    assert!(
        reaches(&graph, returned, cleanup, None),
        "return must execute finalizer"
    );
    let terminals: Vec<_> = graph
        .blocks
        .keys()
        .copied()
        .filter(|id| {
            !graph.edges.iter().any(|edge| edge.from == *id) && reaches(&graph, returned, *id, None)
        })
        .collect();
    assert!(
        !terminals.is_empty(),
        "returning fixture has a reachable final completion"
    );
    assert!(
        terminals
            .iter()
            .any(|exit| reaches(&graph, cleanup, *exit, None)),
        "cleanup reaches final completion"
    );
    assert!(
        terminals
            .iter()
            .all(|exit| !reaches(&graph, returned, *exit, Some(cleanup))),
        "return cannot bypass finalizer"
    );
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Return completion cannot bypass the mandatory finalizer; no return-replacement claim.
#[test]
fn f9_js_return_finalizer() {
    finally_before_exit("javascript");
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f9_ts_return_finalizer() {
    finally_before_exit("typescript");
}
fn do_body_required(language: &str) {
    let source = "function run(flag){\n do {\n  body();\n } while(flag);\n after();\n}";
    let graph = cfg(language, source);
    let body = block(&graph, source, "body();");
    let after = block(&graph, source, "after();");
    assert!(reaches(&graph, graph.entry, body, None));
    assert!(
        !reaches(&graph, graph.entry, after, Some(body)),
        "do has no zero-iteration exit"
    );
}
// Contract: [F4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f4)
// do executes the body before its first condition, unlike while.
#[test]
fn f4_js_do_requires_body() {
    do_body_required("javascript");
}
// Contract: [F4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f4)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f4_ts_do_requires_body() {
    do_body_required("typescript");
}
fn throw_to_catch(language: &str) {
    let source = "function run(){\n try {\n  throw 1;\n  unreachable();\n } catch(error) {\n  recover(error);\n }\n after();\n}";
    let graph = cfg(language, source);
    let thrown = block(&graph, source, "throw 1;");
    let handler = block(&graph, source, "recover(error);");
    let after = block(&graph, source, "after();");
    assert!(reaches(&graph, thrown, handler, None));
    assert!(reaches(&graph, handler, after, None));
    assert!(
        !reaches(&graph, thrown, after, Some(handler)),
        "throw cannot bypass its handler"
    );
}
// Contract: [F8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f8)
// An explicit throw transfers through the matching handler before following code.
#[test]
fn f8_js_throw_handler() {
    throw_to_catch("javascript");
}
// Contract: [F8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f8)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f8_ts_throw_handler() {
    throw_to_catch("typescript");
}
fn asi_return(language: &str) {
    let source = "function run(){\n return\n chosen();\n}";
    let graph = cfg(language, source);
    assert_eq!(graph.operands.returns.len(), 1);
    let returned = &graph.operands.returns[0];
    assert!(
        returned
            .values
            .slice(&graph.operands.inputs)
            .unwrap()
            .is_empty(),
        "ASI return has no chosen() result operand"
    );
    assert_eq!(
        source
            .get(returned.span.start as usize..returned.span.end as usize)
            .unwrap()
            .trim(),
        "return"
    );
}
// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
// Contract: [F7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f7)
// A restricted line terminator ends return before the following expression.
#[test]
fn l3_js_asi_return_operand() {
    asi_return("javascript");
}
// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn l3_ts_asi_return_operand() {
    asi_return("typescript");
}
fn spread_roles(language: &str) {
    let source = "function run(items){return outer(left(),...items,right());}";
    let graph = cfg(language, source);
    let call = graph
        .operands
        .calls
        .iter()
        .find(|c| {
            source.get(c.span.start as usize..c.span.end as usize)
                == Some("outer(left(),...items,right())")
        })
        .expect("outer invocation");
    let arguments = call.arguments.slice(&graph.operands.arguments).unwrap();
    assert_eq!(
        arguments.iter().map(|a| a.kind).collect::<Vec<_>>(),
        vec![
            ArgumentKind::Positional,
            ArgumentKind::SpreadPositional,
            ArgumentKind::Positional
        ]
    );
    let spans: Vec<_> = arguments
        .iter()
        .map(|a| graph.operands.expressions[a.value.0 as usize].span.unwrap())
        .collect();
    assert!(
        spans.windows(2).all(|s| s[0].end <= s[1].start),
        "argument origins retain source evaluation order"
    );
}
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Native argument order and spread roles only; no claim of exact expanded indices.
#[test]
fn c13_js_spread_operand_roles() {
    spread_roles("javascript");
}
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn c13_ts_spread_operand_roles() {
    spread_roles("typescript");
}
fn member_reference(language: &str) {
    let source = "function run(object){object.method();(object.method)();const detached=object.method;detached();(0,object.method)();}";
    let graph = cfg(language, source);
    for (text, receiver) in [
        ("object.method()", true),
        ("(object.method)()", true),
        ("detached()", false),
        ("(0,object.method)()", false),
    ] {
        let calls: Vec<_> = graph
            .operands
            .calls
            .iter()
            .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some(text))
            .collect();
        assert_eq!(calls.len(), 1, "exact invocation {text}");
        assert_eq!(
            calls[0].receiver.is_some(),
            receiver,
            "member Reference receiver for {text}"
        );
    }
}
// Contract: [C4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c4)
// Native source call-site receivers distinguish grouping from value extraction.
// This does not establish strict/sloppy receiver conversion or lexical arrow this.
#[test]
fn c4_js_member_reference_receivers() {
    member_reference("javascript");
}
// Contract: [C4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c4)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn c4_ts_member_reference_receivers() {
    member_reference("typescript");
}
fn computed_key(language: &str) {
    let source = "function run(object,key){object[key]();}";
    let graph = cfg(language, source);
    assert_eq!(graph.operands.calls.len(), 1);
    let call = &graph.operands.calls[0];
    let callee = &graph.operands.expressions[call.callee.0 as usize];
    assert_eq!(callee.kind, ExpressionKind::Element);
    let children = callee.inputs.slice(&graph.operands.inputs).unwrap();
    assert_eq!(
        children.len(),
        2,
        "receiver and evaluated key are separate operands"
    );
    let texts: Vec<_> = children
        .iter()
        .map(|id| {
            let span = graph.operands.expressions[id.0 as usize].span.unwrap();
            &source[span.start as usize..span.end as usize]
        })
        .collect();
    assert_eq!(texts, vec!["object", "key"]);
}
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Unknown key stays an evaluated operand, rather than a literal member spelling.
#[test]
fn o12_js_dynamic_key_operand() {
    computed_key("javascript");
}
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn o12_ts_dynamic_key_operand() {
    computed_key("typescript");
}
