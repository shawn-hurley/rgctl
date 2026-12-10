# Resource disposal source-proof carrier

Status: independently reviewed and explicitly approved by the user on 2026-12-09. Focused tests must be authored, independently reviewed and frozen before production implementation. No production interface has changed.

## Problem and first supported subset

The frozen X4 CFG tests require source-selected disposal calls, reverse disposal after return-operand evaluation, and await dependencies on actual async-disposer call results. Existing native operands can represent these operations, but the helper/analysis boundary currently exports only explicit getter reads.

First complete the existing SourceFacts well-known symbol table with `dispose` and `asyncDispose`; preserve canonical Symbol, shadowing, mutation and profile rules. Then normalize the anonymous CST `using` token and its await context through one shared declaration-role classifier. This is declaration syntax, not an ordinary assignment or an await of the initializer.

The first supported subset is a resource positively proved to be an Object, with a positively callable source data method selected as its disposer, covering the two frozen TS X4 fixtures. Nonnull primitives do not qualify; neither do class definitions merely because they have source bodies. [CreateDisposableResource and GetDisposeMethod](https://tc39.es/proposal-explicit-resource-management/#sec-createdisposableresource) define the Object and callable premises. Unsupported acquisition getters, unknown methods, async-to-sync fallback, nullish async markers and opaque completion behavior remain explicitly qualified until their own recipes are reviewed. This proposal does not claim complete resource-management semantics.

## Proposed cross-crate interface

Add one member to existing `NativeSourceProjection`:

```rust
pub resource_disposals: Vec<ResourceDisposalSpan>,
```

The new typed DTO describes source proof, not native IDs or graph identities:

```rust
pub struct ResourceDisposalSpan {
    pub registration: (u32, u32),
    pub binding: (u32, u32),
    pub initializer: (u32, u32),
    pub disposer: (u32, u32),
    pub mode: ResourceDisposalMode,
}
pub enum ResourceDisposalMode {
    Sync,
    AsyncDisposeResult,
}
```

Every span names an actual source occurrence: registration syntax, lexical binding, evaluated initializer, or selected function definition. Mode comes from the actual selected disposal protocol. No getter-role field, hidden name, source offset or fabricated UUID encodes semantic identity.

This is a new typed source-to-native input carrier despite living in an internal production bridge. It requires user review; it must not be described as merely private compiler bookkeeping.

## Production path and ownership

SourceFacts owns descriptor, method, initialization and mutation proof. CallSelections consumes the same records to emit possible source Calls at the real resource binding-name span. Each binding span is the unique implicit `CallSiteFact.span` and source Calls attribution for that resource. A registration declaration may contain multiple bindings and is not a unique join key. This lets the existing frozen Native.targets path observe each implicit invocation without colliding with written initializer calls.

ParsedSourceFile caches the owned records once, indexed by actual registration/binding span. Native lowering evaluates the initializer once, creates its real lexical definition, and captures receiver and selected method values. The environment joins the selected definition span to supplied EnvironmentProcedure UUIDs, attaching identity only to the captured method/callee. Lookup is indexed and bounded; no per-call scan of all procedures or source text is needed. Missing, ambiguous or unsupported source proof must use existing native/environment qualification, rather than treating the declaration as fully handled.

The compiler uses existing ExpressionFact, CallSiteFact, LocalWriteFact, LocalUseFact and StatementRef records. Captured values and results may be spanless where no written expression exists. Those are genuine compiler-lowered operations persisted in the CFG, not query-invented ValueRefs, fake literals, or invented source call text.

## Private CFG work

Extend the existing finalizer/unwind authority with private resource actions. Register an action only after successful acquisition. Return expressions execute before exit actions; actions run in reverse registration order. AsyncDisposeResult creates AwaitedValue depending on the actual disposer CallResult. Keep results separate from resource/method identity.

Use cleanup exception continuations: registration failure cleans only earlier resources; a disposer failure still runs remaining resource actions before outer handler/finalizer routing. Do not copy the existing stop-on-abrupt finally loop unchanged. Error-combination payloads and scheduling history are outside this CFG proposal.

## Compatibility and test-first sequence

No FunctionOperands field, OriginInputs field, observation API, graph schema or positional native serialization change is proposed. Reuse existing IR and archive layout. The implementation requires a CFG semantics/cache revision because older CFGs lack cleanup operations. Do not bump positional/archive layout versions merely because this transient DTO expands.

After approval, root authors focused regressions for lexical registration, real receiver/method capture, later property replacement, return order, nested scopes, acquisition failure, remaining disposal after a throw, actual async-result dependency, source attribution and repeated CFG builds. Independent review precedes freeze. Keep both existing X4 tests frozen. Only then implement source changes and run preservation, archive/native and preflight gates.
