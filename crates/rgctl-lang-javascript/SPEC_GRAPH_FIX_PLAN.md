# JavaScript/TypeScript production fix plan

For current component ownership and mandatory source-agent/review guidance, use [SPEC_GRAPH_IMPLEMENTATION_GUIDE.md](SPEC_GRAPH_IMPLEMENTATION_GUIDE.md). The baseline and implementation descriptions below record the original plan; they are not a current status report. In particular, builtin summary dispatch now uses the private typed call-graph projection, and module/source/call/property knowledge has been consolidated.

Planning baseline: 2026-12-08. This plan changes no production code or frozen tests. The implementation target is [SPEC_GRAPH_CONTRACT.md](SPEC_GRAPH_CONTRACT.md), with responsibilities assigned by [SPEC_GRAPH_LAYERS.md](SPEC_GRAPH_LAYERS.md). The only approved new observation interface is the read-only transfer view in [SPEC_GRAPH_INTERFACE_PLAN.md](SPEC_GRAPH_INTERFACE_PLAN.md).

The reviewed baseline has 2,023 runnable conformance tests: 332 pass and 1,691 fail. Another 22 tests fail to compile because the approved observer type and field do not exist yet. The 70 frozen files still match their recorded hashes. Freeze and review evidence live in `.rgctl/full-spec/freeze.json` and `.rgctl/full-spec/full-scope-review.json`; detailed results live in `.rgctl/full-spec/status.json` and `failure-groups.json`.

These are scenario counts, not independent defect counts. In the recorded run, 1,034 failures stop at the standard-API identity assertion, including many downstream behavior tests. Fixing that prerequisite will expose later assertions. The implementation ledger must track the earliest missing production fact, affected tests, responsible layer and dependencies, then regroup after each prerequisite is fixed. No credible total patch count or schedule follows from the failure count alone.

**Implementation order**

| Milestone | Production change | Completion gate |
| --- | --- | --- |
| 1. Approved observer | Expose actual invocation-qualified typed transfers in origin analysis. | Both conformance targets compile; existing ordinary-call binding/origin regressions pass. Callback cases can remain behaviorally red until their summaries exist. |
| 2. Complete the map path | Connect proven API selection, source callback discovery, native arguments and library value transfers for Array.map. | Frozen map identity, override/decoy, callback-input/result, site-provenance and generated-index cases pass together. Existing cache/lifecycle controls stay green. |
| 3. Source and binding foundations | Repair lexical identity, call capabilities/conventions, imports, effective module resolution and JS/TS parse distinctions. | Relevant L/B/C/M/N and TS identity/binding partitions pass, including their negative controls. |
| 4. Native execution and dependencies | Repair operand lowering, CFG paths, reaching definitions and PDG control/data dependencies, including class initialization. | Relevant F, O9/O10/O18 and cleanup/disposal partitions pass through actual native analyses. |
| 5. Object and protocol operations | Resolve source accessors, inheritance, reflection, proxies, coercion and iterator hooks; preserve actual arguments/results and qualified uncertainty. | Applicable O and protocol partitions pass, including failed-store and abrupt-path controls. |
| 6. Remaining library families | Expand the existing API catalog and implement reviewed shared behavior strategies in bounded batches. | Each batch passes its member selectors, callback/hook, transfer, storage and negative tests before the next batch. |
| 7. Compiler-driven source effects | Implement effective JSX/TSX, decorator, parameter-property and namespace/enum runtime behavior. | Relevant X and TS runtime partitions pass with the physical project profiles supplied by fixtures. |
| 8. Persistence and final regression | Validate serialization/cache invalidation, shared synthetic-edge contributions, incremental retraction, CLI parity and cross-language behavior. | Entire frozen suite and required repository gates pass; freeze hashes remain unchanged. |

Milestone 2 depends on 1. Milestones 3–5 establish the shared facts needed by later library families. Milestone 7 depends on the relevant source, construction and CFG work. Persistence checks accompany changes that affect stored facts throughout the work; milestone 8 is the final combined gate. Each milestone can contain several small commits with independently stated behavior and validation.

**1. Implement the approved observer**

Start in `crates/rgctl-analysis/src/value_origins.rs` and reuse `InvocationTarget` and `ValueTransfer` from `call_bindings.rs`. Add the approved `InvocationValueTransfer` type and `OriginAnalysis.invocation_transfers`. Record transfers actually produced by binding/summary evaluation, including implicit sources with their destination formals. Preserve diagnostics, deterministic ordering/deduplication and existing resource limits.

