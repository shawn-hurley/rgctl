//! Required source value boundaries, independent of concrete runtime machinery.
use super::{
    flow_support::{Native, flow_case},
    support::dual_case,
};
fn explicit_throw(ext: &str) {
    let source = "function run(){const original={original:1};try{throw original;}catch(caught){return caught;}}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let original = native.expression(run, "{original:1}");
    let caught = native.expression(run, "caught");
    let query = native.origins(&[original]);
    Native::assert_origins(&query, caught, &[original]);
}

// Contract: [F8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f8)
// Layer: native explicit throw/catch source value dependency; no exception object simulation.
#[test]
fn f8_js_explicit_thrown_value_reaches_catch_use() {
    explicit_throw("js");
}

// Contract: [F8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f8)
// Layer: native explicit throw/catch source value dependency; no exception object simulation.
#[test]
fn f8_ts_explicit_thrown_value_reaches_catch_use() {
    explicit_throw("ts");
}

// Contract: [F10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f10)
// Layer: source-derived callable/value origins, no supplied expected target.
flow_case!(
    f10_js_object_pattern_component_and_rest,
    f10_ts_object_pattern_component_and_rest,
    "function first(){}function second(){}function run(){const source={left:first,right:second};const {left:held,...rest}=source;held();rest.right();}",
    &[
        ("function run", "held()", &["function first"]),
        ("function run", "rest.right()", &["function second"])
    ]
);

