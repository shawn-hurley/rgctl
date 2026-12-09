//! Lexical decoding preserves exact source sites and semantic operand roles.
use super::{
    flow_support::Native,
    support::{Graph, dual_case},
};

// Contract: [L1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l1)
dual_case!(
    l1_js_escaped_use,
    l1_ts_escaped_use,
    "function chosen(){}function run(){\\u0063hosen();}",
    &[("function run", &["function chosen"])]
);

// Contract: [L2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2)
dual_case!(
    l2_js_escaped_computed_key,
    l2_ts_escaped_computed_key,
    "const object={chosen:function actual(){}};function key(){}function run(){object['\\u0063hosen']();}",
    &[("function run", &["function actual"])]
);

// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
dual_case!(
    l3_js_newline_continues_call,
    l3_ts_newline_continues_call,
    "function first(value){}function second(){}function run(){const held=first\n(second);return held;}",
    &[("function run", &["function first"])]
);

// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
dual_case!(
    l3_js_newline_continues_index,
    l3_ts_newline_continues_index,
    "function first(){}function second(){return 0;}function run(){const held=first\n[second()];return held;}",
    &[("function run", &["function second"])]
);

// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
dual_case!(
    l3_js_newline_continues_tag,
    l3_ts_newline_continues_tag,
    "function tag(site,value){}function chosen(){}function run(){return tag\n`inert() ${chosen()}`;}",
    &[("function run", &["function tag", "function chosen"])]
);

// Contract: [L6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l6)
dual_case!(
    l6_js_hashbang_and_comment_newlines,
    l6_ts_hashbang_and_comment_newlines,
    "#!/usr/bin/env node\nfunction chosen(){}function fake(){}function run(){/* fake()\n */chosen();// fake()\n}",
    &[("function run", &["function chosen"])]
);

// Contract: [L7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l7)
dual_case!(
    l7_js_literal_does_not_call_source_constructor,
    l7_ts_literal_does_not_call_source_constructor,
    "function Array(){}function Object(){}function RegExp(){}function run(){return [[],{},/x/];}",
    &[("function run", &[])]
);

fn escaped_site(ext: &str) {
    let file = format!("case.{ext}");
    let source = "/* λ */ function chosen(){}function run(){\\u0063hosen();}";
    let graph = Graph::build(&[(&file, source)]);
    let start = source.find("\\u0063hosen()").unwrap();
    let selected = graph.at_site(&file, start, start + "\\u0063hosen()".len());
    selected.calls(
        selected.declaration(&file, "function run"),
        &[selected.declaration(&file, "function chosen")],
    );
    let native = Native::from_graph(graph);
    let run = native.function(&file, "function run");
    let calls = &native.icfg.function_cfgs[&run].operands.calls;
    assert_eq!(calls.len(), 1);
    assert_eq!(
        (calls[0].span.start as usize, calls[0].span.end as usize),
        (start, start + "\\u0063hosen()".len())
    );
}
fn hole_roles(ext: &str) {
    let source = "function chosen(){}function run(){const hole=[,chosen];const explicit=[undefined,chosen];return [hole,explicit];}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    for (text, expected) in [
        ("[,chosen]", vec!["chosen"]),
        ("[undefined,chosen]", vec!["undefined", "chosen"]),
    ] {
        let value = native.expression(run, text);
        let value = &facts.expressions[value.expression.0 as usize];
        assert_eq!(
            value.kind,
            rgctl_analysis::operands::ExpressionKind::Collection
        );
        let operands: Vec<_> = value
            .inputs
            .slice(&facts.inputs)
            .unwrap()
            .iter()
            .map(|id| {
                let span = facts.expressions[id.0 as usize].span.unwrap();
                &source[span.start as usize..span.end as usize]
            })
            .collect();
        assert_eq!(
            operands, expected,
            "array elision supplies no explicit element expression"
        );
    }
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function run"), &[]);
}

// Contract: [L1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l1)
#[test]
fn l1_js_escaped_use_exact_original_call_span() {
    escaped_site("js");
}

// Contract: [L7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l7)
#[test]
fn l7_js_elision_vs_explicit_undefined_operands() {
    hole_roles("js");
}

// Contract: [L1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l1)
#[test]
fn l1_ts_escaped_use_exact_original_call_span() {
    escaped_site("ts");
}

// Contract: [L7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l7)
#[test]
fn l7_ts_elision_vs_explicit_undefined_operands() {
    hole_roles("ts");
}

// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
// A restricted postfix newline makes ++ apply to other, not held. This is
// source binding/value behavior, independent of numeric arithmetic results.
fn postfix_newline(ext: &str) {
    let source = "function chosen(){}function run(){let held=chosen;let other=0;held\n++other;return held();}";
    let native = super::flow_support::Native::build(ext, source);
    let file = format!("case.{ext}");
    native.graph.source_calls(
        native.graph.declaration(&file, "function run"),
        &[native.graph.declaration(&file, "function chosen")],
    );
    let run = native.function(&file, "function run");
    let update = native.expression(run, "++other");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let inputs = facts.expressions[update.expression.0 as usize]
        .inputs
        .slice(&facts.inputs)
        .unwrap();
    assert!(inputs.iter().any(|input|matches!(facts.expressions[input.0 as usize].kind,rgctl_analysis::operands::ExpressionKind::Name(name) if facts.operand_name(name)==Some("other"))),"prefix update retains other reference, not held");
    assert!(
        facts.local_writes.iter().any(|write| facts
            .operand_name(facts.local_slots[write.slot.0 as usize])
            == Some("other")
            && native.icfg.function_cfgs[&run].blocks[&write.statement.block].statements
                [write.statement.index as usize]
                .line
                == 2),
        "separate prefix statement writes other"
    );
}
// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
#[test]
fn l3_js_postfix_newline_starts_prefix() {
    postfix_newline("js");
}
#[test]
fn l3_ts_postfix_newline_starts_prefix() {
    postfix_newline("ts");
}
// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
dual_case!(
    l3_js_async_newline_ordinary_binding,
    l3_ts_async_newline_ordinary_binding,
    "function async(){return 1;}function run(){const held=async\nfunction local(){}return held();}",
    &[("function run", &["function async"])]
);
fn yield_newline(ext: &str) {
    let source = "function chosen(){}function* run(){yield\nchosen();}";
    let native = super::flow_support::Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function* run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert!(
        facts.generator,
        "native procedure retains generator semantics"
    );
    assert!(
        facts.yields.is_empty(),
        "bare yield does not acquire the following source call as its operand"
    );
    native.graph.source_calls(
        native
            .graph
            .declaration(&format!("case.{ext}"), "function* run"),
        &[native
            .graph
            .declaration(&format!("case.{ext}"), "function chosen")],
    );
}
// Contract: [L3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l3)
#[test]
fn l3_js_yield_newline_has_no_value_operand() {
    yield_newline("js");
}
#[test]
fn l3_ts_yield_newline_has_no_value_operand() {
    yield_newline("ts");
}
