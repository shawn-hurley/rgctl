# Responsibilities for JavaScript specification coverage

The requirements in [SPEC_GRAPH_CONTRACT.md](SPEC_GRAPH_CONTRACT.md) describe observable behavior across the base graph and procedural analyses. A row can require evidence from several layers. It does not require every fact to become a base graph node or edge.

| Layer | Responsibility | Suitable test evidence |
| --- | --- | --- |
| Base graph | Source declaration identity, lexical ownership, imports/dependencies, inheritance, and supported potential call relationships, including standard API and callback relationships. | Typed nodes/edges, exact source identities, and call-site provenance where required. |
| CFG and native operands | Execution paths and order, branching, short-circuiting, loops, abrupt completion, and operands at actual invocation sites. | Native blocks/edges, reachable paths, completion kinds, and source-anchored operands. |
| PDG | Data and control dependencies within procedures, including which definitions reach uses and which predicates control operations. | Native reaching-definition and control-dependency records. |
| Interprocedural analysis | Actual/formal/receiver/result transfers, captures and environment cells, propagated value origins, and callable targets refined by those values. | Real call bindings, linked environments, origin transfers, and invocation-specific target evidence. |
| Host/compiler profiles | Script/module and strictness rules, package resolution, compiler options, and declared extension behavior. | Effective configuration and physical project fixtures passed through the supported implementation. |
| Persistence/incremental updates | Preservation of the applicable facts across storage, reload, source edits, and removal. | Comparison with a clean rebuild, including stale-fact removal and surviving contributors. |

## Array.prototype.map example

Given a proven intrinsic receiver and a source callback:

```javascript
function transform(value) { return normalize(value); }
function run(items) { return items.map(transform); }
```

The base graph can expose `run → Array.prototype.map`, `Array.prototype.map → transform`, and `transform → normalize` potential call relationships. The standard API node does not need an invented engine-source body.

The call-site operands identify the receiver and callback argument. Procedural summaries and interprocedural analysis account for element/index/array values entering callback formals and callback return values contributing to the result array. CFG evidence distinguishes evaluation and conditional execution; a potential callback edge does not assert that an empty array invokes the callback.

If two callers supply different callbacks to the shared API node, their union can appear in base topology. Proving which callback belongs to a particular invocation requires the originating-site facts and an analysis with the required context policy. A traversal of the shared node alone cannot establish that isolation.

## Test and review rules

Test comments link the permanent contract IDs and identify the layer and semantic subset exercised. A supplied-target analysis test verifies behavior after those targets are supplied; it does not verify target discovery. Source-to-analysis tests derive target evidence from extraction and resolution, keeping expected answers out of analysis inputs.

Assertions follow the precision promised by the selected API. For example, `OriginContextPolicy::MergedPossibleOrigins` permits merged possible origins; it does not certify caller isolation or exact temporal state. Tests must state their precision rather than treating every desired runtime distinction as a mandatory new interface. Missing required source call/data/control evidence remains a coverage gap; unsupported behavior is not a passing witness.

Review failures against their owning layer before changing production code. Check fixture validity, effective profile, observation completeness, and analysis policy first. Retain uncertainty for opaque inputs. In particular, an empty target set is not proof that a value is noncallable when analysis may have omitted an operation or value alternative.

See the [contract scope](SPEC_GRAPH_CONTRACT.md#scope-of-the-graph-requirements) and [minimal change plan](SPEC_GRAPH_INTERFACE_PLAN.md). Runtime-state simulation is not a prerequisite for these layers. The user-authorized documentation scope correction preserves all specification rows; existing frozen test fixtures/assertions remain intact. New conformance tests remain drafts until the complete suite has been reviewed and explicitly frozen.
