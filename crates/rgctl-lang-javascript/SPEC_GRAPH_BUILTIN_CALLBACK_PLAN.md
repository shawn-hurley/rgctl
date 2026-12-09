# Typed builtin callback endpoint proposal

Status: approved on 2026-12-09. The 21 focused tests were independently reviewed and frozen before source implementation. The implemented contract passes all 21 focused tests, class receiver controls, regression checks and required preflight. The main suite gains the two I16 hook cases with every previous passing case preserved.

## Concrete gap

The frozen I16 source-hook cases for `Error.prototype.toString.call(error)` require a path to the actual Error API and its source-visible getter/conversion hooks. The existing fact can identify `Function.prototype.call`, but its Callback role resolves an ordinary source target. It cannot identify both a wrapper API and a builtin target without QName/profile interpretation.

Normalizing a direct caller-to-Error invocation would also expose the written wrapper's raw receiver and arguments to native binding. Keep the adapter invocation and its existing effective-argument machinery.

## Single extraction contract extension

Add one variant to the existing public enum:

```rust
StandardCallRole::BuiltinCallback { target: StandardCallable }
```

The existing `StandardCall.callable` remains the wrapper API. No new fields are added to `StandardCall`, native operands or query results.

For a proven borrowed intrinsic, preserve the written invocation fact and add the typed callback endpoint:

```text
run --Calls--> Function.prototype.call --Calls--> Error.prototype.toString
```

The underlying API's existing source-callback facts report the proven getter/conversion targets. Both APIs use their canonical identities and existing node kinds/edge types. Materialize only APIs supported by actual facts, not the complete catalog.

This is an extraction fact-layout extension. Bump the extraction facts format and JS/TS semantic versions when implemented. No native CFG or procedural archive layout change is proposed.

## Ownership and boundaries

- `CallSelections` remains the sole source call selector. Accept an intrinsic callback only from the shared `SourceFacts` callable proof; do not add another alias/mutation/target index.
- Existing ECMAScript operand-role helpers describe the actual Function.call receiver and argument offset, including existing parenthesis/comment handling and spread uncertainty.
- Extraction registers both enum endpoints before endpoint resolution and materializes their Calls edge from those typed IDs. It must not resolve the target through a display name or reserved profile string.
- Native binding continues through the written adapter, actual operand values and existing adapted invocations. It must not bind the wrapper's raw actuals directly to the underlying API.
- An API-to-API edge is shared may-call topology, not evidence that every caller of that API invokes every target. Preserve API-site provenance on the source fact; native query selection must use actual function values and arguments.

Initial implementation scope is Function.call with a proven underlying intrinsic and the two frozen Error.toString hook cases. Other adapters and builtin callback families can use the same role only when their existing source proof and operand-role contracts establish the target and actuals; they are not required by this initial implementation.

## Error.toString source effects

Reuse the common descriptor, getter-return and primitive conversion authority on the effective `error` receiver. Read and convert `name`, then `message`, respecting defaults and known abrupt prerequisites. Empty values do not skip either property read. Known nonobject receivers fail before these reads. Undefined name/message select their specified defaults.

A returned Symbol is valid for ToPrimitive/ToPropertyKey but fails the actual ToString operation here. Unknown completion remains qualified; it does not prove successful conversion or absence of later effects. Do not unwrap bound, async or generator returns beyond existing proof support.

## Test-first approval scope

After approval, add focused tests, obtain independent review, freeze, and then implement source only. Existing frozen tests remain unchanged.

Required tests cover:

- The fact retains both canonical API identities and the actual wrapper site.
- Cold extraction materializes both APIs and the adapter path.
- Source functions and classification lookalikes cannot substitute for the typed builtin target.
- Presentation changes preserve identity; ordinary source Callback facts retain their current behavior.
- Native callback receiver/arguments remain the adapted actuals, with two sites checked for isolation.
- Facts-cache persistence retains the new role and rejects the previous format.
- Parenthesized calls, comments, spread uncertainty, shadowed/overridden adapters and unsupported targets.
- Error name/message getters and conversion targets, defaults/empty values, known throws and Symbol failure.

No additional callback role, public field, source-value model, base graph schema or runtime interpreter is included. The cold-load scope does not add incremental contribution/retraction ownership.
