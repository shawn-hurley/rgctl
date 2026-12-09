//! Native procedural/value-flow coverage complements the endpoint tests. Origin
//! seeds label exact source expressions; they do not supply callable candidates.
use super::flow_support::Native;

fn ordered_arguments(ext: &str) {
    let source = "function chosen(first,second){return first;} function run(){const left={left:1};const right={right:2};return chosen(left,right);}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let chosen = native.function(&file, "function chosen");
    native.graph.source_calls(
        native.graph.declaration(&file, "function run"),
        &[native.graph.declaration(&file, "function chosen")],
    );
    let left = native.expression(run, "{left:1}");
    let right = native.expression(run, "{right:2}");
    let origins = native.origins(&[left, right]);
    Native::assert_origins(&origins, native.formal(chosen, "first"), &[left]);
    Native::assert_origins(&origins, native.formal(chosen, "second"), &[right]);
    let result = native.expression(run, "chosen(left,right)");
    Native::assert_origins(&origins, result, &[left]);
}
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Contract: [F7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f7)
// Extraction-selected calls retain ordered actuals and the source return origin.
#[test]
fn c13_js_ordered_argument_and_result_origins() {
    ordered_arguments("js");
}
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn c13_ts_ordered_argument_and_result_origins() {
    ordered_arguments("ts");
}
fn known_spread(ext: &str) {
    use rgctl_analysis::{
        call_bindings::{BindingDiagnostic, BindingSource, CallBindings, TransferKind, ValueRef},
        operands::ArgumentKind,
    };
    let source = "function chosen(first,second){return first;} function run(){const left={left:1};const right={right:2};return chosen(...[left,right]);}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let chosen = native.function(&file, "function chosen");
    let targets: Vec<_> = native
        .targets
        .iter()
        .filter(|t| t.call.caller == run)
        .copied()
        .collect();
    assert_eq!(targets.len(), 1, "one extraction-selected invocation");
    assert_eq!(targets[0].callee, chosen);
    let operands = &native.icfg.function_cfgs[&run].operands;
    let call = &operands.calls[targets[0].call.site.0 as usize];
    let arguments = call.arguments.slice(&operands.arguments).unwrap();
    assert_eq!(
        arguments.len(),
        1,
        "one syntactic spread, rather than invented source arguments"
    );
    assert_eq!(arguments[0].kind, ArgumentKind::SpreadPositional);
    let aggregate = native.expression(run, "[left,right]");
    assert_eq!(arguments[0].value, aggregate.expression);
    let mut query = CallBindings::new(&native.icfg);
    let binding = query.bind_invocation(targets[0]).unwrap();
    let diagnostics = binding.diagnostics.slice(query.diagnostics()).unwrap();
    if diagnostics.contains(&BindingDiagnostic::PositionalSpread) {
        let transfers = binding.transfers.slice(query.transfers()).unwrap();
        for name in ["first", "second"] {
            let formal = native.formal(chosen, name);
            assert!(
                transfers.iter().any(|t| t.to == formal
                    && t.from
                        == BindingSource::Expression(ValueRef {
                            function: run,
                            expression: aggregate.expression
                        })
                    && t.kind == TransferKind::PossibleSpreadToFormal),
                "diagnosed spread retains a candidate-formal dependency"
            );
        }
    } else {
        let left = native.expression(run, "{left:1}");
        let right = native.expression(run, "{right:2}");
        let origins = native.origins(&[left, right]);
        Native::assert_origins(&origins, native.formal(chosen, "first"), &[left]);
        Native::assert_origins(&origins, native.formal(chosen, "second"), &[right]);
    }
}
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Layer: call bindings/native operands. A spread retains its aggregate source
// and either diagnosed possible-formal transfers or proven positional expansion.
// Indexed expansion is not inferred from aggregate identity alone.
#[test]
fn c13_js_known_spread_origins() {
    known_spread("js");
}
// Contract: [C13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c13)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn c13_ts_known_spread_origins() {
    known_spread("ts");
}
fn defaults(ext: &str, actual: &str, want_default: bool) {
    let source = format!(
        "function chosen(value={{fallback:3}}){{return value;}} function run(){{return chosen({actual});}}"
    );
    let native = Native::build(ext, &source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let chosen = native.function(&file, "function chosen");
    native.graph.source_calls(
        native.graph.declaration(&file, "function run"),
        &[native.graph.declaration(&file, "function chosen")],
    );
    let fallback = native.expression(chosen, "{fallback:3}");
    let supplied = native.expression(run, actual);
    let result = native.origins(&[fallback, supplied]);
    if want_default {
        Native::assert_origin_bounds(
            &result,
            native.formal(chosen, "value"),
            &[fallback],
            &[fallback, supplied],
        );
    } else {
        Native::assert_origins(&result, native.formal(chosen, "value"), &[supplied]);
    }
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: interprocedural origins. Undefined retains the required default
// origin under a conservative actual/default union; null/zero/false do not
// select the default. Fallback-only undefined precision remains an open subset.
#[test]
fn f11_js_undefined_default() {
    defaults("js", "undefined", true);
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f11_ts_undefined_default() {
    defaults("ts", "undefined", true);
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f11_js_null_no_default() {
    defaults("js", "null", false);
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f11_ts_null_no_default() {
    defaults("ts", "null", false);
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f11_js_zero_no_default() {
    defaults("js", "0", false);
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f11_ts_zero_no_default() {
    defaults("ts", "0", false);
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f11_js_false_no_default() {
    defaults("js", "false", false);
}
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f11_ts_false_no_default() {
    defaults("ts", "false", false);
}
fn comma(ext: &str) {
    let native = Native::build(
        ext,
        "function run(){const left={left:1};const right={right:2};return (left,right);}",
    );
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let left = native.expression(run, "{left:1}");
    let right = native.expression(run, "{right:2}");
    let result = native.origins(&[left, right]);
    Native::assert_origins(&result, native.expression(run, "(left,right)"), &[right]);
}
// Contract: [F18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f18)
// Comma evaluates its inputs but aliases only the final selected value.
#[test]
fn f18_js_comma_result_origin() {
    comma("js");
}
// Contract: [F18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f18)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f18_ts_comma_result_origin() {
    comma("ts");
}
fn logical(ext: &str, operator: &str, left: &str, want_right: bool) {
    let source =
        format!("function run(){{const right={{right:2}};return {left} {operator} right;}}");
    let native = Native::build(ext, &source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let lhs = native.expression(run, left);
    let rhs = native.expression(run, "{right:2}");
    let result = native.origins(&[lhs, rhs]);
    Native::assert_origin_bounds(
        &result,
        native.expression(run, &format!("{left} {operator} right")),
        &[if want_right { rhs } else { lhs }],
        &[lhs, rhs],
    );
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: conservative origins. Preserve the semantically selected producer,
// allowing the documented conditional-alternative union or a sound refinement.
// Exact truthiness/nullish value pruning remains open; CFG skip paths are separate.
#[test]
fn f2_js_zero_or() {
    logical("js", "||", "0", true);
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_ts_zero_or() {
    logical("ts", "||", "0", true);
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_js_zero_nullish() {
    logical("js", "??", "0", false);
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_ts_zero_nullish() {
    logical("ts", "??", "0", false);
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_js_null_nullish() {
    logical("js", "??", "null", true);
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_ts_null_nullish() {
    logical("ts", "??", "null", true);
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_js_false_and() {
    logical("js", "&&", "false", false);
}
// Contract: [F2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f2)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn f2_ts_false_and() {
    logical("ts", "&&", "false", false);
}

fn uncertain_callable_is_not_negative_proof(ext: &str) {
    let native = Native::build(ext, "function run(opaque){opaque();}");
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let formal = native.formal(run, "opaque");
    assert_eq!(native.icfg.function_cfgs[&run].operands.calls.len(), 1);
    let result = native.origins(&[formal]);
    assert!(native.refined_calls(&result, run, None).is_empty());
    assert!(result.diagnostics.iter().any(|diagnostic|matches!(diagnostic,rgctl_analysis::value_origins::OriginDiagnostic::UnresolvedCall(call) if call.caller==run)),"unknown input retains unresolved invocation evidence");
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        native.prove_no_callable(&result, run)
    }));
    assert!(
        proof.is_err(),
        "the oracle must reject an empty target set backed only by unknown input"
    );
}
// Contract: [G11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g11)
// Layer: analysis uncertainty + test-oracle guard. A missing target is not a
// proven absence. Setup and actual unresolved evidence are checked before
// catching the deliberate rejection, so parser/setup failure cannot pass this test.
#[test]
fn g11_js_unknown_callable_cannot_prove_no_target() {
    uncertain_callable_is_not_negative_proof("js");
}
// Contract: [G11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn g11_ts_unknown_callable_cannot_prove_no_target() {
    uncertain_callable_is_not_negative_proof("ts");
}
fn known_noncallable_has_value_proof(ext: &str) {
    let native = Native::build(ext, "function run(){const value=0;value();}");
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let zero = native.expression(run, "0");
    let result = native.origins(&[zero]);
    assert_eq!(native.icfg.function_cfgs[&run].operands.calls.len(), 1);
    assert!(native.refined_calls(&result, run, None).is_empty());
    native.prove_no_callable(&result, run);
}
// Contract: [C16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c16)
// Layer: PDG/value flow. Positive zero-literal provenance supports a noncallable
// conclusion independently of target lookup; this controls the uncertainty guard.
#[test]
fn c16_js_noncallable_literal_has_value_evidence() {
    known_noncallable_has_value_proof("js");
}
// Contract: [C16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c16)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn c16_ts_noncallable_literal_has_value_evidence() {
    known_noncallable_has_value_proof("ts");
}

fn opaque_upstream_result_cannot_be_dropped(ext: &str) {
    let source = "let held=0; function update(f){held=f();} function run(){held();} export function entry(f){update(f);run();}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let update = native.function(&file, "function update");
    let entry = native.function(&file, "function entry");
    let module = native
        .graph
        .nodes
        .iter()
        .find(|n| {
            n.node_type == rgctl_graph::schema::NodeType::File
                && n.file_path.as_deref() == native.graph.root.join(&file).to_str()
        })
        .unwrap()
        .id;
    let zero = native.expression(module, "0");
    let result = native.origins(&[zero, native.formal(update, "f"), native.formal(entry, "f")]);
    let read = native.expression(run, "held");
    assert!(
        result
            .labeled_origins(read)
            .contains(&(zero.function, zero.expression.0)),
        "the scenario must retain a known producer before testing the missing unknown alternative"
    );
    assert_eq!(
        native.icfg.function_cfgs[&update].operands.calls.len(),
        1,
        "the upstream source call is actually lowered"
    );
    assert!(result.diagnostics.iter().any(|diagnostic|matches!(diagnostic,rgctl_analysis::value_origins::OriginDiagnostic::UnresolvedCall(call) if call.caller==update)),"opaque producer-call uncertainty is observable");
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        native.prove_no_callable(&result, run)
    }));
    assert!(
        proof.is_err(),
        "a surviving zero origin cannot hide an unresolved upstream result"
    );
}
// Contract: [G11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g11)
// Layer: interprocedural uncertainty and oracle safety. Completeness must cover
// upstream producers, not only the observed caller's local diagnostics.
#[test]
fn g11_js_unknown_upstream_result_blocks_negative_proof() {
    opaque_upstream_result_cannot_be_dropped("js");
}
// Contract: [G11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g11)
// Layer: native/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn g11_ts_unknown_upstream_result_blocks_negative_proof() {
    opaque_upstream_result_cannot_be_dropped("ts");
}

fn unknown_with_state() -> (
    Native,
    super::flow_support::ObservedOrigins,
    uuid::Uuid,
    uuid::Uuid,
) {
    let source =
        "function chosen(){}function run(scope){let held=chosen;with(scope){held=0;}held();}";
    let native = Native::build("cjs", source);
    let run = native.function("case.cjs", "function run");
    let chosen = native.function("case.cjs", "function chosen");
    let zero = native.expression(run, "0");
    let scope = native.formal(run, "scope");
    let query = native.origins(&[zero, scope]);
    (native, query, run, chosen)
}
// Contract: [B13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b13)
// Contract: [B20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b20)
// Unknown with-object may receive the write instead of the lexical cell.
#[test]
fn b13_unknown_with_write_retains_outer_alternative_or_explicit_partial_evidence() {
    use rgctl_analysis::{local_value_flow::LocalFlowDiagnostic, value_origins::OriginDiagnostic};
    let (native, query, run, chosen) = unknown_with_state();
    let targets = native.refined_calls(&query, run, Some("held()"));
    assert!(targets.contains(&chosen) || query.diagnostics.iter().any(|d|matches!(d,OriginDiagnostic::Local{function,diagnostic:LocalFlowDiagnostic::PartialOperands|LocalFlowDiagnostic::UnmodeledWrite(_)|LocalFlowDiagnostic::AmbiguousOccurrence(_)} if *function==run)),"unknown with lookup cannot silently certify that a lexical store killed the callable");
}
// Contract: [G11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g11)
// Unknown binding side effects must be included in negative-proof completeness.
#[test]
fn g11_unknown_with_write_blocks_false_noncallability_proof() {
    let (native, query, run, _) = unknown_with_state();
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        native.prove_no_callable(&query, run)
    }));
    assert!(
        proof.is_err(),
        "an opaque with receiver cannot disappear from the noncallability proof"
    );
}