For an implicit callback, the observation identifies the originating API CallRef and resolved source callback. It must not put that callback into the written API invocation's direct target sets or fabricate an expanded source call for CallBindings. The view is recomputed analysis output; it requires no new value kinds or archive schema. Exposing ordinary binding observations first makes the complete test set compilable without claiming library behavior has been implemented.

**2. Make Array.map correct across the whole path**

Current evidence: `StandardCallable` contains only `EcmaArrayMap`; `ecmascript_standard_calls.rs` recognizes a literal array receiver and has a file-wide exposed-prototype bailout. The analysis solver currently uses source CFGs and ordinary CallBindings without consuming standard-call relations as library summaries. These are separate extraction and analysis gaps.

Retain the existing Pass 1 standard-node registration and Pass 2 endpoint selection. Extend shared JS/TS recognition to the proven receiver/binding cases in the frozen tests, including constant aliases, imports and relevant returned values. Source overrides and shadowed globals must retain their actual source targets. An unrelated prototype mutation must not silently erase evidence for unrelated proven sites; uncertain sites keep their qualification.

Inside analysis, associate the selected standard target with its canonical catalog identity using existing call-graph identity/profile columns, native call operands and environment/callable evidence. The analysis already receives the call graph through `InterproceduralCfgAccess`; do not make a new public input framework a prerequisite. Index these associations once per query rather than scanning every function for every invocation.

Derive the callback from actual callback-argument value flow. Apply existing typed transfers for element/index/array/receiver inputs, absent arguments and callback results stored in the fresh result array. Keep container identity, element identity and callback-result identity distinct. The generated index remains Unknown at the promised precision. Publish those actual transfers through milestone 1's observer.

The concrete acceptance path is `run → Array.prototype.map → actual source callback`, with procedural input/result evidence, correct site provenance and the source override controls. Recheck cold cache and shared contributor removal while this is still a small implementation slice.

**3. Repair source and binding foundations**

Likely owners are the JS/TS `plugin.rs`, `single_pass.rs` and `semantics.rs`; shared `ecmascript.rs`, `ecmascript_bindings.rs` and `ecmascript_receivers.rs`; extraction `graph_builder_calls.rs`, `graph_builder_imports.rs`, `graph_builder_import_identity.rs`, `callable_resolution.rs` and `manifests/npm.rs`; and analysis environment/call-binding code.

Work through declaration identity and escaped source spans; lexical/parameter/arguments environments; captures and this/new.target; callable versus constructible capabilities; call/apply/bind/Reflect conventions; and exact import/export binding identity. Resolve ambiguous stars, namespace visibility, known dynamic imports and CommonJS/ESM interop from their actual source facts. Honor package condition order, package mode, supported aliases/configuration and proven createRequire provenance.

Choose the effective JS/TS grammar and source goal from existing file/profile inputs. The current TypeScript plugin and analysis language selection use the TypeScript grammar for TSX paths, so the frozen JSX/TSX failures need a production parse-path correction. Preserve type/value separation, bodiless declaration handling and unaffected valid regions around diagnosed invalid code. Do not revisit the already fixed default-import regressions except as regression gates.

**4. Repair native CFG and PDG behavior**

Start in `operand_lowering.rs`, `local_operand_capture.rs`, `cfg_builder.rs`, `local_value_flow.rs`, `pdg.rs`, environment code and the existing construction/deferred origin paths.

Preserve real receiver/reference/argument/result operands and source anchors. Fix logical and optional evaluation, assignment/update result roles, destructuring, loop jumps, handlers/finalizers and abrupt continuations. Model the source dependencies of await/yield and disposal without adding a scheduler or completion interpreter.

Class evaluation must include heritage, computed keys and static effects in the correct procedure and order. Instance field effects belong to construction, with base/super/derived dependencies and parameter-default bypass paths. Pre-super this errors must not acquire an unqualified successful continuation. Retain source identities for implicit constructor/cleanup effects without inventing source-written declarations.

Fix CFG edges and reaching definitions before compensating in origin propagation. PDG must derive control/data dependencies from those repaired facts. Preserve the existing merged-possible-origin policy, including permitted aggregate-index alternatives; passing tests does not require temporal heap strong updates or exact nested microstep counts.

**5. Implement shared object/protocol behavior**

