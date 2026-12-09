//! Final distinct source semantic partitions identified by the complete row audit.
use super::{
    flow_support::Native,
    support::{Graph, dual_case},
};
use rgctl_graph::schema::EdgeType;
fn invalid_region(ext: &str, fragment: &str) {
    let file = format!("case.{ext}");
    let source = format!("function chosen(){{}}{fragment}function valid(){{chosen();}}");
    let graph = Graph::recovered(&[(&file, &source)]);
    graph.source_calls(
        graph.declaration(&file, "function valid"),
        &[graph.declaration(&file, "function chosen")],
    );
    let start = source.find(fragment).unwrap() + fragment.find("chosen()").unwrap();
    let selected = graph.at_site(&file, start, start + "chosen()".len());
    let chosen = selected.declaration(&file, "function chosen");
    assert!(
        !selected
            .edges
            .iter()
            .any(|e| e.to == chosen.id && e.edge_type == EdgeType::Calls),
        "invalid source region cannot contribute a successful resolved call, regardless of owner representation"
    );
}
fn arrow_super_this(ext: &str) {
    let source =
        "class Base{step(){return this;}}class Item extends Base{step(){return ()=>super.step();}}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let owner = native.function(&file, "step(){return ()=>");
    let base = native.function(&file, "step(){return this");
    let supplied = native.formal(owner, "this");
    let query = native.origins(&[supplied]);
    Native::assert_origins(&query, native.formal(base, "this"), &[supplied]);
}
fn arrow_new_target(ext: &str) {
    let source = "function target(){}function Item(){function ordinary(){return new.target;}ordinary();return ()=>new.target;}function run(){const arrow=new Item();return arrow();}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let item = native.function(&file, "function Item");
    let ordinary = native.function(&file, "function ordinary");
    let arrow = native.function(&file, "()=>new.target");
    let query = native.origins(&[]);
    let origins = query.origins(native.expression(arrow, "new.target"));
    assert!(
        query
            .callable_values
            .iter()
            .any(|c| c.callee == item && origins.contains(&c.origin)),
        "arrow meta value preserves its actual source constructor, not the invoking arrow call"
    );
    let origins = query.origins(native.expression(ordinary, "new.target"));
    assert!(
        !query
            .callable_values
            .iter()
            .any(|c| c.callee == item && origins.contains(&c.origin)),
        "ordinary nested call has a separate new.target binding; qualified unknown is allowed"
    );
}
fn tag_substitution(ext: &str) {
    let source = "function tag(site,value){return value;}function run(){const actual={actual:1};const result=tag`raw\\n${actual}`;return result;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let tag = native.function(&file, "function tag");
    let actual = native.expression(run, "{actual:1}");
    let query = native.origins(&[actual]);
    Native::assert_origins(&query, native.formal(tag, "value"), &[actual]);
    Native::assert_origins(&query, native.expression(run, "result"), &[actual]);
    // Generated template object/cooked/raw primitives use the approved transfer view;
    // source substitution is a separate actual, never a replacement template-site value.
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_duplicate_lexical_region_no_resolved_source_proof() {
    invalid_region("js", "function invalid(){let held;let held;chosen();}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_duplicate_private_region_no_resolved_source_proof() {
    invalid_region("js", "class Invalid{#held;#held;method(){chosen();}}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_illegal_super_region_no_resolved_source_proof() {
    invalid_region("js", "function invalid(){super.step();chosen();}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_illegal_await_region_no_resolved_source_proof() {
    invalid_region("js", "function invalid(){await chosen();}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_illegal_yield_region_no_resolved_source_proof() {
    invalid_region("js", "function invalid(){yield chosen();}");
}

// Contract: [B17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b17)
#[test]
fn b17_js_arrow_super_preserves_owner_this() {
    arrow_super_this("js");
}

// Contract: [B17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b17)
#[test]
fn b17_js_arrow_new_target_lexical_vs_ordinary_boundary() {
    arrow_new_target("js");
}

// Contract: [C12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c12)
#[test]
fn c12_js_tag_source_substitution_actual_and_result() {
    tag_substitution("js");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_duplicate_lexical_region_no_resolved_source_proof() {
    invalid_region("ts", "function invalid(){let held;let held;chosen();}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_duplicate_private_region_no_resolved_source_proof() {
    invalid_region("ts", "class Invalid{#held;#held;method(){chosen();}}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_illegal_super_region_no_resolved_source_proof() {
    invalid_region("ts", "function invalid(){super.step();chosen();}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_illegal_await_region_no_resolved_source_proof() {
    invalid_region("ts", "function invalid(){await chosen();}");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_ts_illegal_yield_region_no_resolved_source_proof() {
    invalid_region("ts", "function invalid(){yield chosen();}");
}

// Contract: [B17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b17)
#[test]
fn b17_ts_arrow_super_preserves_owner_this() {
    arrow_super_this("ts");
}

// Contract: [B17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b17)
#[test]
fn b17_ts_arrow_new_target_lexical_vs_ordinary_boundary() {
    arrow_new_target("ts");
}

// Contract: [C12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c12)
#[test]
fn c12_ts_tag_source_substitution_actual_and_result() {
    tag_substitution("ts");
}

// Contract: [O11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11)
dual_case!(
    o11_js_getter_only_write_does_not_call_getter,
    o11_ts_getter_only_write_does_not_call_getter,
    "class Item{get value(){return 1;}}const item=new Item();function run(){item.value=1;}",
    &[("function run", &[])]
);

// Contract: [O11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11)
dual_case!(
    o11_js_setter_only_read_does_not_call_setter,
    o11_ts_setter_only_read_does_not_call_setter,
    "class Item{set value(v){}}const item=new Item();function run(){return item.value;}",
    &[("function run", &[])]
);

// Contract: [N10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n10)
#[test]
fn n10_ordinary_create_require_name_does_not_grant_loader_capability() {
    let (_root, graph) = Graph::project(&[
        (
            "client.mjs",
            "function actual(){}function createRequire(url){return function loader(name){return actual;};}const loader=createRequire(0);const chosen=loader('./provider.cjs');function run(){chosen();}",
        ),
        ("provider.cjs", "module.exports=function decoy(){};"),
    ]);
    super::host_resolution::expect(&graph, "client.mjs", &[]);
    let native = Native::from_graph(graph);
    let run = native.function("client.mjs", "function run");
    let actual = native.function("client.mjs", "function actual");
    let query = native.origins(&[]);
    assert_eq!(
        native.refined_calls(&query, run, Some("chosen()")),
        std::collections::BTreeSet::from([actual])
    );
}

fn arrow_peer_receiver(ext: &str) {
    let source = "function make(){return ()=>this;}const owner={make};const peer={};function run(){const held=owner.make();peer.held=held;return peer.held();}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let module = native
        .graph
        .nodes
        .iter()
        .find(|n| n.node_type == rgctl_graph::schema::NodeType::File)
        .unwrap()
        .id;
    let owner = native.expression(module, "{make}");
    let peer = native.expression(module, "{}");
    let query = native.origins(&[owner, peer]);
    Native::assert_origins(&query, native.expression(run, "peer.held()"), &[owner]);
}

// Contract: [C5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c5)
#[test]
fn c5_js_arrow_peer_call_cannot_replace_owner_receiver() {
    arrow_peer_receiver("js");
}

// Contract: [C5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c5)
#[test]
fn c5_ts_arrow_peer_call_cannot_replace_owner_receiver() {
    arrow_peer_receiver("ts");
}

fn has_instance_roles(ext: &str) {
    let source = "class Item{static [Symbol.hasInstance](candidate){void this;return true;}}function run(){const actual={actual:1};return actual instanceof Item;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let hook = native.function(&file, "static [Symbol.hasInstance]");
    let actual = native.expression(run, "{actual:1}");
    let constructor = native.expression(run, "Item");
    let query = native.origins(&[actual, constructor]);
    Native::assert_origins(&query, native.formal(hook, "candidate"), &[actual]);
    Native::assert_origins(&query, native.formal(hook, "this"), &[constructor]);
}
pub(super) fn partial_operation(
    native: &Native,
    query: &super::flow_support::ObservedOrigins,
    owner: uuid::Uuid,
    start: usize,
    end: usize,
) -> bool {
    use rgctl_analysis::{
        environment::EnvironmentDiagnostic as E, local_value_flow::LocalFlowDiagnostic as L,
        operands::OperandDiagnosticKind as O, value_origins::OriginDiagnostic as D,
    };
    let facts = &native.icfg.function_cfgs[&owner].operands;
    let overlaps = |span: rgctl_analysis::operands::OperandSpan| {
        (span.start as usize) < end && start < (span.end as usize)
    };
    let value_at = |value: rgctl_analysis::call_bindings::ValueRef| {
        value.function == owner
            && native.icfg.function_cfgs[&owner].operands.expressions[value.expression.0 as usize]
                .span
                .is_some_and(overlaps)
    };
    let call_at = |call: rgctl_analysis::call_bindings::CallRef| {
        call.caller == owner && overlaps(facts.calls[call.site.0 as usize].span)
    };
    facts
        .diagnostics
        .iter()
        .any(|d| d.kind != O::NestedCallable && overlaps(d.span))
        || query.diagnostics.iter().any(|d| match d {
            D::Local {
                function,
                diagnostic: L::UnmodeledWrite(expression),
            } => value_at(rgctl_analysis::call_bindings::ValueRef {
                function: *function,
                expression: *expression,
            }),
            // Procedure-wide partial storage/operand diagnostics do not qualify
            // a specific mutation. The overlapping native diagnostics above do.
            D::Environment(E::UnresolvedRead { value, .. } | E::UnresolvedImport { value, .. }) => {
                value_at(*value)
            }
            D::UnresolvedCall(call) | D::UnsupportedCallableArguments(call) => call_at(*call),
            D::Binding { target, .. }
            | D::BindingError(target)
            | D::UnsupportedTransfer { target, .. }
            | D::ImplicitValue { target, .. } => call_at(target.call),
            _ => false,
        })
}
fn failed_store(ext: &str, kind: &str) {
    let (setup, operation, read) = match kind {
        "descriptor" => (
            "const object={};Object.preventExtensions(object);",
            "Object.defineProperty(object,'slot',{value:chosen});",
            "object.slot",
        ),
        "string" => ("const object='text';", "object[0]=chosen;", "object[0]"),
        "integer_indexed" => (
            "const object=new Uint8Array(1);",
            "object[0]=chosen;",
            "object[0]",
        ),
        _ => unreachable!(),
    };
    let source = format!(
        "function chosen(){{}}function run(){{{setup}try{{{operation}}}catch(error){{}}return {read};}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let run = native.function(&file, "function run");
    let chosen = native.function(&file, "function chosen");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let reference = native.expression(run, "chosen");
    let query = native.origins(&[]);
    let reference_origins = query.origins(reference);
    assert!(
        query
            .callable_values
            .iter()
            .any(|c| c.callee == chosen && reference_origins.contains(&c.origin)),
        "the attempted stored input is a real analyzed source callable"
    );
    let start = source.find(operation).unwrap();
    // Select the actual returned read; the same text also occurs in the store LHS.
    let returned: Vec<_> = facts
        .returns
        .iter()
        .flat_map(|ret| ret.values.slice(&facts.inputs).unwrap())
        .copied()
        .collect();
    assert_eq!(returned.len(), 1, "one actual returned property read");
    let read_value = rgctl_analysis::call_bindings::ValueRef {
        function: run,
        expression: returned[0],
    };
    let read_span = facts.expressions[read_value.expression.0 as usize]
        .span
        .unwrap();
    assert_eq!(
        &source[read_span.start as usize..read_span.end as usize],
        read
    );
    let origins = query.origins(read_value);
    let alias = query
        .callable_values
        .iter()
        .any(|c| c.callee == chosen && origins.contains(&c.origin));
    let constructor_unknown = facts
        .calls
        .iter()
        .filter(|c| {
            source.get(c.span.start as usize..c.span.end as usize) == Some("new Uint8Array(1)")
        })
        .any(|c| {
            partial_operation(
                &native,
                &query,
                run,
                c.span.start as usize,
                c.span.end as usize,
            )
        });
    assert!(
        !alias
            || partial_operation(&native, &query, run, start, start + operation.len())
            || constructor_unknown,
        "failed/converting exotic operation cannot be promoted to a proven ordinary callable store without qualification"
    );
    if kind == "descriptor" {
        let calls: Vec<_> = facts
            .calls
            .iter()
            .filter(|c| {
                source.get(c.span.start as usize..c.span.end as usize)
                    == Some("Object.defineProperty(object,'slot',{value:chosen})")
            })
            .collect();
        assert_eq!(calls.len(), 1);
        let args = calls[0].arguments.slice(&facts.arguments).unwrap();
        assert_eq!(args.len(), 3);
        let span = facts.expressions[args[2].value.0 as usize].span.unwrap();
        assert_eq!(
            &source[span.start as usize..span.end as usize],
            "{value:chosen}"
        );
    } else {
        assert!(
            facts
                .element_writes
                .iter()
                .any(|w| w.value == reference.expression),
            "retain the source attempted index write even when success/conversion is unmodeled"
        );
    }
}
fn namespace_write(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let source = format!(
        "import * as namespace from './{provider}';function replacement(){{}}function run(){{namespace.chosen=replacement;return namespace.chosen;}}"
    );
    let graph = Graph::build(&[
        (
            &provider,
            "export function chosen(){}export function read(){return chosen;}",
        ),
        (&client, &source),
    ]);
    let native = Native::from_graph(graph);
    let run = native.function(&client, "function run");
    let read = native.function(&provider, "function read");
    let original = native.function(&provider, "function chosen");
    let replacement = native.function(&client, "function replacement");
    let query = native.origins(&[]);
    let origins = query.origins(native.expression(read, "chosen"));
    assert!(
        query
            .callable_values
            .iter()
            .any(|c| c.callee == original && origins.contains(&c.origin)),
        "the provider's actual exported cell retains its known callable source"
    );
    let alias = query
        .callable_values
        .iter()
        .any(|c| c.callee == replacement && origins.contains(&c.origin));
    let operation = "namespace.chosen=replacement";
    let start = source.find(operation).unwrap();
    assert!(
        !alias || partial_operation(&native, &query, run, start, start + operation.len()),
        "namespace attempted store is not proof of an exporter-cell update"
    );
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert!(
        facts
            .field_writes
            .iter()
            .any(|w| facts.operand_name(w.member) == Some("chosen")),
        "attempted source store is preserved independently of success"
    );
}

// Contract: [O26](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o26)
#[test]
fn o26_js_has_instance_actual_constructor_receiver_and_operand() {
    has_instance_roles("js");
}

// Contract: [O24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o24)
// Attempted dependencies retained; unsupported mutation/type conversion must stay qualified.
#[test]
fn o24_js_descriptor_store_not_unqualified_callable_success() {
    failed_store("js", "descriptor");
}

// Contract: [O29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o29)
// Attempted dependencies retained; unsupported mutation/type conversion must stay qualified.
#[test]
fn o29_js_string_store_not_unqualified_callable_success() {
    failed_store("js", "string");
}

// Contract: [O29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o29)
// Attempted dependencies retained; unsupported mutation/type conversion must stay qualified.
#[test]
fn o29_js_integer_indexed_store_not_unqualified_callable_success() {
    failed_store("js", "integer_indexed");
}

// Contract: [M16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m16)
#[test]
fn m16_js_namespace_write_cannot_prove_exporter_cell_replacement() {
    namespace_write("js");
}

// Contract: [O26](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o26)
#[test]
fn o26_ts_has_instance_actual_constructor_receiver_and_operand() {
    has_instance_roles("ts");
}

// Contract: [O24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o24)
// Attempted dependencies retained; unsupported mutation/type conversion must stay qualified.
#[test]
fn o24_ts_descriptor_store_not_unqualified_callable_success() {
    failed_store("ts", "descriptor");
}

// Contract: [O29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o29)
// Attempted dependencies retained; unsupported mutation/type conversion must stay qualified.
#[test]
fn o29_ts_string_store_not_unqualified_callable_success() {
    failed_store("ts", "string");
}

// Contract: [O29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o29)
// Attempted dependencies retained; unsupported mutation/type conversion must stay qualified.
#[test]
fn o29_ts_integer_indexed_store_not_unqualified_callable_success() {
    failed_store("ts", "integer_indexed");
}

// Contract: [M16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m16)
#[test]
fn m16_ts_namespace_write_cannot_prove_exporter_cell_replacement() {
    namespace_write("ts");
}

// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_invalid_assignment_region() {
    invalid_region("js", "function broken(){1=chosen();}");
}
#[test]
fn l5_ts_invalid_assignment_region() {
    invalid_region("ts", "function broken(){1=chosen();}");
}
// Contract: [L5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l5)
#[test]
fn l5_js_illegal_nested_export_region() {
    invalid_region("js", "function broken(){export default chosen();}");
}
#[test]
fn l5_ts_illegal_nested_export_region() {
    invalid_region("ts", "function broken(){export default chosen();}");
}

// Contract: [B15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b15)
// Disconnecting an arguments index is a source operation, not a permanent
// universal parameter alias. A conservative unsupported operation may qualify
// a retained alternative, but unrelated procedure uncertainty may not.
fn arguments_disconnect(redefine: bool) {
    let operation = if redefine {
        "Object.defineProperty(arguments,'0',{value:original,writable:false})"
    } else {
        "delete arguments[0]"
    };
    let source = format!(
        "function original(){{}}function replacement(){{}}function run(item){{{operation};item=replacement;return arguments[0];}}function entry(){{return run(original);}}"
    );
    let native = Native::build("cjs", &source);
    let run = native.function("case.cjs", "function run");
    let replacement = native.function("case.cjs", "function replacement");
    let original = native.function("case.cjs", "function original");
    let query = native.origins(&[]);
    let formal = query.origins(native.formal(run, "item"));
    assert!(
        query
            .callable_values
            .iter()
            .any(|c| c.callee == original && formal.contains(&c.origin)),
        "known original actual reaches the analyzed parameter"
    );
    let facts = &native.icfg.function_cfgs[&run].operands;
    let replacement_value = native.expression(run, "replacement");
    assert!(
        facts.local_writes.iter().any(|write| facts
            .operand_name(facts.local_slots[write.slot.0 as usize])
            == Some("item")
            && write.value == Some(replacement_value.expression)),
        "actual later parameter assignment must survive lowering"
    );
    if redefine {
        let calls: Vec<_> = facts
            .calls
            .iter()
            .filter(|call| {
                source.get(call.span.start as usize..call.span.end as usize) == Some(operation)
            })
            .collect();
        assert_eq!(calls.len(), 1, "actual disconnecting descriptor call");
        let arguments = calls[0].arguments.slice(&facts.arguments).unwrap();
        assert_eq!(arguments.len(), 3);
        let descriptor = facts.expressions[arguments[2].value.0 as usize]
            .span
            .unwrap();
        assert_eq!(
            &source[descriptor.start as usize..descriptor.end as usize],
            "{value:original,writable:false}"
        );
    }
    let returned: Vec<_> = facts
        .returns
        .iter()
        .flat_map(|ret| ret.values.slice(&facts.inputs).unwrap())
        .copied()
        .collect();
    assert_eq!(returned.len(), 1);
    let read = rgctl_analysis::call_bindings::ValueRef {
        function: run,
        expression: returned[0],
    };
    let result_origins = query.origins(read);
    let unwanted = query
        .callable_values
        .iter()
        .any(|c| c.callee == replacement && result_origins.contains(&c.origin));
    let start = source.find(operation).unwrap();
    assert!(
        !unwanted || partial_operation(&native, &query, run, start, start + operation.len()),
        "a disconnected argument is not an unqualified alias of later parameter writes"
    );
    if redefine {
        assert!(
            query
                .callable_values
                .iter()
                .any(|c| c.callee == original && result_origins.contains(&c.origin)),
            "explicit descriptor source value remains a possible stored value"
        );
    } else {
        let facts = &native.icfg.function_cfgs[&run].operands;
        let delete = native.expression(run, operation);
        let inputs = facts.expressions[delete.expression.0 as usize]
            .inputs
            .slice(&facts.inputs)
            .unwrap();
        assert!(
            !inputs.is_empty(),
            "actual delete reference operand is retained"
        );
    }
}
// Contract: [B15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b15)
#[test]
fn b15_delete_disconnects_mapped_argument_or_qualifies_unknown() {
    arguments_disconnect(false);
}
#[test]
fn b15_redefine_disconnects_mapped_argument_or_qualifies_unknown() {
    arguments_disconnect(true);
}
