//! Source module dependencies and native ownership are distinct from module
//! lifecycle, live-cell timing, namespace mutation and async settlement semantics.
use super::{flow_support::Native, host_resolution::expect, support::Graph};
use rgctl_analysis::operands::ExpressionKind;
use rgctl_graph::schema::NodeType;
fn dynamic_import(ext: &str, literal: bool) {
    let client = format!("client.{ext}");
    let provider = format!("provider.{ext}");
    let operand = if literal {
        format!("'./{provider}'")
    } else {
        "specifier".into()
    };
    let source = format!("export function run(specifier){{return import({operand});}}");
    let (_root, graph) = Graph::project(&[
        (&client, &source),
        (&provider, "export function chosen(){}"),
        ("other.js", "export function chosen(){}"),
    ]);
    let provider_name = provider.as_str();
    expect(
        &graph,
        &client,
        if literal {
            std::slice::from_ref(&provider_name)
        } else {
            &[]
        },
    );
    graph.source_calls(graph.declaration(&client, "function run"), &[]);
}
// Contract: [M11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m11)
// Layer: base dependency. Loading a literal module does not call its exports.
#[test]
fn m11_js_literal_dynamic_import_dependency() {
    dynamic_import("mjs", true);
}
// Contract: [M11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m11)
#[test]
fn m11_ts_literal_dynamic_import_dependency() {
    dynamic_import("ts", true);
}
// Contract: [M11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m11)
// Unknown expressions retain uncertainty without a spelling-based source dependency.
#[test]
fn m11_js_nonliteral_dynamic_import_no_guessed_dependency() {
    dynamic_import("mjs", false);
}
// Contract: [M11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m11)
#[test]
fn m11_ts_nonliteral_dynamic_import_no_guessed_dependency() {
    dynamic_import("ts", false);
}
fn top_level_await(ext: &str) {
    let file = format!("case.{ext}");
    let source = "function bootstrap(){return 1;}function deferred(){} await bootstrap();export function run(){deferred();}";
    let native = Native::build(ext, source);
    let path = native.graph.root.join(&file);
    let module = native
        .graph
        .nodes
        .iter()
        .find(|n| n.node_type == NodeType::File && n.file_path.as_deref() == path.to_str())
        .unwrap()
        .id;
    let facts = &native.icfg.function_cfgs[&module].operands;
    assert_eq!(
        facts.calls.len(),
        1,
        "module evaluation excludes exported function body calls"
    );
    let call = &facts.calls[0];
    assert_eq!(
        &source[call.span.start as usize..call.span.end as usize],
        "bootstrap()"
    );
    let awaited = native.expression(module, "await bootstrap()");
    let value = &facts.expressions[awaited.expression.0 as usize];
    assert_eq!(value.kind, ExpressionKind::AwaitedValue);
    assert_eq!(value.inputs.slice(&facts.inputs).unwrap(), &[call.result]);
    let run = native.function(&file, "function run");
    let body = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(body.calls.len(), 1);
    assert_eq!(
        &source[body.calls[0].span.start as usize..body.calls[0].span.end as usize],
        "deferred()"
    );
}
// Contract: [M12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m12)
// Contract: [G4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g4)
// Layer: native module/callable ownership and await operands. Pending module
// evaluation, rejection and execution-once state remain separate obligations.
#[test]
fn m12_js_top_level_await_module_ownership() {
    top_level_await("js");
}
// Contract: [M12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m12)
#[test]
fn m12_ts_top_level_await_module_ownership() {
    top_level_await("ts");
}
fn namespace_receiver(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let source =
        format!("import * as api from './{provider}';function run(){{return api.chosen();}}");
    let native = Native::from_graph(Graph::build(&[
        (&provider, "export function chosen(){}"),
        (&client, &source),
    ]));
    let run = native.function(&client, "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let receiver = facts.calls[0]
        .receiver
        .expect("namespace member reference supplies a receiver");
    let span = facts.expressions[receiver.0 as usize].span.unwrap();
    assert_eq!(&source[span.start as usize..span.end as usize], "api");
    native.graph.source_calls(
        native.graph.declaration(&client, "function run"),
        &[native.graph.declaration(&provider, "function chosen")],
    );
}
// Contract: [M16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m16)
// Contract: [I70](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i70)
// Layer: base binding + native receiver. This does not certify namespace write
// failure or temporal initialization state.
#[test]
fn m16_js_namespace_member_receiver() {
    namespace_receiver("js");
}
// Contract: [M16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m16)
// Contract: [I70](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i70)
#[test]
fn m16_ts_namespace_member_receiver() {
    namespace_receiver("ts");
}
fn import_meta(ext: &str) {
    let source = "function resolve(value){return value;}function run(){return import.meta.resolve('./provider.js');}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(facts.calls.len(), 1);
    let receiver = facts.calls[0]
        .receiver
        .expect("import.meta is the method receiver");
    let value = &facts.expressions[receiver.0 as usize];
    let span = value.span.unwrap();
    assert_eq!(
        &source[span.start as usize..span.end as usize],
        "import.meta"
    );
    assert!(
        !matches!(value.kind, ExpressionKind::Name(_)),
        "meta-property is not an ordinary local binding"
    );
    native.graph.source_calls(
        native
            .graph
            .declaration(&format!("case.{ext}"), "function run"),
        &[],
    );
}
// Contract: [M15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m15)
// Layer: native meta-property/receiver and base decoy exclusion. Node's resolve
// is host-supplied; a local function named resolve is not that implementation.
#[test]
fn m15_js_import_meta_receiver_not_local_binding() {
    import_meta("js");
}
// Contract: [M15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m15)
#[test]
fn m15_ts_import_meta_receiver_not_local_binding() {
    import_meta("ts");
}
