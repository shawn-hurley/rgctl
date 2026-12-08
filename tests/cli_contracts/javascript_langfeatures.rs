//! Exact source-to-final-graph contracts, replacing global count gates.

#[path = "../support/ecmascript_contract_graph.rs"]
mod contract;
use contract::{ContractGraph, fixture};
use rgctl_graph::schema::{EdgeType, NodeType};

// Contract: [B21](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b21)
// Contract: [C1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c1)
// Source-to-final-graph: named arrow identity and exact local Calls; no library callback claim.
#[test]
fn b21_named_arrows_keep_exact_declarations_and_local_calls() {
    let source = fixture("javascript", "fixtures/namedArrows.js");
    let graph = ContractGraph::build(&[("named.js", &source)]);
    graph.functions(
        "named.js",
        &[
            ("declaredAdd", "function declaredAdd"),
            ("arrowAdd", "(a, b) => a + b"),
            ("arrowHelper", "() => 1"),
            ("fetchAll", "async () => 0"),
            ("callArrows", "function callArrows"),
            ("", "(x) => x + 1"),
        ],
    );
    let caller = graph.declaration("named.js", NodeType::Function, "function callArrows");
    let add = graph.declaration("named.js", NodeType::Function, "(a, b) => a + b");
    let helper = graph.declaration("named.js", NodeType::Function, "() => 1");
    graph.edges(caller, EdgeType::Calls, &[add, helper]);
}

// Contract: [L7](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l7)
// Source-to-final-graph: constant-only fixture emits no callable declarations or Calls.
#[test]
fn l7_constant_only_file_has_no_callable_or_call_edges() {
    let source = fixture("javascript", "fixtures/caseC1.js");
    let graph = ContractGraph::build(&[("constants.js", &source)]);
    graph.functions("constants.js", &[]);
    assert!(
        graph
            .edges
            .iter()
            .all(|edge| edge.edge_type != EdgeType::Calls)
    );
}

// Contract: [G1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g1)
// Contract: [C1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c1)
// Source-to-final-graph: exact declaration inventory and beta-to-alpha2 edge; no line-shift claim.
#[test]
fn g1_declarations_have_no_duplicates_and_calls_reach_the_actual_definition() {
    let a = fixture("javascript", "fixtures/caseA.js");
    let a2 = fixture("javascript", "fixtures/caseA2.js");
    let c2 = fixture("javascript", "fixtures/caseC2.js");
    let graph = ContractGraph::build(&[("a.js", &a), ("a2.js", &a2), ("c2.js", &c2)]);
    graph.functions("a.js", &[("alpha", "function alpha(")]);
    graph.functions(
        "a2.js",
        &[("alpha2", "function alpha2("), ("beta", "function beta(")],
    );
    graph.functions("c2.js", &[("gamma", "function gamma(")]);
    let alpha2 = graph.declaration("a2.js", NodeType::Function, "function alpha2(");
    let beta = graph.declaration("a2.js", NodeType::Function, "function beta(");
    graph.edges(beta, EdgeType::Calls, &[alpha2]);
    for (file, marker) in [
        ("a.js", "function alpha("),
        ("a2.js", "function alpha2("),
        ("c2.js", "function gamma("),
    ] {
        graph.edges(
            graph.declaration(file, NodeType::Function, marker),
            EdgeType::Calls,
            &[],
        );
    }
}

