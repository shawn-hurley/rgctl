# Builtin function values: proposed input contract

Status: user approved the contract and test-first work. The 34 focused tests passed independent review and are frozen in `.rgctl/source-fixes/native-input-contracts-freeze.json`. Source-only implementation may now begin; implementation agents must not change tests.

## Concrete failure

`Array.prototype.pop.call([chosen])` loses the identity of `Array.prototype.pop` as a value. The direct `pop` summary works. The existing invocation adapter cannot activate without a callable value at its actual receiver operand.

Inferring that value from graph reachability would lose context. Loaded graph edges retain caller/API endpoints, whereas the conformance helper rebuilds a graph from source relations for each call site. Two wrappers in one caller must keep their own target values. Adding a direct underlying call with the wrapper's unadapted arguments would be incorrect.

## Minimal proposed contract

Add one sparse native input list, using existing expression and builtin identities:

```rust
pub struct StandardCallableValueFact {
    pub expression: ExpressionId,
    pub callable: StandardCallable,
}

// In FunctionOperands:
#[serde(default)]
pub standard_callable_values: Vec<StandardCallableValueFact>,
```

A record means that source proof identifies the value of this exact runtime expression as that canonical builtin function. Erased TypeScript annotations, type queries, type arguments and declarations must not generate value/reference facts. It does not mean the expression invokes the function. Absence means no proven builtin identity, never noncallability. Non-JS/TS, unsupported and manually constructed records default to an empty list. Validate expression references, reject conflicting duplicates, and retain deterministic ordering and existing capture/query limits.

Also add `StandardCallRole::Reference`. It materializes a source-proven builtin function and a `Uses` relation from its actual source owner. It must not add a `Calls` or `Instantiates` edge. This reuses the existing canonical registration path instead of creating every builtin node unconditionally.

No changes to graph/snapshot schemas, `InvocationTarget`, `CallableValue`, value-transfer observation outputs, runtime value kinds, jobs, heaps or execution models are proposed. The new native input and enum variant require approval even though no public result view is added.

## Producer and consumers

1. Keep builtin identity proof in shared `SourceFacts`. Export a small owned projection of source expression spans and `StandardCallable`; do not expose borrowed CST nodes or introduce another classifier. Symbol-free projection is feasible: source aliases, visibility, mutation and descriptor proofs do not require the legacy symbol-to-owner rendering map.
2. Native capture initializes that projection lazily once per `ParsedSourceFile`, using its selected semantics and existing visibility construction. The cached parsed file is already reused across procedures. No new `LanguageSemantics` callback is required. Map spans to each procedure/module's existing expression IDs in a single pass. Audit every build entry point and invalidate the private projection if semantics change; do not rebuild `SourceFacts` per function or expression within the cached parsed-file path. Standalone free builders have no persistent source-unit owner: they may build one ephemeral projection for each invocation, or explicitly leave unsupported facts unknown. Production callers building multiple procedures must use the cached `ParsedSourceFile` path.
3. Extraction reuses the `SourceFacts` already owned by `CallSelections` to emit reference facts. It must not invoke the standalone projection again. Reference-only builtins receive canonical nodes with their existing IDs and classifications.
4. Origin analysis loads the native facts into existing callable candidates at function-qualified expression IDs. Resolve the canonical API ID only through the validated `CallGraph` builtin identity projection. Missing/mismatched graph identity remains uncertain. Reuse a fixed canonical lookup rather than scanning the graph or parsing names/profiles for every value.
5. Existing call/apply/bind/Reflect adaptation consumes those actual operand values and derives receiver/argument bindings. Do not infer a value from a shared API callback union, caller reachability, or a pair of APIs guessed to belong together.

The initial acceptance scope is builtin values used by invocation adapters. General builtin-valued callback topology and builtin result summaries remain separate consumer tasks; this contract does not claim their complete implementation.

## Compatibility

The native list changes positional serialized CFG layout. From the current accepted versions, increment CFG semantics 22 to 23 and procedural archive 18 to 19, or the next coordinated versions if another approved layout change lands first. `serde(default)` alone does not make old bincode layouts compatible.

The new reference-role variant changes extraction facts: increment facts format 33 to 34 and JS/TS extraction semantics from their versions at implementation time. Base graph and snapshot schemas remain unchanged. Coordinate these increments with the separately pending `source_constructible` proposal rather than implementing either implicitly.

## Test-first acceptance

After approval, the parent adds focused tests, obtains independent review, and freezes them before a source agent implements the contract. Implementation agents must not edit tests.

Required checks cover:

- Native facts for direct and aliased canonical builtin values; source shadowing, source overrides, prototype mutation, erased type-only syntax and unsupported values must not receive forged builtin identities.
- A reference-only API has its canonical node and `Uses` evidence, without a fake invocation.
- Accessor reads preserve the returned value identity: `Array[Symbol.species]` may identify the Array constructor, while `map.size`, `Array.length` and scalar buffer getters must not become callable values. The current callable catalog already excludes accessor operations; no additional catalog-kind field is proposed.
- Direct, `.call`, `.apply`, bound and Reflect adapter paths use actual target expressions and argument roles. Two different wrappers in one caller, nested/self-adapters and callback decoys preserve site correlation.
- At least one end-to-end check uses the production parsed-file/loaded-graph path without the conformance helper's per-site graph reconstruction. Do not inject expected underlying API targets into the resolver or seed them manually.
- Multiple procedures built through one cached parsed file retain consistent facts without rebuilding the source projection; standalone builder behavior is explicit. Cold archive/reload preserves the typed values; old layout rejection, invalid expression references and conflicting duplicates are checked. Other languages and default/manual operands retain empty facts.
- All existing passing JS/TS and shared regression cases remain preserved by exact test name.

The four existing additional pop/shift adapter review controls should then pass. Existing frozen tests remain unchanged unless a separate correction receives explicit approval.
