//! Source-to-final-graph binding/callable selection. These assertions establish
//! source targets, not receiver boxing, formal origins, or runtime execution order.
use super::flow_support::flow_case;
use super::support::dual_case;

// Contract: [B4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b4)
// Hoisted declaration versus a same-spelled sibling; source order does not hide it.
dual_case!(
    b4_js_hoisted_function,
    b4_ts_hoisted_function,
    "function run(){ chosen(); function chosen(){ return 1; } } function chosen(){ return 2; }",
    &[("function run", &["function chosen(){ return 1"])]
);

// Contract: [B4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b4)
// Hoisted undefined var blocks the outer function even before the declaration.
dual_case!(
    b4_js_undefined_var_shadows,
    b4_ts_undefined_var_shadows,
    "function chosen(){} function run(){ chosen(); var chosen; }",
    &[("function run", &[])]
);

// Contract: [B5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b5)
// TDZ exclusion only: no outer target before initialization; no abrupt-flow claim.
dual_case!(
    b5_js_tdz_let,
    b5_ts_tdz_let,
    "function chosen(){} function run(){ chosen(); let chosen=0; }",
    &[("function run", &[])]
);
dual_case!(
    b5_js_tdz_class,
    b5_ts_tdz_class,
    "function Chosen(){} function run(){ Chosen(); class Chosen {} }",
    &[("function run", &[])]
);

// Contract: [B6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b6)
// Every parameter-pattern binding blocks fallback, including aliases and rest.
dual_case!(
    b6_js_nested_parameter_binding,
    b6_ts_nested_parameter_binding,
    "function chosen(){} function run({nested:{handler:chosen}}){chosen();}",
    &[("function run", &[])]
);
dual_case!(
    b6_js_rest_parameter_binding,
    b6_ts_rest_parameter_binding,
    "function chosen(){} function run(...chosen){chosen();}",
    &[("function run", &[])]
);

// Contract: [B7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b7)
// Destructured catch scope ends before the enclosing function's later call.
dual_case!(
    b7_js_destructured_catch,
    b7_ts_destructured_catch,
    "function chosen(){} function run(){try{throw {handler:Math.abs};}catch({handler:chosen}){chosen();} chosen();}",
    &[("function run", &["function chosen"])]
);

// Contract: [B8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b8)
// The private function-expression self name excludes an outer same-name declaration.
dual_case!(
    b8_js_private_self_after_alias,
    b8_ts_private_self_after_alias,
    "function inner(){return 0;} const held=function inner(){inner();}; function run(){held();}",
    &[
        ("function inner(){inner", &["function inner(){inner"]),
        ("function run", &["function inner(){inner"])
    ]
);

// Contract: [B9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b9)
// A named class expression supplies its internal static receiver, not an outer class.
dual_case!(
    b9_js_class_expression_internal_name,
    b9_ts_class_expression_internal_name,
    "class Internal {static step(){return 0;}} const Held=class Internal {static step(){return 1;} static run(){Internal.step();}};",
    &[("static run", &["static step(){return 1"])]
);

// Contract: [B14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b14)
// Calls in a parameter initializer cannot see a body-only function declaration.
dual_case!(
    b14_js_parameter_environment,
    b14_ts_parameter_environment,
    "function chosen(){return 1;} function run(value=chosen()){function chosen(){return 2;} return value;}",
    &[("function run", &["function chosen(){return 1"])]
);
dual_case!(
    b14_js_default_closure_environment,
    b14_ts_default_closure_environment,
    "function chosen(){return 1;} function run(value=()=>chosen()){function chosen(){return 2;} return value;}",
    &[
        ("()=>chosen()", &["function chosen(){return 1"]),
        ("function run", &[])
    ]
);

// Contract: [B21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b21)
// An inferred presentation name is not an additional external binding.
dual_case!(
    b21_js_inferred_name_not_binding,
    b21_ts_inferred_name_not_binding,
    "function display(){return 1;} const holder={display:()=>2}; function run(){display();}",
    &[("function run", &["function display"])]
);

// Contract: [C2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c2)
// A const alias keeps its callable origin; assignment-name decoys are excluded.
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    c2_js_const_alias,
    c2_ts_const_alias,
    "function chosen(){} function alias(){} const aliasValue=chosen; function run(){aliasValue();}",
    &[("function run", "aliasValue()", &["function chosen"])]
);
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    c2_js_returned_callable,
    c2_ts_returned_callable,
    "function chosen(){} function factory(){return chosen;} function run(){const result=factory();result();}",
    &[("function run", "result()", &["function chosen"])],
    &[("function run", "function factory")]
);