Use existing source ownership, receiver evidence, native stores/reads and origin transfers for properties, accessors, super, private members, symbols, construction and reflection. Associate selected hooks with their actual receiver and actual arguments/results. Preserve attempted exotic/namespace writes independently of whether success is established.

Use common bounded operations for coercion, accessor invocation, iterator acquisition/next/done/value/close, species construction and proxy traps. Shared operations should retain member-specific selection rules and exclusions. For example, a terminal yield* result reads value, whereas a terminal for-of step skips it. Async-from-sync closing retains its transitive awaited-completion dependency. Relevant unsupported evidence must qualify the actual affected operation rather than an unrelated incomplete write elsewhere in the procedure.

**6. Expand library behavior by reviewed family**

Extend `standard_library.rs`, shared standard-call recognition and graph materialization, then add analysis summaries alongside the existing solver. Preserve the existing Array.map identity/encoding and audit cache compatibility when typed serialized facts change. Register needed API identities during Pass 1 from actual evidence; ordinary literals need no eagerly materialized graph of every builtin.

| Batch | Behaviors sharing implementation work |
| --- | --- |
| 6a. Registry and selection | Globals, constructors, prototype/static members, aliases and receiver provenance. Pure accessors retain native property/brand evidence without fabricated getter Function nodes. Each family's identities accompany its behavior implementation. |
| 6b. Arrays and iteration | Callback roles, fresh versus receiver results, elements versus callback returns, reductions, species, Array.from/of/constructors, iterator consumers/helpers and abrupt closing. |
| 6c. Objects and collections | Descriptor/property operations, copied getter values and setters, grouping, Map/Set adders and callback permutations, algebra results and weak-reference registration/use boundaries. |
| 6d. Coercion and text/data conversion | String/RegExp hooks, capture-dependent replacer positions, matcher species/cloning, JSON reviver/replacer/toJSON, Error/Number/Date conversion and composed getter chains. |
| 6e. Numeric storage | Typed arrays, buffers, DataView and Atomics source operands/conversions, buffer/view identity, species and numeric-storage exclusions. Concrete bytes or scheduling outcomes are outside the implementation target. |
| 6f. Deferred handoffs | Promise executor/resolver/reaction/finalizer/try/combinator payload dependencies and source resume values. Keep registration/creation separate from invocation; no job-queue or settlement-history engine. |

Drive this work from the reviewed 673-candidate/93-strategy inventory and actual frozen member cases. Grouping shares implementation mechanisms; it does not replace the member-specific selection, override, arity or exclusion assertions. Finish each batch's producer facts before evaluating its downstream data-flow failures.

**7. Complete compiler-driven effects**

Build on milestones 3–5 for classic/automatic JSX factories and helpers, component/value roles, props and children, modern and legacy decorator application/replacement, parameter-property define/assignment behavior and namespace/enum initialization. Apply actual project options already supplied by fixtures. Keep class/module initialization separate from ordinary method execution and preserve source ownership. This work does not introduce a general compiler-profile framework.

**Validation and completion**

Before implementation, verify the freeze manifest and keep a ledger of failure dependencies under `.rgctl/full-spec/`. For every patch, run its frozen partitions and relevant crate regressions, then compare the whole-suite failure set against the previous run. Record newly reached assertions separately from regressions in previously passing behavior. Use actual source extraction and typed analysis results; expected targets cannot become resolver inputs.

Run both conformance targets once milestone 1 makes the observer compilable:

```sh
cargo test --test ecmascript_spec_conformance
cargo test --test ecmascript_implicit_transfer_contract
```

Shared analysis/extraction changes also require affected language regressions, the original six JS/TS regressions, shared-standard-call lifecycle tests, and eager/lazy plus cache/snapshot parity. Changes to persisted fact meaning require the appropriate semantics/cache version update and clean-rebuild comparison. Preserve source-contributor ownership when shared API callback edges are retargeted or their last contributor disappears.

Before completing a code batch, run `./scripts/preflight-pr.sh --quick`. Final completion requires both frozen conformance targets, relevant workspace/cross-language gates and the original frozen suites to pass. Scale-sensitive extraction/analysis changes also need the applicable cold Gate A/B evidence from AGENTS.md/PRACTICES.md; fixture timing is insufficient.

The 70 frozen files stay unchanged. A demonstrated oracle defect must be documented and reviewed as a concrete freeze exception before changing a fixture, helper or assertion. Additional public interfaces require their own concrete proposal; this plan authorizes no broad semantic API, runtime state model, guard weakening or general loss of precision.
