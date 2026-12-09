//! TypeScript 5.9.3 syntax profile. No emit-dependent behavior is inferred here;
//! runtime shared semantics and erased-wrapper operands are asserted separately.
use super::support::{Graph, local};

// Contract: [TS4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts4)
// Only the implementation body can be an executable target, never an overload signature.
#[test]
fn ts4_overloads_select_single_implementation() {
    local(
        "ts",
        "function chosen(value:string):string; function chosen(value:number):number; function chosen(value:any){return value;} function run(){chosen(1);chosen('one');}",
        &[("function run", &["function chosen(value:any)"])],
    );
}
// Contract: [TS12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts12)
// A value instantiation expression does not invoke its generic function. A later
// call through the returned instantiated value retains the original source body.
#[test]
fn ts12_instantiation_value_not_invocation() {
    local(
        "ts",
        "function chosen<T>(value:T){return value;} function factory(){return chosen<number>;} function run(){const held=factory();held(1);}",
        &[
            ("function factory", &[]),
            ("function run", &["function factory", "function chosen"]),
        ],
    );
}
// Contract: [TS14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts14)
// TypeScript private is an ordinary emitted property, distinct from a #private brand.
#[test]
fn ts14_accessibility_not_private_brand() {
    local(
        "ts",
        "class Item {private step(){return 1;} #step(){return 2;}} const item=new Item(); function run(){(item as any).step();}",
        &[("function run", &["private step"])],
    );
}
// Contract: [TS18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts18)
// satisfies retains a function value; type syntax introduces no invocation.
#[test]
fn ts18_satisfies_keeps_callable_value() {
    local(
        "ts",
        "function chosen(value:number){return value;} const held=chosen satisfies (value:number)=>number; function run(){held(1);}",
        &[("function run", &["function chosen"])],
    );
}
// Contract: [TS3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts3)
// Non-null assertion of a known callable does not replace its actual origin.
#[test]
fn ts3_non_null_keeps_callable_value() {
    local(
        "ts",
        "function chosen(){} const held=chosen; function run(){held!();}",
        &[("function run", &["function chosen"])],
    );
}
// Contract: [TS13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts13)
// Native formal roles preserve erased this separately from positional actuals.
#[test]
fn ts13_this_parameter_does_not_shift_positions() {
    use rgctl_analysis::operands::FormalKind;
    let source = "function run(this:{flag:boolean},first:number,second?:number){return target(first,second);}";
    let cfg =
        rgctl_analysis::cfg_builder::build_cfg_for_function("typescript", source, "run").unwrap();
    let positional: Vec<_> = cfg
        .operands
        .formals
        .iter()
        .filter_map(|formal| match formal.kind {
            FormalKind::Positional(position) => {
                Some((position, cfg.operands.operand_name(formal.name).unwrap()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(positional, vec![(0, "first"), (1, "second")]);
    let receivers: Vec<_> = cfg
        .operands
        .formals
        .iter()
        .filter(|formal| cfg.operands.operand_name(formal.name) == Some("this"))
        .collect();
    assert_eq!(
        receivers.len(),
        1,
        "explicit this has exactly one receiver record"
    );
    assert_eq!(receivers[0].kind, FormalKind::Receiver);
}
// Contract: [TS20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts20)
// A function/namespace merge shares its runtime value without merging the member
// body into the function or losing the member's declaration ownership.
#[test]
fn ts20_function_namespace_merge() {
    let graph = Graph::build(&[(
        "case.ts",
        "function Item(){return 0;} namespace Item {export function step(){return 1;}} function run(){Item();Item.step();}",
    )]);
    graph.source_calls(
        graph.declaration("case.ts", "function run"),
        &[
            graph.declaration("case.ts", "function Item"),
            graph.declaration("case.ts", "function step"),
        ],
    );
}
