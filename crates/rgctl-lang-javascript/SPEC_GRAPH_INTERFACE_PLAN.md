# JavaScript/TypeScript correctness: minimal change plan

**Minimal plan. The single read-only observation contract below was approved by the user on 2026-12-07. The earlier general semantic-interface proposal is superseded. No production interface changes have been made.**

The target is the source graph behavior in [SPEC_GRAPH_CONTRACT.md](SPEC_GRAPH_CONTRACT.md): declaration identity, potential calls/uses, value dependencies, and CFG/PDG control/data flow. Every specification row and chapter remains accounted for. Completeness of that accounting does not require reproducing runtime mechanisms.

## Reuse the existing interfaces

| Required observation | Existing home |
| --- | --- |
| Declarations, ownership, imports, potential calls and standard API identity | Typed symbols/relations, `GraphBuilder`, `StandardCallable` and `StandardCall` |
| Invocation, receiver and argument roles; returns, yields and stores | `CallSiteFact`, `ArgumentFact`, `FunctionOperands` |
| Branching, loops, short-circuiting, finalizers and source execution ownership | Native CFG |
| Reaching definitions and control/data dependencies | PDG and local value flow |
| Actual/formal/receiver/result relationships | `CallBindings`, `ValueTransfer`, `BindingSource` and `ReceiverSupply` |
| Captures and imported binding/store dependencies | `EnvironmentFacts`, `EnvironmentTransfer`, `EnvironmentCallable` |
| Conservative value origins and discovered callable targets | Existing `OriginAnalysis` and its documented merged policy |
| Unsupported, unresolved or bounded behavior | Existing extraction/operand/binding/environment/origin diagnostics |
| Reopen and cold/incremental agreement | Existing snapshots, procedural archive and incremental tests |

Missing or wrong facts here are usually implementation gaps in an existing representation. They do not automatically justify a new interface. An empty result cannot prove absence when capture/resolution is incomplete.

## Start with Array.map

```javascript
function transform(value) { return normalize(value); }
function run(items) { return items.map(transform); }
```

With a proven intrinsic receiver, keep `run → Array.prototype.map → transform → normalize`. The callback is its actual source declaration. Preserve each originating site and use existing procedural transfers for callback inputs/results at the selected analysis precision. A shared API node's callback union does not establish a precise per-site answer.

The current catalog already has `EcmaArrayMap`; current standard-call facts already distinguish invocation and callback roles. Start by tracing these facts through extraction, binding/value analysis and archive/update paths. Do not replace them with a new semantic-query framework.

A concrete draft regression now demonstrates that nested-call attribution can reuse existing full invocation spans and callback-reference locations. The test adapter previously selected by start byte alone; correcting that selection makes the initial six controls pass without adding a `StandardCall` field. Longer callback references and chained map receiver provenance still expose production gaps, not proof of a missing interface.

One narrowly bounded extension group remains a candidate:

| Candidate | Concrete reason | Gate before adding it |
| --- | --- | --- |
| Additional API identities and small library transfer rules | A known library implementation can call source callbacks or return/store source values even when its source is absent. The current explicit standard catalog contains only Array.map. | A member-specific test must identify the missing call/value fact. Extend the existing catalog and analysis using typed transfers/implicit values; add a field or transfer variant only when existing facts cannot express that case. |

The rules must preserve container versus element versus callback-return identity, including source-defined overrides and imported callbacks. Built-ins need no fabricated source body. A summary adapter can produce ordinary analysis transfers directly; `CallBindings` must not be given fake source invocations or expected callees just to make a test pass.

This is a candidate, not approval for a catalog rewrite or new public API. Precise callback argument/result behavior remains required where represented; unsupported parts remain visible instead of acquiring fabricated answers.

## Changes removed from the proposal

The plan no longer includes a general profile framework, semantic-value arena, evaluation-event graph, semantic-query API, completion interpreter, module/promise state machine, realm/agent model, garbage-collection model or shared-memory outcome solver.

Their relevant source effects still belong in the existing graph/CFG/PDG: callback references/possible invocations, actual arguments/results, getter/setter/coercion/iterator hooks, source control paths and qualified unknowns. For example, an Atomics call retains operand/conversion dependencies; its concrete scheduling outcome is not a graph requirement. FinalizationRegistry registration retains callback/held-value uses without claiming immediate cleanup or a collection history.

## Test-first sequence

1. Review the corrected contract scope and this smaller plan. The per-row audit is tracked separately; no coverage-status columns were added to the contract.
2. Reclassify the existing draft tests against that scope and the precision their API promises. Preserve frozen fixtures/assertions. Keep specific missing call/data/control facts open; do not equate row membership or failure counts with coverage or independent bugs.
3. Continue member/rule tests with existing interfaces, including source discovery, negative controls and relevant persistence/update cases. Any proposed extension needs the concrete failing test described above.
4. Have the dedicated reviewer audit the completed suite, correct drafts, then freeze fixtures/assertions and implement production fixes. No interface-scaffolding exception to that sequence is proposed.

A genuine inability to express a particular required graph fact will be brought back as one concrete case and its smallest change. It will not become a prerequisite to build a general runtime model.

## One concrete remaining observation: implicit callback arguments

A source-only `map` callback has an index formal, but the numeric index has no source expression to label. `OriginAnalysis::transfers` retains only expression-to-expression origins, while `OriginDiagnostic::ImplicitValue` omits the destination formal. Consequently neither an empty origin set nor that diagnostic can prove that the index is supplied to the correct callback position. The same limit applies to generated match/key/offset inputs.

Proposed read-only result view, using the existing `InvocationTarget` and `ValueTransfer` types:

```rust
pub struct InvocationValueTransfer {
    pub target: InvocationTarget, // originating API site and selected callback
    pub transfer: ValueTransfer,  // existing from/to/kind, including Implicit values
}
// On OriginAnalysis:
pub invocation_transfers: Vec<InvocationValueTransfer>,
```

The view records actual analyzed bindings and library summaries; tests cannot populate it with expected answers. For an implicit callback, `target.call` is the real originating API call site and `target.callee` is the resolved callback binding. This does not change the written call's direct callee: observations are not fed back into ordinary `CallBindings` or direct-callee target sets. Emit records only from actual callback evidence, retain existing partial/implicit diagnostics, and deduplicate deterministically under the existing transfer limits. A map-index test checks an `Implicit(Unknown)` transfer to the actual index formal, alongside existing positive source-element/array/receiver transfers. This certifies the supplied role and preserves value uncertainty; it does not assert a concrete number. Existing implicit `Undefined` can similarly express an absent extra argument. Summaries must not pass a fabricated expanded invocation through the ordinary source-call binder.

This is one observation view, with no new value kinds, runtime objects, persistence schema, or general semantic-query layer. The user approved this single interface contract on 2026-12-07. Its test contract lives in `tests/ecmascript_implicit_transfer_contract.rs`; the missing observer is an expected compile-time failure until production implementation after full test review/freeze. No pre-freeze production scaffolding is proposed.
