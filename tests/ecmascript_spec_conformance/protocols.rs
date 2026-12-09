//! Source-to-final-graph implicit hooks. A hook body is a source declaration;
//! the abstract conversion/iteration algorithms need no engine implementation graph.
use super::flow_support::flow_case;
use super::support::dual_case;

// Contract: [F19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f19)
// Proven Symbol.toPrimitive wins over same-object ordinary conversion fallbacks.
dual_case!(
    f19_js_to_primitive_hook,
    f19_ts_to_primitive_hook,
    "const value={[Symbol.toPrimitive]:function actual(hint){return 1;},valueOf:function unused(){return 2;}}; function run(){return +value;}",
    &[("function run", &["function actual"])]
);
// Contract: [F19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f19)
// Ordinary numeric conversion tries valueOf then toString after a nonprimitive result.
dual_case!(
    f19_js_conversion_fallback,
    f19_ts_conversion_fallback,
    "const value={valueOf:function first(){return {};},toString:function second(){return '1';}}; function run(){return +value;}",
    &[("function run", &["function first", "function second"])]
);
// Contract: [F20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f20)
// Truthiness does not call ordinary conversion methods or Symbol.toPrimitive.
dual_case!(
    f20_js_truthiness_no_coercion,
    f20_ts_truthiness_no_coercion,
    "const value={valueOf:function unused(){return 0;},[Symbol.toPrimitive]:function alsoUnused(){return 0;}}; function run(){if(value){return 1;}return 0;}",
    &[("function run", &[])]
);
// Contract: [F20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f20)
// void retains operand effects rather than discarding the source invocation.
dual_case!(
    f20_js_void_keeps_effect,
    f20_ts_void_keeps_effect,
    "function effect(){} function run(){return void effect();}",
    &[("function run", &["function effect"])]
);
// Contract: [F21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f21)
// Addition can invoke a source conversion hook; result-value typing is separate.
dual_case!(
    f21_js_addition_coercion,
    f21_ts_addition_coercion,
    "const value={valueOf:function actual(){return 1;}}; function run(){return value+2;}",
    &[("function run", &["function actual"])]
);
// Contract: [F24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f24)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
// For-of consumer subset; other consumers have separate witnesses.
// A break closes the proven iterator: acquire, next, return are distinct source hooks.
dual_case!(
    f24_js_break_closes_iterator,
    f24_ts_break_closes_iterator,
    "const iterator={next:function nextStep(){return {value:1,done:false};},return:function closeStep(){return {done:true};}}; const iterable={[Symbol.iterator]:function acquire(){return iterator;}}; function run(){for(const item of iterable){break;}}",
    &[(
        "function run",
        &[
            "function acquire",
            "function nextStep",
            "function closeStep"
        ]
    )]
);
// Contract: [F24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f24)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
// For-of consumer subset; other consumers have separate witnesses.
// Exhaustion does not use IteratorClose; a merely present return method is not invoked.
dual_case!(
    f24_js_exhaustion_does_not_close,
    f24_ts_exhaustion_does_not_close,
    "const iterator={next:function nextStep(){return {done:true};},return:function closeStep(){return {done:true};}}; const iterable={[Symbol.iterator]:function acquire(){return iterator;}}; function run(){for(const item of iterable){}}",
    &[("function run", &["function acquire", "function nextStep"])]
);
// Contract: [I8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i8)
// CopyDataProperties invokes the source getter but creates a data property, so
// the inherited destination setter does not run as it would for ordinary Set.
dual_case!(
    i8_js_spread_get_without_target_set,
    i8_ts_spread_get_without_target_set,
    "const source={get value(){return 1;}}; const prototype={set value(v){}}; function run(){return {__proto__:prototype,...source};}",
    &[("function run", &["get value"])]
);
// Contract: [I9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i9)
// Defining the accessor is not invoking its getter body.
dual_case!(
    i9_js_define_getter_does_not_invoke,
    i9_ts_define_getter_does_not_invoke,
    "function getter(){return 1;} const value={}; function run(){Object.defineProperty(value,'field',{get:getter});}",
    &[("function run", &[])]
);
// Contract: [I15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i15)
// Boolean(object) never invokes valueOf; this is a non-invocation subset only.
dual_case!(
    i15_js_boolean_object_no_hook,
    i15_ts_boolean_object_no_hook,
    "const value={valueOf:function unused(){return 0;}}; function run(){return Boolean(value);}",
    &[("function run", &[])]
);
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// A copied element remains the original callable; copying alone does not call it.
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    i36_js_slice_callable_origin,
    i36_ts_slice_callable_origin,
    "function chosen(){} const source=[chosen]; function run(){const copied=source.slice();return copied[0]();}",
    &[("function run", "copied[0]()", &["function chosen"])]
);
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
// pop returns the removed value, whereas push returns a numeric length.
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    i37_js_pop_callable_origin,
    i37_ts_pop_callable_origin,
    "function chosen(){} const source=[chosen]; function run(){const removed=source.pop();return removed();}",
    &[("function run", "removed()", &["function chosen"])]
);
fn push_result_dependency(ext: &str) {
    use super::flow_support::Native;
    use rgctl_analysis::{call_bindings::ValueRef, operands::ExpressionKind};
    let source = "function chosen(){}function run(){const source=[];const length=source.push(chosen);return length;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let api = native.graph.standard("Array.prototype.push");
    native
        .graph
        .calls(native.graph.declaration(&file, "function run"), &[api]);
    native.graph.source_calls(api, &[]);
    assert_eq!(facts.calls.len(), 1);
    let call = &facts.calls[0];
    let receiver = call.receiver.unwrap();
    let span = facts.expressions[receiver.0 as usize].span.unwrap();
    assert_eq!(&source[span.start as usize..span.end as usize], "source");
    let args = call.arguments.slice(&facts.arguments).unwrap();
    assert_eq!(args.len(), 1);
    let argument = native.expression(run, "chosen");
    assert_eq!(args[0].value, argument.expression);
    assert_ne!(call.result, argument.expression);
    assert!(matches!(
        facts.expressions[call.result.0 as usize].kind,
        ExpressionKind::CallResult(_)
    ));
    let result = ValueRef {
        function: run,
        expression: call.result,
    };
    let query = native.origins(&[result, argument]);
    let returned = native.expression(run, "length");
    Native::assert_origins(&query, returned, &[result]);
    let chosen = native.function(&file, "function chosen");
    let returned_origins = query.origins(returned);
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == chosen && returned_origins.contains(&c.origin)),
        "push result cannot inherit the stored function's canonical callable origin"
    );
    // This proves result dependency and source callback exclusion, not the
    // noncallability of a generated primitive that has no source literal seed.
}
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
// Layer: API/native/result dependency. Push stores the callable argument without
// invoking it and returns its own result, rather than an alias of the callable.
#[test]
fn i37_js_push_result_dependency_not_argument_alias() {
    push_result_dependency("js");
}
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
// Contract: [I4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i4)
#[test]
fn i37_ts_push_result_dependency_not_argument_alias() {
    push_result_dependency("ts");
}
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
// A Map value can be callable, but insertion does not invoke it.
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    i43_js_map_get_callable_origin,
    i43_ts_map_get_callable_origin,
    "function chosen(){} const table=new Map(); function run(){table.set('key',chosen);const held=table.get('key');return held();}",
    &[("function run", "held()", &["function chosen"])]
);
// Contract: [I52](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i52)
// Dereference may expose the target or undefined; only its subsequent invocation
// contributes this possible target. No guaranteed collection/lifetime assertion.
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    i52_js_weakref_callable_origin,
    i52_ts_weakref_callable_origin,
    "function chosen(){} const reference=new WeakRef(chosen); function run(){const held=reference.deref();return held?.();}",
    &[("function run", "held?.()", &["function chosen"])]
);

// Contract: [I11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i11)
// fromEntries stores a callable entry value; invoking the result slot reaches it.
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    i11_js_from_entries_callable_origin,
    i11_ts_from_entries_callable_origin,
    "function chosen(){} const entries=[['chosen',chosen]]; function run(){const value=Object.fromEntries(entries);return value.chosen();}",
    &[("function run", "value.chosen()", &["function chosen"])]
);
// Contract: [I19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i19)
// Date as an ordinary function ignores the argument value without converting it.
dual_case!(
    i19_js_date_call_ignores_coercion,
    i19_ts_date_call_ignores_coercion,
    "const value={valueOf:function unused(){return 1;}}; function run(){return Date(value);}",
    &[("function run", &[])]
);
// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
// Contract: [O16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o16)
// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// A proven proxy apply trap executes instead of transparently calling its target.
dual_case!(
    i69_js_proxy_apply_not_transparent,
    i69_ts_proxy_apply_not_transparent,
    "function target(){return 0;} const handler={apply:function applyTrap(){return 1;}}; const value=new Proxy(target,handler); function run(){return value();}",
    &[("function run", &["function applyTrap"])]
);
