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
    let source = fixture("typescript", "fixtures/namedArrows.ts");
    let graph = ContractGraph::build(&[("named.ts", &source)]);
    graph.functions(
        "named.ts",
        &[
            ("declaredAdd", "function declaredAdd"),
            ("arrowAdd", "(a: number, b: number): number => a + b"),
            ("arrowHelper", "(): number => 1"),
            ("fetchAll", "async (): Promise<number> => 0"),
            ("callArrows", "function callArrows"),
            ("", "(x) => x + 1"),
        ],
    );
    let caller = graph.declaration("named.ts", NodeType::Function, "function callArrows");
    let add = graph.declaration(
        "named.ts",
        NodeType::Function,
        "(a: number, b: number): number => a + b",
    );
    let helper = graph.declaration("named.ts", NodeType::Function, "(): number => 1");
    graph.edges(caller, EdgeType::Calls, &[add, helper]);
}

// Contract: [L7](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l7)
// Source-to-final-graph: constant-only fixture emits no callable declarations or Calls.
#[test]
fn l7_constant_only_file_has_no_callable_or_call_edges() {
    let source = fixture("typescript", "fixtures/caseC1.ts");
    let graph = ContractGraph::build(&[("constants.ts", &source)]);
    graph.functions("constants.ts", &[]);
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
    let a = fixture("typescript", "fixtures/caseA.ts");
    let a2 = fixture("typescript", "fixtures/caseA2.ts");
    let c2 = fixture("typescript", "fixtures/caseC2.ts");
    let graph = ContractGraph::build(&[("a.ts", &a), ("a2.ts", &a2), ("c2.ts", &c2)]);
    graph.functions("a.ts", &[("alpha", "function alpha(")]);
    graph.functions(
        "a2.ts",
        &[("alpha2", "function alpha2("), ("beta", "function beta(")],
    );
    graph.functions("c2.ts", &[("gamma", "function gamma(")]);
    let alpha2 = graph.declaration("a2.ts", NodeType::Function, "function alpha2(");
    let beta = graph.declaration("a2.ts", NodeType::Function, "function beta(");
    graph.edges(beta, EdgeType::Calls, &[alpha2]);
    for (file, marker) in [
        ("a.ts", "function alpha("),
        ("a2.ts", "function alpha2("),
        ("c2.ts", "function gamma("),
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
    let one = fixture("typescript", "fixtures/caseB_one.ts");
    let two = fixture("typescript", "fixtures/caseB_two.ts");
    let graph = ContractGraph::build(&[("one.ts", &one), ("two.ts", &two)]);
    graph.functions(
        "one.ts",
        &[
            ("dup", "(n: number): number => n + 1"),
            ("uniqueOne", "(n: number): number => dup(n)"),
            ("dupDecl", "function dupDecl("),
            ("uniqueDecl", "function uniqueDecl("),
        ],
    );
    graph.functions(
        "two.ts",
        &[
            ("dup", "(n: number): number => n + 2"),
            ("uniqueTwo", "(n: number): number => dup(n)"),
            ("dupDecl2", "function dupDecl2("),
            ("uniqueDecl2", "function uniqueDecl2("),
        ],
    );
    for (file, value, caller, callee) in [
        ("one.ts", "1", "function uniqueDecl(", "function dupDecl("),
        ("two.ts", "2", "function uniqueDecl2(", "function dupDecl2("),
    ] {
        let arrow = graph.declaration(
            file,
            NodeType::Function,
            &format!("(n: number): number => n + {value}"),
        );
        let use_arrow =
            graph.declaration(file, NodeType::Function, "(n: number): number => dup(n)");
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
    let provider = "export function transform(value: number) { return value; }";
    let client = "import { transform as selected } from './provider.ts'; function transform() {} export function run() { return [1].map(selected); }";
    let graph = ContractGraph::build(&[("provider.ts", provider), ("client.ts", client)]);
    let run = graph.declaration("client.ts", NodeType::Function, "function run(");
    let callback = graph.declaration("provider.ts", NodeType::Function, "function transform(");
    let map = graph.builtin("Array.prototype.map");
    graph.edges(run, EdgeType::Calls, &[map]);
    graph.edges(map, EdgeType::Calls, &[callback]);
}

// Contract: [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1)
// Contract: [C3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c3)
// Source-to-final-graph: user-defined map returns without invoking its callable parameter.
#[test]
fn i1_user_defined_map_does_not_acquire_array_callback_semantics() {
    let source = "class Custom { map(callback: () => void) { return 0; } } function callback() {} function run() { const object = new Custom(); return object.map(callback); }";
    let graph = ContractGraph::build(&[("custom.ts", source)]);
    let run = graph.declaration("custom.ts", NodeType::Function, "function run(");
    let map = graph.declaration(
        "custom.ts",
        NodeType::Function,
        "map(callback: () => void) { return 0; }",
    );
    graph.edges(run, EdgeType::Calls, &[map]);
    graph.edges(map, EdgeType::Calls, &[]);
}

// Contract: [TS5](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts5)
// Source-to-final-graph: exact interface inheritance and Implements endpoints, distinct from runtime invocation.
#[test]
fn ts5_interface_heritage_and_implementation_keep_exact_endpoints() {
    let source = fixture("typescript", "fixtures/heritage.ts");
    let graph = ContractGraph::build(&[("heritage.ts", &source)]);
    let root = graph.declaration("heritage.ts", NodeType::Interface, "interface IService");
    let derived = graph.declaration(
        "heritage.ts",
        NodeType::Interface,
        "interface IOrderService",
    );
    let implementation =
        graph.declaration("heritage.ts", NodeType::Class, "class OrderServiceImpl");
    graph.edges(derived, EdgeType::Extends, &[root]);
    graph.edges(implementation, EdgeType::Implements, &[derived]);
    graph.edges(implementation, EdgeType::Extends, &[]);
}

// Contract: [TS1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts1)
// Contract: [M1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m1)
// Source-to-final-graph: type-import fixture calls only its actual runtime import provider.
#[test]
fn ts1_type_imports_do_not_add_runtime_calls_beside_the_value_import() {
    let source = fixture("typescript", "fixtures/typeImports.ts");
    let time = fixture("typescript", "src/utils/time.ts");
    let model = fixture("typescript", "src/coolstore/models/catalogProduct.ts");
    let graph = ContractGraph::build(&[
        ("fixtures/typeImports.ts", &source),
        ("src/utils/time.ts", &time),
        ("src/coolstore/models/catalogProduct.ts", &model),
    ]);
    let caller = graph.declaration(
        "fixtures/typeImports.ts",
        NodeType::Function,
        "function useTypes(",
    );
    let target = graph.declaration("src/utils/time.ts", NodeType::Function, "function nowIso(");
    graph.edges(caller, EdgeType::Calls, &[target]);
}

// Contract: [O5](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o5)
// Contract: [TS5](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts5)
// Source-to-final-graph: exact concrete class Extends/Implements endpoints from the ecommerce fixture.
#[test]
fn o5_concrete_heritage_does_not_merge_interfaces_with_base_classes() {
    let source = fixture("typescript", "src/correctness.ts");
    let graph = ContractGraph::build(&[("correctness.ts", &source)]);
    let child = graph.declaration("correctness.ts", NodeType::Class, "class V2OrderLedger");
    let base = graph.declaration("correctness.ts", NodeType::Class, "class V2BaseLedger");
    let policy = graph.declaration(
        "correctness.ts",
        NodeType::Interface,
        "interface V2AuditPolicy",
    );
    graph.edges(child, EdgeType::Extends, &[base]);
    graph.edges(child, EdgeType::Implements, &[policy]);
    graph.edges(base, EdgeType::Extends, &[]);
}

// Contract: [X3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x3)
// Contract: [G3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g3)
// Source-to-final-graph: exact legacy decorator annotation endpoints; application/replacement execution is separate.
#[test]
fn x3_fixture_decorator_annotations_select_the_written_class_and_method() {
    let source = fixture("typescript", "fixtures/decorators.ts");
    let graph = ContractGraph::build(&[("decorators.ts", &source)]);
    let class = graph.declaration(
        "decorators.ts",
        NodeType::Class,
        "class OrdersControllerFixture",
    );
    let method = graph.declaration("decorators.ts", NodeType::Function, "list(): string");
    let controller = graph.declaration("decorators.ts", NodeType::Function, "function Controller(");
    let get = graph.declaration("decorators.ts", NodeType::Function, "function Get(");
    graph.edges(class, EdgeType::AnnotatedWith, &[controller]);
    graph.edges(method, EdgeType::AnnotatedWith, &[get]);
}
