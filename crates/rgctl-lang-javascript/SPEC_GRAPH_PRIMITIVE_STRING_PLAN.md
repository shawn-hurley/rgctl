# Primitive string literals: approved native input

Status: user approved this one-field contract and test-first work. The 18 focused tests in `tests/ecmascript_primitive_string_correctness.rs` were independently reviewed and frozen before production implementation. Their pre-implementation Cargo baseline reports only the absent approved field. Source-only implementation and independent verification are complete: all 18 focused tests and the two existing I24 input/receiver tests pass.

## Concrete missing information

The two frozen I24 `custom_exec_input_receiver` tests pass a source String to a custom `exec` implementation selected by `RegExp.prototype.test`. Native capture currently records strings and other literals as `ExpressionKind::Literal`, losing the distinction needed for this transfer.

[RegExp.prototype.test](https://262.ecma-international.org/16.0/index.html#sec-regexp.prototype.test) converts its input with ToString before calling exec. [ToString](https://262.ecma-international.org/16.0/index.html#sec-tostring) preserves an existing String. Forwarding an object input as the same value would be wrong: its generated string is a different value. Query-time source inspection and nominal annotations cannot supply the missing runtime proof.

## One proposed field

Add one sparse native input list to `FunctionOperands`:

```rust
#[serde(default)]
pub primitive_string_literals: Vec<ExpressionId>,
```

Membership proves that this actual expression produces a primitive String literal. Absence means Unknown. The list contains no string contents or additional expression/value identities. Existing expression kinds, IDs, inputs and spans remain unchanged. No base graph nodes, observation view, scalar-value model or API-specific gate are proposed.

Default/manual operands and non-JS/TS producers keep an empty list. Existing struct construction uses `Default`, so no widespread field-initializer edits are expected.

## Producer and validation

Extend the existing native `Lowerer::expression` path in `operand_lowering.rs`. Record only a valid JS/TS runtime `string` node that has already produced its actual Literal expression. This common lowering path serves module, function, constructor, standalone and cached/spanned parsed-file entry points. It needs no separate source projection or AST pass.

Initially exclude templates, interpolated strings, regex literals, boxed Strings and erased type syntax. They remain Unknown rather than receiving guessed String proof.

Canonicalize the list once. `FunctionOperands::valid_references` must require strictly increasing unique IDs, in-range expressions of Literal kind, valid source spans, and JS/TS language. Nonempty foreign-language lists are invalid. These checks validate structural consistency; the frontend owns the source classification.

## Consumer and mixed origins

Use the existing canonical API selection, actual receiver/delegate subscription, bound/effective actuals and callback binding paths for I24. The boolean API result remains separate from the exec result.

For each arriving input origin, inspect its real producer using the native proof list. Only proven String origins may reach exec's input formal unchanged. Aliases therefore work without reclassifying their source text. Missing proof remains qualified and supplies no fabricated converted value.

Reuse existing `standard_fact` subscriptions, bounded deduplication, summary-transfer observation and conditional `fact(to, origin)` propagation. An unconditional input-to-formal edge is prohibited: a later object origin on the same input must not leak through a previously accepted String path. Test both arrival orders and preserve invocation-site provenance.

No change to `AdaptedInvocation`, `BindingSource`, `OriginSeed`, graph schema or result-observation contract is required. Broader ToString result modeling remains separate.

## Persistence

The new field changes positional native CFG serialization. Coordinate CFG semantics 25 to 26 and procedural archive 19 to 20, or the next versions if another approved change lands first. Reject/invalidate old layouts through existing revision checks; `serde(default)` does not make old bincode layouts compatible.

JS/TS extraction semantics and extraction facts-cache format need no bump if their output and layout are unchanged. Rebuild the fact through common native lowering and preserve it through archive reload without reading source during the query.

## Test-first work after approval

The parent will add focused tests, obtain independent review, and freeze them before any production implementation. Source agents must never edit those tests. Existing frozen tests remain unchanged.

The focused scope is:

- JS/TS ordinary, empty and escaped String literal classification, with other literal types and boxed Strings excluded.
- Erased TS type syntax and consistency across native build entry points.
- Actual String aliases and mixed String/object origins, including late arrivals in either order.
- Default/manual Unknown behavior and malformed/foreign-language list rejection.
- Native CFG/archive roundtrip and old-layout rejection.
- Existing frozen I24 end-to-end tests passing without injecting expected callees or fabricated argument values.

Acceptance also preserves every prior passing main/observer case by exact test name, existing native contract tests, relevant shared regressions, frozen-test integrity and required preflight. Any additional frozen correction or wider interface need returns to the user for review.