// Contract: [F14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f14)
// Layer: source-derived callable/value origins, no supplied expected target.
flow_case!(
    f14_js_source_async_result_to_awaited_use,
    f14_ts_source_async_result_to_awaited_use,
    "function chosen(){}async function provider(){return chosen;}async function run(){const held=await provider();return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [F15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f15)
// Layer: source-derived callable/value origins, no supplied expected target.
flow_case!(
    f15_js_source_generator_next_value,
    f15_ts_source_generator_next_value,
    "function chosen(){}function* provider(){yield chosen;return 0;}function run(){const iterator=provider();const result=iterator.next();return result.value();}",
    &[("function run", "result.value()", &["function chosen"])]
);

// Contract: [F17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f17)
// Layer: source-derived callable/value origins, no supplied expected target.
flow_case!(
    f17_js_source_async_generator_awaited_value,
    f17_ts_source_async_generator_awaited_value,
    "function chosen(){}async function* provider(){yield chosen;}async function run(){const iterator=provider();const result=await iterator.next();return result.value();}",
    &[("function run", "result.value()", &["function chosen"])]
);

// Contract: [F25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f25)
// Layer: source-derived callable/value origins, no supplied expected target.
flow_case!(
    f25_js_async_iteration_sync_fallback_source_value,
    f25_ts_async_iteration_sync_fallback_source_value,
    "function chosen(){}async function run(){for await(const held of [chosen]){held();}}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [F10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f10)
dual_case!(
    f10_js_computed_pattern_key_and_default_effects,
    f10_ts_computed_pattern_key_and_default_effects,
    "function key(){return 'value';}function fallback(){return 1;}const source={get value(){return undefined;}};function run(){const {[key()]:held=fallback()}=source;return held;}",
    &[(
        "function run",
        &["function key", "get value", "function fallback"]
    )]
);

// Contract: [F19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f19)
dual_case!(
    f19_js_string_hint_ordinary_fallback,
    f19_ts_string_hint_ordinary_fallback,
    "const value={toString:function stringFirst(){return 'value';},valueOf:function numericDecoy(){return 1;}};function run(){return `${value}`;}",
    &[("function run", &["function stringFirst"])]
);

// Contract: [F21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f21)
dual_case!(
    f21_js_strict_equality_skips_coercion,
    f21_ts_strict_equality_skips_coercion,
    "const value={[Symbol.toPrimitive]:function unused(){return 1;}};function run(){return value===1;}",
    &[("function run", &[])]
);

// Contract: [F21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f21)
dual_case!(
    f21_js_loose_equality_uses_coercion,
    f21_ts_loose_equality_uses_coercion,
    "const value={[Symbol.toPrimitive]:function chosen(){return 1;}};function run(){return value==1;}",
    &[("function run", &["function chosen"])]
);

// Contract: [F20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f20)
dual_case!(
    f20_js_typeof_unresolved_not_callable_lookup,
    f20_ts_typeof_unresolved_not_callable_lookup,
    "function missing(){}function run(){return typeof neverDeclared;}",
    &[("function run", &[])]
);

// Contract: [F10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f10)
// Singleton positive component/default/rest flow does not demand merged-slot precision.
flow_case!(
    f10_js_array_pattern_singleton_component,
    f10_ts_array_pattern_singleton_component,
    "function chosen(){}function run(){const [held]=[chosen];return held();}",
    &[("function run", "held()", &["function chosen"])]
);

// Contract: [F10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f10)
// Singleton positive component/default/rest flow does not demand merged-slot precision.
flow_case!(
    f10_js_array_pattern_singleton_rest,
    f10_ts_array_pattern_singleton_rest,
    "function chosen(){}function run(){const [...rest]=[chosen];return rest[0]();}",
    &[("function run", "rest[0]()", &["function chosen"])]
);

// Contract: [F10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f10)
// Singleton positive component/default/rest flow does not demand merged-slot precision.
flow_case!(
    f10_js_missing_object_component_default_value,
    f10_ts_missing_object_component_default_value,
    "function fallback(){}function run(){const {value:held=fallback}={};return held();}",
    &[("function run", "held()", &["function fallback"])]
);

fn used_update_role(ext: &str, prefix: bool) {
    let operation = if prefix { "++count" } else { "count++" };
    let source =
        format!("function run(){{\n let count=1;\n const result={operation};\n return result;\n}}");
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let writes: Vec<_> = facts
        .local_writes
        .iter()
        .filter(|w| {
            facts.operand_name(facts.local_slots[w.slot.0 as usize]) == Some("count")
                && native.icfg.function_cfgs[&run].blocks[&w.statement.block].statements
                    [w.statement.index as usize]
                    .line
                    == 3
        })
        .collect();
    assert_eq!(
        writes.len(),
        1,
        "update has a real source store distinct from the initial declaration"
    );
    let stored = rgctl_analysis::call_bindings::ValueRef {
        function: run,
        expression: writes[0].value.expect("stored new update value"),
    };
    let old = native.expression(run, "count");
    assert_ne!(
        stored, old,
        "stored increment result is distinct from the old input"
    );
    let query = native.origins(&[old, stored]);
    Native::assert_origins(
        &query,
        native.expression(run, "result"),
        &[if prefix { stored } else { old }],
    );
    // Initial count is a Number. The test distinguishes old/new result roles;
    // it never computes the incremented numeric value or a runtime arithmetic trace.
}
fn typeof_binding_distinction(ext: &str) {
    use rgctl_analysis::{local_value_flow::LocalFlowDiagnostic, value_origins::OriginDiagnostic};
    let source = "function value(){}function run(){const unresolved=typeof absent;const before=typeof value;let value=0;return [unresolved,before];}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let read = native.expression(run, "value");
    let absent = native.expression(run, "absent");
    let zero = native.expression(run, "0");
    let read_slot = facts
        .local_uses
        .iter()
        .find(|u| u.value == read.expression)
        .unwrap()
        .slot;
    let absent_slot = facts
        .local_uses
        .iter()
        .find(|u| u.value == absent.expression)
        .unwrap()
        .slot;
    assert!(
        facts
            .local_writes
            .iter()
            .any(|w| w.slot == read_slot && w.value == Some(zero.expression)),
        "typeof TDZ read refers to the local lexical cell"
    );
    assert!(
        !facts.local_writes.iter().any(|w| w.slot == absent_slot),
        "unresolved typeof operand has no local declaration/store"
    );
    let query = native.origins(&[zero]);
    assert!(
        query.labeled_origins(read).is_empty(),
        "later lexical initialization is not evidence that the earlier TDZ read succeeded"
    );
    assert!(query.diagnostics.iter().any(|d|matches!(d,OriginDiagnostic::Local{function,diagnostic:LocalFlowDiagnostic::UnboundRead(id)} if *function==run && *id==read.expression)),"uninitialized lexical read remains explicitly unresolved rather than manufacturing the outer callable");
    let outer = native.function(&file, "function value");
    let origins = query.origins(read);
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == outer && origins.contains(&c.origin))
    );
}

// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Contract: [F21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f21)
#[test]
fn f12_js_postfix_old_used_update_result_role() {
    used_update_role("js", false);
}

// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Contract: [F21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f21)
#[test]
fn f12_js_prefix_new_used_update_result_role() {
    used_update_role("js", true);
}

// Contract: [F20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f20)
// Contract: [B5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b5)
#[test]
fn f20_js_typeof_unresolved_and_uninitialized_lexical_binding_roles() {
    typeof_binding_distinction("js");
}

// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Contract: [F21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f21)
#[test]
fn f12_ts_postfix_old_used_update_result_role() {
    used_update_role("ts", false);
}

// Contract: [F12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f12)
// Contract: [F21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f21)
#[test]
fn f12_ts_prefix_new_used_update_result_role() {
    used_update_role("ts", true);
}

// Contract: [F20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f20)
// Contract: [B5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b5)
#[test]
fn f20_ts_typeof_unresolved_and_uninitialized_lexical_binding_roles() {
    typeof_binding_distinction("ts");
}