// Contract: [C4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c4)
// Detached method retains target; receiver loss requires separate procedural tests.
dual_case!(
    c4_js_detached_method_target,
    c4_ts_detached_method_target,
    "class Item {step(){return 1;}} function step(){} const item=new Item(); const held=item.step; function run(){held();}",
    &[("function run", &["step(){return 1"])]
);
dual_case!(
    c4_js_parentheses_preserve_member,
    c4_ts_parentheses_preserve_member,
    "class Item {step(){return 1;}} function step(){} const item=new Item(); function run(){(item.step)();}",
    &[("function run", &["step(){return 1"])]
);

// Contract: [C8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c8)
// Constructing a bound value does not execute the target body.
dual_case!(
    c8_js_bind_is_not_invocation,
    c8_ts_bind_is_not_invocation,
    "function chosen(){} function run(){return chosen.bind(null,1);}",
    &[("function run", &[])]
);
// Contract: [C9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c9)
// Calling a bound value does execute the target; no argument/this-flow credit.
dual_case!(
    c9_js_bound_target,
    c9_ts_bound_target,
    "function chosen(){} const held=chosen.bind(null,1); function run(){held(2);}",
    &[("function run", &["function chosen"])]
);

// Contract: [C11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c11)
// Potential non-nullish target only; short-circuit paths are tested procedurally.
dual_case!(
    c11_js_optional_known_target,
    c11_ts_optional_known_target,
    "function chosen(){} function run(){chosen?.();}",
    &[("function run", &["function chosen"])]
);

// Contract: [C14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c14)
// Parenthesized names and source-written immediately invoked expressions.
dual_case!(
    c14_js_grouped_name,
    c14_ts_grouped_name,
    "function chosen(){} function run(){((chosen))();}",
    &[("function run", &["function chosen"])]
);
dual_case!(
    c14_js_function_iife,
    c14_ts_function_iife,
    "function run(){(function immediate(){return 1;})();}",
    &[("function run", &["function immediate"])]
);
dual_case!(
    c14_js_arrow_iife,
    c14_ts_arrow_iife,
    "function run(){(()=>1)();}",
    &[("function run", &["()=>1"])]
);

// Contract: [F23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f23)
// Contract: [A7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a7)
// Ownership/opaque-recipient subset only; no host scheduling semantics claimed.
// Contract: [C15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c15)
// A passed callback's body retains ownership; opaque registration proves no call.
dual_case!(
    c15_js_opaque_recipient,
    c15_ts_opaque_recipient,
    "function leaf(){} function handler(){leaf();} function run(opaque){opaque(handler);}",
    &[
        ("function run", &[]),
        ("function handler", &["function leaf"])
    ]
);

// Contract: [C16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c16)
// Known noncallable reassignment excludes the previous callable value.
// Layer: PDG/interprocedural callable refinement.
flow_case!(
    c16_js_noncallable_reassignment,
    c16_ts_noncallable_reassignment,
    "function chosen(){} function run(){let selected=chosen;selected=0;selected();}",
    &[("function run", "selected()", &[])]
);

// Contract: [C19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c19)
// Tail position must retain the actual named call edge.
dual_case!(
    c19_js_tail_call,
    c19_ts_tail_call,
    "function chosen(){} function run(){return chosen();}",
    &[("function run", &["function chosen"])]
);

// Contract: [C20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c20)
// Node 22.9 CommonJS/sloppy profile: an eval parameter is an ordinary binding.
// This parameter name is not a valid binding in the strict Module profile.
#[test]
fn c20_js_sloppy_shadowed_eval() {
    super::support::local(
        "cjs",
        "function selected(){} function run(eval){eval('selected()');}",
        &[("function run", &[])],
    );
}
// Contract: [C21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c21)
// String source passed to indirect eval is not an ordinary source declaration.
dual_case!(
    c21_js_eval_text_is_dynamic,
    c21_ts_eval_text_is_dynamic,
    "function chosen(){} function run(){(0,eval)('chosen()');}",
    &[("function run", &[])]
);
// Contract: [C22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c22)
// Dynamic constructor strings do not acquire the enclosing source's local bindings.
dual_case!(
    c22_js_dynamic_function_text,
    c22_ts_dynamic_function_text,
    "function chosen(){} function run(){return Function('return chosen()');}",
    &[("function run", &[])]
);
