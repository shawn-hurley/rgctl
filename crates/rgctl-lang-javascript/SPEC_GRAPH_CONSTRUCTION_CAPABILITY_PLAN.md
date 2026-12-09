# Proposed source construction capability fact

Status: user approved the contract and test-first work. The 34 focused tests passed independent review and are frozen in `.rgctl/source-fixes/native-input-contracts-freeze.json`. Source-only implementation may now begin; implementation agents must not change tests.

Two frozen I35 cases use `Array.from.call(Maker, [])`, where an ordinary source constructor explicitly returns `{owned: chosen}`. The source frontend already distinguishes callable values from values with `[[Construct]]`, but that distinction is lost before native analysis. A function UUID, receiver formal, generator flag or `new.target` use does not prove constructibility: arrows, methods and async functions can be callable without being constructors.

## One additional native source fact

Add exactly one field to [FunctionOperands](../rgctl-analysis/src/operands.rs):

```rust
#[serde(default)]
pub source_constructible: Option<bool>,
```

| Value | Meaning |
| --- | --- |
| `Some(true)` | The recognized JS/TS source declaration has construction capability: ordinary nonasync nongenerator functions, and actual class-constructor CFGs. |
| `Some(false)` | The recognized declaration lacks construction capability: arrows, async/generator functions, ordinary methods and accessors. A static method named `constructor` remains a method. |
| `None` | Capability is unavailable: default/manual facts, module bodies, unsupported declaration/profile, malformed header or unavailable constructor body/identity. Other languages retain unknown for this ECMAScript fact. |

This is a declaration capability given an established source callable value. It does not establish that the function was reached, that construction completes normally, or that its body has complete analysis coverage. A known header capability must not be discarded solely because unrelated body operations are unsupported; those operations retain their existing diagnostics. Malformed/unrecognized declaration evidence remains unknown.

## Producer and consumer

During the existing native declaration-lowering pass, reuse the classifier behind `source_function`/`CallableProof::Source.constructible` in [shared SourceFacts](../rgctl-plugin-helpers/src/ecmascript_builtin_calls.rs). Expose only the small pure cross-crate classifier needed for that reuse; do not add another AST index or independent function-kind interpreter. For an actual class-constructor CFG, reuse the existing contextual constructor helper and classify its owning class. Populate the field once per procedure.

The factory summary consumes the actual adapted receiver and its existing canonical source-function value. `Some(true)` permits the existing construction binder to invoke that source constructor. `Some(false)` selects the intrinsic fallback Array behavior. `None` preserves uncertainty and cannot establish a custom construction. Bound function handling reuses the underlying callee and existing argument-prefix state; it gains no second capability field.

Reuse [adapted invocation state](../rgctl-analysis/src/invocation_origins.rs) and [call bindings](../rgctl-analysis/src/call_bindings.rs) to carry the real constructor arguments, receiver and explicit object return. An implicit construction must use the effective construction convention already represented by adapted calls; a written `.call(...)` span alone must not decide `new.target` semantics. Unsupported construction behavior stays qualified.

Intrinsic constructor knowledge remains with canonical intrinsic metadata. This field does not classify every builtin, infer capability from display names, or replace resolver-supplied class constructor candidates.

## Storage and scope

`FunctionOperands` is serialized inside CFG records. Its positional binary layout changes, so update both CFG semantics 22 to 23 and procedural archive 18 to 19 (or the next coordinated versions). Reject/rebuild incompatible records; a serde default does not make old bincode safe. Check the existing archive revision tests and all struct literals before implementation; any necessary frozen-test edit still requires separate approval.

There is no change to base graph nodes, graph snapshot format, `CallableValue`, `CallableCandidate`, or the transfer observation interface. No runtime construction/state engine or new value model is proposed.

## Test-first implementation gate

After user approval, the parent adds focused source-kind/unknown/default and native archive roundtrip regressions, obtains independent review, and freezes those tests before source implementation. Existing frozen fixtures and assertions remain unchanged. The source agent then implements only the approved producer, field, consumer and version changes.

Acceptance includes the two existing custom-constructor I35 cases, ordinary/arrow/method distinctions, bound capability preservation where already represented, native archive compatibility checks, all previously passing main/observer tests and required preflight. The ordinary factory storage/mapper cases can proceed independently while this proposal is under review.
