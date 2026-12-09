# Observing the JavaScript graph contract

[The contract](SPEC_GRAPH_CONTRACT.md) accounts for every specification family while requiring its source-visible graph/control/data behavior. [The layer guide](SPEC_GRAPH_LAYERS.md) assigns those observations to existing tools. [The minimal plan](SPEC_GRAPH_INTERFACE_PLAN.md) supersedes the earlier broad interface proposal.

| Example requirement | Observation to use | Qualification |
| --- | --- | --- |
| A local/imported call selects the real declaration | Typed call/import relations and canonical source identity | Reject same-spelled decoys; a display name or supplied target alone is insufficient. |
| `map` invokes an actual source callback | Existing standard API/callback facts and their originating site | A shared API union is not proof of per-site callback isolation. |
| An actual or callback result reaches another use | Native operands, call bindings, environment/local/value transfers | Keep alias/container/computation roles distinct. Follow the API's precision. |
| Branches, loop jumps or finalizers affect source execution | CFG and PDG | Statement positions are not necessarily separate nested-call microsteps. |
| A closure/import reads a particular lexical cell | Environment links and possible-store origins | Merged activations/stores do not prove an exact runtime instance/state. |
| A library invokes getters, conversions or protocol methods | Proven source hook targets and applicable CFG/data dependencies | Internal library algorithms do not each require a graph operation or engine CFG. |
| Registration retains a callback or resolver reference | Source uses, operands, known summary relationships and separate callback-body ownership | Registration alone does not prove immediate execution, GC or scheduling. |
| Host/compiler assumptions affect interpretation | Real fixture inputs, existing resolution evidence and diagnostics | A configuration label does not prove effective behavior; unsupported assumptions stay qualified. |
| A computed result is not a source callable alias | Existing expression/transfer roles and positive provenance where available | Absence of an origin is not noncallability proof. Generated primitive precision is not a reason to invent a universal value framework. |
| Facts survive storage or source edits | Existing archive/snapshot and cold/incremental parity checks | Retaining a supplied target across reopen does not prove target-resolution persistence. |

A failing test can reveal a producer, resolver, lowering or adapter bug even when the necessary representation already exists. Investigate that path before proposing a type or public interface. Exact exclusions are appropriate for authoritative resolution or an analysis that promises that precision; documented possible-origin unions remain qualified.

The earlier observation wishlist is not a dependency list for completing source graph coverage. Runtime queues, concrete realm/GC state, module/promise execution histories and shared-memory outcome solving are outside this contract's required machinery. Their source-visible calls and dependencies are still accounted for, and missing facts remain open.
