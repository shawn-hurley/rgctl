//! Declaration-qualified environment joins complement base ownership and Calls.
//! These fixtures distinguish lexical cells, without demanding closure-instance
//! isolation or temporal store elimination from a merged environment API.
use super::flow_support::Native;
use rgctl_analysis::call_bindings::ValueRef;
use std::collections::BTreeSet;

fn capture_sources(
    native: &Native,
    read: ValueRef,
    owner: uuid::Uuid,
    source: &str,
    declaration: &str,
    expected: &[ValueRef],
) {
    let declaration_start = source.find(declaration).expect("source declaration")
        + declaration.find("held").expect("binding token");
    let links: Vec<_> = native
        .environment
        .transfers
        .iter()
        .filter(|t| t.to == read)
        .collect();
    assert!(
        !links.is_empty(),
        "captured read retains actual environment links"
    );
    for link in &links {
        assert_eq!(
            link.binding.owner, owner,
            "capture identifies its owning procedure"
        );
        assert_eq!(link.binding.declaration.start as usize, declaration_start);
        assert_eq!(
            link.binding.declaration.end as usize,
            declaration_start + "held".len()
        );
    }
    let observed: BTreeSet<_> = links
        .iter()
        .map(|t| (t.from.function, t.from.expression.0))
        .collect();
    let wanted: BTreeSet<_> = expected
        .iter()
        .map(|v| (v.function, v.expression.0))
        .collect();
    assert_eq!(
        observed, wanted,
        "possible stores join by declaration rather than spelling"
    );
}
fn captured_stores(ext: &str) {
    let source = "function owner(){let held={initial:1}; function write(){held={replacement:2};} function read(){return held;} return {write,read};} function peer(){let held={decoy:3};return held;}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let owner = native.function(&file, "function owner");
    let write = native.function(&file, "function write");
    let read = native.function(&file, "function read");
    let peer = native.function(&file, "function peer");
    let initial = native.expression(owner, "{initial:1}");
    let replacement = native.expression(write, "{replacement:2}");
    let decoy = native.expression(peer, "{decoy:3}");
    let reference = native.expression(read, "held");
    capture_sources(
        &native,
        reference,
        owner,
        source,
        "let held={initial:1}",
        &[initial, replacement],
    );
    let origins = native.origins(&[initial, replacement, decoy]);
    Native::assert_origins(&origins, reference, &[initial, replacement]);
}
// Contract: [B10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b10)
// Layer: environments/interprocedural origins. A capture receives the initial
// and writer stores of its own lexical cell; a sibling cell is excluded.
// This possible-store query does not assert execution or after-write precision.
#[test]
fn b10_js_capture_joins_own_cell_stores() {
    captured_stores("js");
}
// Contract: [B10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b10)
// Layer: environment/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn b10_ts_capture_joins_own_cell_stores() {
    captured_stores("ts");
}

fn captured_formal(ext: &str) {
    let source = "function owner(held){function read(){return held;}return read;} function peer(held){return held;}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let owner = native.function(&file, "function owner");
    let read = native.function(&file, "function read");
    let peer = native.function(&file, "function peer");
    let supplied = native.formal(owner, "held");
    let decoy = native.formal(peer, "held");
    let reference = native.expression(read, "held");
    capture_sources(
        &native,
        reference,
        owner,
        source,
        "owner(held)",
        &[supplied],
    );
    let origins = native.origins(&[supplied, decoy]);
    Native::assert_origins(&origins, reference, &[supplied]);
}
// Contract: [B10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b10)
// Contract: [B6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b6)
// Layer: environments/interprocedural origins. The formal's native entry value
// supplies the nested capture, with a same-spelled sibling formal excluded.
#[test]
fn b10_js_capture_preserves_formal_identity() {
    captured_formal("js");
}
// Contract: [B10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b10)
// Layer: environment/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn b10_ts_capture_preserves_formal_identity() {
    captured_formal("ts");
}

fn default_environment(ext: &str) {
    let source = "function owner(){const held={outer:1}; function run(value=held){const held={body:2};return value;}return run();}";
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let owner = native.function(&file, "function owner");
    let run = native.function(&file, "function run");
    let outer = native.expression(owner, "{outer:1}");
    let body = native.expression(run, "{body:2}");
    let reference = native.expression(run, "held");
    capture_sources(
        &native,
        reference,
        owner,
        source,
        "const held={outer:1}",
        &[outer],
    );
    let origins = native.origins(&[outer, body]);
    Native::assert_origins(&origins, reference, &[outer]);
    Native::assert_origins(&origins, native.formal(run, "value"), &[outer]);
}
// Contract: [B14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b14)
// Contract: [F11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f11)
// Layer: environments + call bindings/origins. A missing-actual default reads
// the enclosing cell before body declarations are visible. This complements the
// existing base callable-selection test with native value-transfer evidence.
#[test]
fn b14_js_default_value_uses_parameter_environment() {
    default_environment("js");
}
// Contract: [B14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b14)
// Layer: environment/interprocedural flow; same helper and semantic subset as the paired fixture above.
#[test]
fn b14_ts_default_value_uses_parameter_environment() {
    default_environment("ts");
}