// Contract: [B1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b1)
// Contract: [B21](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b21)
// Source-to-final-graph: same-named arrow declarations in two files retain exact local targets.
#[test]
fn b1_same_named_arrows_in_separate_files_do_not_cross_wire_calls() {
    let one = fixture("javascript", "fixtures/caseB_one.js");
    let two = fixture("javascript", "fixtures/caseB_two.js");
    let graph = ContractGraph::build(&[("one.js", &one), ("two.js", &two)]);
    graph.functions(
        "one.js",
        &[
            ("dup", "(n) => n + 1"),
            ("uniqueOne", "(n) => dup(n)"),
            ("dupDecl", "function dupDecl("),
            ("uniqueDecl", "function uniqueDecl("),
        ],
    );
    graph.functions(
        "two.js",
        &[
            ("dup", "(n) => n + 2"),
            ("uniqueTwo", "(n) => dup(n)"),
            ("dupDecl2", "function dupDecl2("),
            ("uniqueDecl2", "function uniqueDecl2("),
        ],
    );
    for (file, value, caller, callee) in [
        ("one.js", "1", "function uniqueDecl(", "function dupDecl("),
        ("two.js", "2", "function uniqueDecl2(", "function dupDecl2("),
    ] {
        let arrow = graph.declaration(file, NodeType::Function, &format!("(n) => n + {value}"));
        let use_arrow = graph.declaration(file, NodeType::Function, "(n) => dup(n)");
        graph.edges(use_arrow, EdgeType::Calls, &[arrow]);
        graph.edges(
            graph.declaration(file, NodeType::Function, caller),
            EdgeType::Calls,
            &[graph.declaration(file, NodeType::Function, callee)],
        );
    }
}

// Contract: [I27](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Contract: [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1)
// Contract: [I2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Source-to-final-graph: literal Array receiver invokes the imported callback, excluding a local decoy.
#[test]
fn i27_array_map_calls_the_actual_imported_callback_declaration() {
    let provider = "export function transform(value) { return value; }";
    let client = "import { transform as selected } from './provider.js'; function transform() {} export function run() { return [1].map(selected); }";
    let graph = ContractGraph::build(&[("provider.js", provider), ("client.js", client)]);
    let run = graph.declaration("client.js", NodeType::Function, "function run(");
    let callback = graph.declaration("provider.js", NodeType::Function, "function transform(");
    let map = graph.builtin("Array.prototype.map");
    graph.edges(run, EdgeType::Calls, &[map]);
    graph.edges(map, EdgeType::Calls, &[callback]);
}

// Contract: [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1)
// Contract: [C3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c3)
// Source-to-final-graph: user-defined map returns without invoking its callable parameter.
#[test]
fn i1_user_defined_map_does_not_acquire_array_callback_semantics() {
    let source = "class Custom { map(callback) { return 0; } } function callback() {} function run() { const object = new Custom(); return object.map(callback); }";
    let graph = ContractGraph::build(&[("custom.js", source)]);
    let run = graph.declaration("custom.js", NodeType::Function, "function run(");
    let map = graph.declaration(
        "custom.js",
        NodeType::Function,
        "map(callback) { return 0; }",
    );
    graph.edges(run, EdgeType::Calls, &[map]);
    graph.edges(map, EdgeType::Calls, &[]);
}

// Contract: [O5](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o5)
// Source-to-final-graph: exact Extends endpoints from the existing ecommerce correctness fixture.
#[test]
fn o5_ecommerce_inheritance_selects_the_actual_base_class() {
    let source = fixture("javascript", "src/correctness.js");
    let graph = ContractGraph::build(&[("correctness.js", &source)]);
    let child = graph.declaration("correctness.js", NodeType::Class, "class V2OrderLedger");
    let base = graph.declaration("correctness.js", NodeType::Class, "class V2BaseLedger");
    graph.edges(child, EdgeType::Extends, &[base]);
    graph.edges(base, EdgeType::Extends, &[]);
}

// Contract: [M1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m1)
// Contract: [M4](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m4)
// Contract: [M2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m2)
// Source-to-final-graph: existing import/reexport fixture resolves a supplied relative provider; external express stays unrelated.
#[test]
fn m4_fixture_reexport_preserves_the_relative_provider_identity() {
    let source = fixture("javascript", "fixtures/imports.js");
    let provider = "export function createOrder() {}";
    let client = "import { createOrder } from './imports.js'; function run() { createOrder(); }";
    let decoy = "export function createOrder() {} export function express() {}";
    let graph = ContractGraph::build(&[
        ("imports.js", &source),
        ("orders.js", provider),
        ("client.js", client),
        ("decoy.js", decoy),
    ]);
    let run = graph.declaration("client.js", NodeType::Function, "function run(");
    let target = graph.declaration("orders.js", NodeType::Function, "function createOrder(");
    graph.edges(run, EdgeType::Calls, &[target]);
}
