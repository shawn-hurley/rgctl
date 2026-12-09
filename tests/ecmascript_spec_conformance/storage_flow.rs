//! Native storage evidence complements topology; merged origin queries do not
//! establish ordered heap strong updates, deletion, or exact index isolation.
use super::flow_support::Native;
use rgctl_analysis::operands::{ExpressionId, ExpressionKind, FunctionOperands};

fn text<'a>(facts: &FunctionOperands, source: &'a str, value: ExpressionId) -> &'a str {
    let span = facts.expressions[value.0 as usize]
        .span
        .expect("source operand span");
    &source[span.start as usize..span.end as usize]
}
fn named_store(ext: &str, source: &str, member: &str, receiver: &str, rhs: &str, call_text: &str) {
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let writes: Vec<_> = facts
        .field_writes
        .iter()
        .filter(|w| facts.operand_name(w.member) == Some(member))
        .collect();
    assert_eq!(writes.len(), 1, "one exact source member write");
    assert_eq!(text(facts, source, writes[0].receiver), receiver);
    assert_eq!(text(facts, source, writes[0].value), rhs);
    let calls: Vec<_> = facts
        .calls
        .iter()
        .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some(call_text))
        .collect();
    assert_eq!(calls.len(), 1, "the subsequent invocation is preserved");
    let read = &facts.expressions[calls[0].callee.0 as usize];
    let children = read.inputs.slice(&facts.inputs).unwrap();
    assert!(!children.is_empty(), "member/element read retains its base");
    assert_eq!(text(facts, source, children[0]), receiver);
    if member == "length" {
        assert_eq!(read.kind, ExpressionKind::Element);
        assert_eq!(children.len(), 2, "the read retains its index separately");
        assert_eq!(text(facts, source, children[1]), "0");
    } else {
        let ExpressionKind::Member(name) = read.kind else {
            panic!("native named member read");
        };
        assert_eq!(facts.operand_name(name), Some(member));
    }
}
// Contract: [O13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o13)
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Layer: native storage operands. Capture the replacement's receiver/slot/value
// and the later read. Exact old-target removal needs ordered heap analysis and
// remains open; neither a merged possible target nor its absence proves removal.
#[test]
fn o13_js_member_replacement_store_and_read() {
    named_store(
        "js",
        "function chosen(){} const item={step:chosen}; function run(){item.step=0;item.step();}",
        "step",
        "item",
        "0",
        "item.step()",
    );
}
// Contract: [O13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o13)
// Layer: native storage operands; same helper and semantic subset as the paired fixture above.
#[test]
fn o13_ts_member_replacement_store_and_read() {
    named_store(
        "ts",
        "function chosen(){} const item={step:chosen}; function run(){item.step=0;item.step();}",
        "step",
        "item",
        "0",
        "item.step()",
    );
}
// Contract: [O28](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o28)
// Layer: native storage operands. Length store and indexed read remain distinct.
// Array truncation's deletion/absence result is a separate unobserved obligation.
#[test]
fn o28_js_array_length_store_and_index_read() {
    named_store(
        "js",
        "function chosen(){} const items=[chosen]; function run(){items.length=0;items[0]();}",
        "length",
        "items",
        "0",
        "items[0]()",
    );
}
// Contract: [O28](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o28)
// Layer: native storage operands; same helper and semantic subset as the paired fixture above.
#[test]
fn o28_ts_array_length_store_and_index_read() {
    named_store(
        "ts",
        "function chosen(){} const items=[chosen]; function run(){items.length=0;items[0]();}",
        "length",
        "items",
        "0",
        "items[0]()",
    );
}
fn element_store(ext: &str) {
    let source = "function run(items,key,replacement){items[key]=replacement;return items[key]();}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.element_writes.len(), 1, "one indexed store");
    let write = &facts.element_writes[0];
    assert_eq!(text(facts, source, write.container), "items");
    assert_eq!(text(facts, source, write.value), "replacement");
    assert_ne!(
        write.container, write.value,
        "container identity differs from stored value"
    );
    assert_eq!(facts.calls.len(), 1);
    let read = &facts.expressions[facts.calls[0].callee.0 as usize];
    assert_eq!(read.kind, ExpressionKind::Element);
    let inputs = read.inputs.slice(&facts.inputs).unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(text(facts, source, inputs[0]), "items");
    assert_eq!(text(facts, source, inputs[1]), "key");
}
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: native storage. An indexed store keeps container/value separate; the
// read keeps an evaluated selector. ElementWriteFact itself conservatively merges
// keys, so this does not certify matching-key or temporal target refinement.
#[test]
fn f12_js_indexed_store_container_value_and_selector() {
    element_store("js");
}
// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Layer: native storage operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f12_ts_indexed_store_container_value_and_selector() {
    element_store("ts");
}
