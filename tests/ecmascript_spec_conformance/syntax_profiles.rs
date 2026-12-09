//! Explicit TypeScript 5.9.3 syntax profiles. These witnesses cover source
//! expressions and disposal target relationships; transforms/lifecycle are separate.
use super::support::Graph;
fn jsx_source(file: &str) {
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","jsx":"preserve","jsxFactory":"factory","allowJs":true}}"#,
        ),
        (
            file,
            "function chosen(){return 1;}function Component(props){return props;}function factory(){}function run(){return <Component value={chosen()}>factory() chosen()</Component>;}",
        ),
    ]);
    graph.source_calls(
        graph.declaration(file, "function run"),
        &[graph.declaration(file, "function chosen")],
    );
}
// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
// Layer: raw JSX source/base calls under a preserve fixture. Expression calls
// retain ownership; JSX text and component references are not direct source calls.
// Merely writing tsconfig does not certify effective transform-profile plumbing.
#[test]
fn x1_jsx_preserve_source_expression_and_inert_text() {
    jsx_source("case.jsx");
}
// Contract: [X1](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x1)
#[test]
fn x1_tsx_preserve_source_expression_and_inert_text() {
    jsx_source("case.tsx");
}
// Contract: [X4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x4)
// Layer: source/base implicit cleanup target. TypeScript5.9 explicit resource
// management profile; cleanup execution order/error replacement is not inferred
// from this potential call relationship or from the configuration file alone.
#[test]
fn x4_using_retains_acquire_and_source_disposer_targets() {
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","lib":["ES2022","ESNext.Disposable"]}}"#,
        ),
        (
            "case.ts",
            "function acquire(){return {[Symbol.dispose]:function cleanup(){}};}function run(){using resource=acquire();}",
        ),
    ]);
    graph.source_calls(
        graph.declaration("case.ts", "function run"),
        &[
            graph.declaration("case.ts", "function acquire"),
            graph.declaration("case.ts", "function cleanup"),
        ],
    );
}
// Contract: [X4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x4)
// Async disposal selects Symbol.asyncDispose; the sync-name decoy is not chosen.
#[test]
fn x4_await_using_selects_async_disposer() {
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","lib":["ES2022","ESNext.Disposable"]}}"#,
        ),
        (
            "case.ts",
            "function acquire(){return {[Symbol.asyncDispose]:async function cleanup(){},[Symbol.dispose]:function unused(){}};}async function run(){await using resource=acquire();}",
        ),
    ]);
    graph.source_calls(
        graph.declaration("case.ts", "function run"),
        &[
            graph.declaration("case.ts", "function acquire"),
            graph.declaration("case.ts", "function cleanup"),
        ],
    );
}

// Contract: [X4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x4)
// Async-hint fallback chooses the actual synchronous disposer when no async
// method exists. It does not adopt an unrelated same-named source function.
#[test]
fn x4_await_using_falls_back_to_sync_disposer() {
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","lib":["ES2022","ESNext.Disposable"]}}"#,
        ),
        (
            "case.ts",
            "function acquire(){return {[Symbol.dispose]:function cleanup(){}};}function asyncDispose(){}async function run(){await using resource=acquire();}",
        ),
    ]);
    graph.source_calls(
        graph.declaration("case.ts", "function run"),
        &[
            graph.declaration("case.ts", "function acquire"),
            graph.declaration("case.ts", "function cleanup"),
        ],
    );
}
