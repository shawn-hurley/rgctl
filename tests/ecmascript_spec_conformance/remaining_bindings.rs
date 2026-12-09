//! Lexical capture and receiver/source-role witnesses. No concrete activation,
//! realm, boxing or global-object runtime model is needed for these observations.
use super::{flow_support::Native, support::Graph};
use rgctl_analysis::{call_bindings::ValueRef, operands::ExpressionKind};
use rgctl_graph::schema::{EdgeType, NodeType};
use std::collections::BTreeSet;
fn module(native: &Native, file: &str) -> uuid::Uuid {
    native
        .graph
        .nodes
        .iter()
        .find(|n| {
            n.node_type == NodeType::File
                && n.file_path.as_deref() == native.graph.root.join(file).to_str()
        })
        .unwrap()
        .id
}
fn loop_capture(ext: &str, lexical: bool) {
    let source = if lexical {
        "function owner(condition,consume){let held={outer:1};for(let held={inner:2};condition();){const read=()=>held;consume(read);}return held;}"
    } else {
        "const held={outer:1};function owner(condition,consume){for(var held={inner:2};condition();){const read=()=>held;consume(read);}return held;}"
    };
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let owner = native.function(&file, "function owner");
    let read = native.function(&file, "()=>held");
    let inner = native.expression(owner, "{inner:2}");
    let outer = native.expression(
        if lexical {
            owner
        } else {
            module(&native, &file)
        },
        "{outer:1}",
    );
    let captured = native.expression(read, "held");
    let declaration = source
        .find(if lexical {
            "let held={inner:2}"
        } else {
            "var held={inner:2}"
        })
        .unwrap()
        + 4;
    let links: Vec<_> = native
        .environment
        .transfers
        .iter()
        .filter(|t| t.to == captured)
        .collect();
    assert!(
        !links.is_empty(),
        "loop capture has real environment evidence"
    );
    for link in links {
        assert_eq!(link.binding.owner, owner);
        assert_eq!(link.binding.declaration.start as usize, declaration);
        assert_eq!(link.binding.declaration.end as usize, declaration + 4);
        assert_eq!(
            link.from, inner,
            "capture joins the loop binding rather than an outer same-spelled cell"
        );
    }
    let result = native.origins(&[outer, inner]);
    Native::assert_origins(&result, captured, &[inner]);
    let facts = &native.icfg.function_cfgs[&owner].operands;
    let returns: Vec<_> = facts
        .returns
        .iter()
        .flat_map(|r| r.values.slice(&facts.inputs).unwrap())
        .copied()
        .collect();
    assert_eq!(returns.len(), 1);
    Native::assert_origins(
        &result,
        ValueRef {
            function: owner,
            expression: returns[0],
        },
        &[if lexical { outer } else { inner }],
    );
}
// Contract: [B11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b11)
// Layer: declaration-qualified environment links + possible origins. A lexical
// for binding shadows only inside the loop; no per-iteration instance IDs claimed.
#[test]
fn b11_js_lexical_loop_capture_and_outer_read() {
    loop_capture("js", true);
}
// Contract: [B11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b11)
#[test]
fn b11_ts_lexical_loop_capture_and_outer_read() {
    loop_capture("ts", true);
}
// Contract: [B11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b11)
// Var remains the function binding after the loop and shadows the module cell.
#[test]
fn b11_js_var_loop_capture_and_following_read() {
    loop_capture("js", false);
}
// Contract: [B11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b11)
#[test]
fn b11_ts_var_loop_capture_and_following_read() {
    loop_capture("ts", false);
}
fn arrow_receiver(ext: &str) {
    let source = "const object={method(){return ()=> (this);}};const peer={different(){return ()=>this.value;}};";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let owner = native.function(&file, "method(){");
    let peer = native.function(&file, "different(){");
    let arrow = native.function(&file, "()=> (this)");
    let supplied = native.formal(owner, "this");
    let decoy = native.formal(peer, "this");
    let read = native.expression(arrow, "this");
    let result = native.origins(&[supplied, decoy]);
    Native::assert_origins(&result, read, &[supplied]);
}
// Contract: [C5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c5)
// Contract: [B17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b17)
// Layer: native receiver/capture origins. Lexical this comes from the enclosing
// source method; no guessed call/apply/bind receiver convention is supplied.
#[test]
fn c5_js_arrow_captures_owning_method_receiver() {
    arrow_receiver("js");
}
// Contract: [C5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c5)
#[test]
fn c5_ts_arrow_captures_owning_method_receiver() {
    arrow_receiver("ts");
}
// Contract: [C23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c23)
// Layer: receiver/binding origins, pinned Node22.9 CJS. An already-object member
// receiver retains its identity for strict and sloppy object methods. Boxing and
// global substitution are deliberately not inferred from this subset.
#[test]
fn c23_object_receiver_preserved_in_both_callee_modes() {
    let source = "const object={strictMethod(){'use strict';return this;},sloppyMethod(){return this;}};function run(){object.strictMethod();object.sloppyMethod();}";
    let native = Native::build("cjs", source);
    let owner = module(&native, "case.cjs");
    let value = native.expression(
        owner,
        "{strictMethod(){'use strict';return this;},sloppyMethod(){return this;}}",
    );
    let run = native.function("case.cjs", "function run");
    let strict = native.function("case.cjs", "strictMethod(){");
    let sloppy = native.function("case.cjs", "sloppyMethod(){");
    native.graph.source_calls(
        native.graph.declaration("case.cjs", "function run"),
        &[
            native.graph.declaration("case.cjs", "strictMethod(){"),
            native.graph.declaration("case.cjs", "sloppyMethod(){"),
        ],
    );
    assert_eq!(native.icfg.function_cfgs[&run].operands.calls.len(), 2);
    let result = native.origins(&[value]);
    for method in [strict, sloppy] {
        Native::assert_origins(&result, native.formal(method, "this"), &[value]);
    }
}
// Contract: [B19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b19)
// Layer: source write/read operands and cross-file decoy exclusion, sloppy CJS.
// Assignment syntax does not justify resolving to another module's declaration;
// whether global mutation succeeds is not a runtime-state assertion here.
#[test]
fn b19_sloppy_implicit_assignment_keeps_source_dependencies() {
    let source = "function target(){}function run(){unbound=target;return unbound();}";
    let native = Native::from_graph(Graph::build(&[
        ("case.cjs", source),
        ("decoy.cjs", "function unbound(){}"),
    ]));
    let run = native.function("case.cjs", "function run");
    let decoy = native.function("decoy.cjs", "function unbound");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let rhs = native.expression(run, "target");
    let writes: Vec<_> = facts
        .local_writes
        .iter()
        .filter(|w| facts.operand_name(facts.local_slots[w.slot.0 as usize]) == Some("unbound"))
        .collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].value, Some(rhs.expression));
    let callee = &facts.expressions[facts.calls[0].callee.0 as usize];
    let ExpressionKind::Name(name) = callee.kind else {
        panic!("source unbound read");
    };
    assert_eq!(facts.operand_name(name), Some("unbound"));
    assert!(
        !native
            .graph
            .edges
            .iter()
            .any(|e| e.from == run && e.to == decoy && e.edge_type == EdgeType::Calls)
    );
}
fn foreign_lookup(ext: &str) {
    let file = format!("case.{ext}");
    let source = "import {runInNewContext} from 'node:vm';function chosen(){}function run(){const foreign=runInNewContext('({chosen(){}})');return foreign.chosen();}";
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function run"), &[]);
    let facts = &native.icfg.function_cfgs[&run].operands;
    let calls: Vec<_> = facts
        .calls
        .iter()
        .filter(|c| {
            source.get(c.span.start as usize..c.span.end as usize) == Some("foreign.chosen()")
        })
        .collect();
    assert_eq!(calls.len(), 1);
    let receiver = calls[0].receiver.unwrap();
    let span = facts.expressions[receiver.0 as usize].span.unwrap();
    assert_eq!(&source[span.start as usize..span.end as usize], "foreign");
    let local = native.graph.declaration(&file, "function chosen");
    let start = source.find("function chosen(){}").unwrap() as u32;
    assert_eq!(local.start_byte, Some(start));
    assert_eq!(
        local.end_byte,
        Some(start + "function chosen(){}".len() as u32)
    );
    assert!(
        native
            .graph
            .nodes
            .iter()
            .filter(|n| n.node_type == NodeType::Function && n.name.as_str() == "chosen")
            .all(|n| n.id == local.id),
        "VM string text cannot replace or add a local source declaration"
    );
}
// Contract: [B22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b22)
// Layer: opaque host provenance + source receiver. Unknown foreign values and
// function-like strings do not select a same-named local source implementation.
#[test]
fn b22_js_foreign_host_result_not_local_member() {
    foreign_lookup("js");
}
// Contract: [B22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b22)
#[test]
fn b22_ts_foreign_host_result_not_local_member() {
    foreign_lookup("ts");
}
fn bound_constructor(ext: &str) {
    let file = format!("case.{ext}");
    let source = "function Item(first,second){}const receiver={};const Bound=Item.bind(receiver,1);function run(){return new Bound(2);}";
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let item = native.graph.declaration(&file, "function Item");
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function run"), &[item]);
    let targets: BTreeSet<_> = native
        .graph
        .edges
        .iter()
        .filter(|e| e.from == run && e.edge_type == EdgeType::Instantiates)
        .map(|e| e.to)
        .collect();
    assert_eq!(
        targets,
        BTreeSet::from([item.id]),
        "construction reaches the actual target, not bound this"
    );
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    assert_eq!(
        facts.calls[0].kind,
        rgctl_analysis::operands::InvocationKind::Construction
    );
    let args = facts.calls[0].arguments.slice(&facts.arguments).unwrap();
    assert_eq!(args.len(), 1);
    let span = facts.expressions[args[0].value.0 as usize].span.unwrap();
    assert_eq!(&source[span.start as usize..span.end as usize], "2");
    // Bound prefix-to-formal and actual constructed receiver flow remain separate.
}
// Contract: [C10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c10)
// Layer: source constructor target + native explicit actuals. No fabricated
// constructor or assertion that the bound this object becomes the instance.
#[test]
fn c10_js_bound_constructor_target_and_explicit_argument() {
    bound_constructor("js");
}
// Contract: [C10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c10)
#[test]
fn c10_ts_bound_constructor_target_and_explicit_argument() {
    bound_constructor("ts");
}
fn new_target_roles(ext: &str) {
    let source = "function Executed(){return new.target;}function Other(){}function target(){}function run(){return Reflect.construct(Executed,[],Other);}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let executed = native.function(&file, "function Executed");
    let run = native.function(&file, "function run");
    let meta = native.expression(executed, "new.target");
    let body = &native.icfg.function_cfgs[&executed].operands;
    if let ExpressionKind::Name(name) = body.expressions[meta.expression.0 as usize].kind {
        assert_eq!(
            body.operand_name(name),
            Some("new.target"),
            "only the reserved meta-binding is eligible; ordinary target names are unrelated"
        );
    }
    assert!(body.returns.iter().any(|r| {
        r.values
            .slice(&body.inputs)
            .unwrap()
            .contains(&meta.expression)
    }));
    native
        .graph
        .source_calls(native.graph.declaration(&file, "function Executed"), &[]);
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let texts: Vec<_> = facts.calls[0]
        .arguments
        .slice(&facts.arguments)
        .unwrap()
        .iter()
        .map(|a| {
            let span = facts.expressions[a.value.0 as usize].span.unwrap();
            &source[span.start as usize..span.end as usize]
        })
        .collect();
    assert_eq!(
        texts,
        vec!["Executed", "[]", "Other"],
        "executed target and newTarget retain separate source argument roles"
    );
}
// Contract: [O19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o19)
// Layer: native meta-property/argument roles. This does not claim concrete
// newTarget propagation through an unmodeled Reflect summary.
#[test]
fn o19_js_new_target_meta_and_reflect_source_roles() {
    new_target_roles("js");
}
// Contract: [O19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o19)
#[test]
fn o19_ts_new_target_meta_and_reflect_source_roles() {
    new_target_roles("ts");
}
