# Derived allocation contract for AggregateError.errors

Status: approved by the user, implemented and independently verified. The 26 focused tests in `tests/ecmascript_derived_allocation_correctness.rs` were reviewed and frozen before production changes; all pass. The original proposal below records the approved contract and boundaries.

## Concrete missing behavior

The two frozen I17 stored-value tests require `new AggregateError([chosen]).errors[0]()` to reach `chosen`. ECMAScript 2025 §20.5.7.1.1 creates a fresh array from the consumed errors list. The outer Error, its errors array, and the original iterable must have separate identities. The elements retain their original values; constructing the Error does not invoke a callable element.

Normative reference: [AggregateError constructor](https://262.ecma-international.org/16.0/index.html#sec-aggregate-error-constructor). This is a native value-flow responsibility, not a request to add base graph nodes for internal runtime objects.

## Why the existing source-value path is insufficient

`OriginSeed` is keyed by a real producer `ValueRef` and optional type. `Query::seed` also attaches the new origin to that value. Using the AggregateError result for its inner array would make the outer Error carry the array identity. Using the input iterable would alias a copy with its source. Using a property-read expression would give separate reads separate allocations. Fabricating a `ValueRef` would violate the native operand contract.

Existing field cells store real source `ValueRef`s. The hidden array has no source expression that can serve as an honest field RHS. Identity allocation and storage of that identity therefore need one explicit extension.

## Proposed public contract

Keep `OriginInputs`, `OriginSeed`, `ValueRef`, native operands and the base graph schema unchanged. Add one output-only list to `OriginAnalysis`:

```rust
#[serde(default)]
pub derived_allocations: Vec<DerivedAllocation>;

pub struct DerivedAllocation {
    pub origin: OriginId,
    pub parent: OriginId,
    pub producer: ValueRef,
    pub role: DerivedAllocationRole,
}

pub enum DerivedAllocationRole {
    AggregateErrorErrors,
}
```

Use the existing output types' ordinary derives and visibility conventions. The list explains allocations that have no source-valued RHS; it is not a new source observation input.

Every origin remains a dense index into `seeds`. A derived seed has `type_id: None`; do not invent a graph type to distinguish it. There is exactly one metadata record for each derived OriginId, none for ordinary origins, and exactly one interned origin per `(parent, role)`. Its metadata and recorded producer must agree with that intern key. For a derived entry, the legacy seed's producer identifies the actual API allocation site, not an assertion that evaluating that native value produces the inner array directly. Its matching derived-allocation record is authoritative. Ordinary and provider-supplied seeds retain their existing meaning. Deserializing older results defaults the new list to empty.

The implementation must make this distinction explicit in documentation and all internal consumers that classify an origin using its seed producer. It must not append indistinguishable seeds and silently change their interpretation.

## Private implementation boundary

1. Intern the inner allocation by `(parent OriginId, AggregateErrorErrors)`, recording the actual native API result as producer provenance. Repeated reads of the same outer instance share the inner identity; different parent origins remain separate under the existing merged-origin context policy.
2. Allocate its OriginId through bounded existing solver state without attaching the inner origin to the outer result value.
3. Extend the same `(OriginId, MemoryMember)` field cells to retain an explicitly derived OriginId, alongside the existing native-ValueRef stores. Loads add that origin directly to the real `error.errors` read. Both arrival orders must work.
4. Allow the existing element-copy mechanism to target that origin's Element cell. Keep original source payload ValueRefs and existing transfer/provenance mechanics. Do not create a second heap, parser, call selector or iterable interpreter.
5. Dispatch only from validated canonical AggregateError identity and effective actual arguments. Unsupported iteration, message conversion, cause access and completion paths retain qualification; native-array identity alone does not prove an unmodified iterator protocol.

Use indexed subscriptions, deterministic processing, deduplication and the existing fact/transfer/step limits. Exhaustion must remain explicit. No synthetic source function, native expression or nominal type is permitted.

## Consumer audit before acceptance

Audit `seed`, `fact`, field loads/stores and origin allocation in `value_origins.rs`; capability, array and copy handling in `standard_origins.rs`; deferred-origin handling; bound-invocation fallback; and helpers that label origins solely by producer. A derived array must not acquire the outer Error's callable, constructor, bound-function or deferred-result interpretation.

Check public OriginAnalysis construction/serialization consumers. No native input or CFG/archive layout change is proposed. If a durable origin-result format also needs compatibility changes, identify it explicitly before implementation rather than assuming none exists.

## Test-first sequence

After user approval, add focused tests, have an independent agent review them, freeze them, and only then implement production changes. Existing frozen tests and assertions remain unchanged.

Required witnesses:

- Inner identity differs from both outer Error and input iterable.
- Repeated and aliased errors-property reads share the same inner identity.
- Two constructor sites remain isolated; mixed reads retain the corresponding alternatives without merging the instances.
- Copied elements reach later calls; construction does not invoke payloads.
- Actual arguments from direct calls, construction and supported adapters remain correlated.
- Deferred cell/element fact arrival works in both directions.
- Derived metadata agrees with every reported derived OriginId; ordinary seeds are unchanged; older serialized results default the new list to empty.
- A derived array retains array/Object capability when its real property-read value flows onward.
- Derived origins do not inherit callable, constructor, bound-function or deferred-result classification from their outer producer, including through supported adapters. Test the derived entries directly, not only unchanged ordinary controls.
- Existing limits and ordinary array/field/constructor/deferred controls remain intact.

Tests assert OriginIds and typed derived provenance, not only labels that collapse distinct allocations to a common producer. This proposal does not promise temporal heap snapshots or new completion precision beyond the existing context policy.

## Approval scope

Approval would cover this single output contract and the test-first work above. Production implementation starts only after the new tests are independently reviewed and frozen. It does not authorize a general runtime object model, other derived roles, or further public interfaces.
