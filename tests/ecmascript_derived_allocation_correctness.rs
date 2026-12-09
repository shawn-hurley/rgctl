//! I17: typed native identities for the fresh AggregateError errors array.
//! Review and freeze this target before implementing the approved output contract.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/flow_support.rs"]
mod flow_support;
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;

use flow_support::Native;
use rgctl_analysis::{
    call_bindings::ValueRef,
    value_origins::{
        DerivedAllocation, DerivedAllocationRole, OriginAnalysis, OriginDiagnostic, OriginInputs,
        OriginLimits, OriginSeed, OriginTransferCause,
    },
};
use std::collections::BTreeSet;

fn run(native: &Native, ext: &str) -> uuid::Uuid {
    native.function(&format!("case.{ext}"), "function run")
}
fn ids(analysis: &OriginAnalysis, value: ValueRef) -> BTreeSet<u32> {
    analysis
        .origins(value)
        .iter()
        .map(|origin| origin.0)
        .collect()
}
fn allocations(analysis: &OriginAnalysis, producer: ValueRef) -> Vec<&DerivedAllocation> {
    analysis
        .derived_allocations
        .iter()
        .filter(|allocation| {
            allocation.producer == producer
                && matches!(
                    &allocation.role,
                    DerivedAllocationRole::AggregateErrorErrors
                )
        })
        .collect()
}
fn metadata(analysis: &OriginAnalysis) {
    let mut unique = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for allocation in &analysis.derived_allocations {
        assert!(
            unique.insert(allocation.origin.0),
            "one record per derived identity"
        );
        assert!(
            keys.insert((allocation.parent.0, format!("{:?}", allocation.role))),
            "one derived identity per parent and role"
        );
        assert_ne!(allocation.origin, allocation.parent);
        let seed = analysis
            .seeds
            .get(allocation.origin.0 as usize)
            .expect("dense origin");
        assert!(analysis.seeds.get(allocation.parent.0 as usize).is_some());
        assert_eq!(seed.value, allocation.producer, "real producer provenance");
        assert_eq!(seed.type_id, None, "no fabricated nominal type");
        assert!(
            !analysis
                .origins(allocation.producer)
                .contains(&allocation.origin),
            "a hidden allocation is not the outer expression's result"
        );
    }
}
fn identity(
    native: &Native,
    analysis: &OriginAnalysis,
    owner: uuid::Uuid,
    producer_text: &str,
    read_text: &str,
    input_text: &str,
) -> BTreeSet<u32> {
    let producer = native.expression(owner, producer_text);
    let inner = native.expression(owner, read_text);
    let input = native.expression(owner, input_text);
    let records = allocations(analysis, producer);
    assert!(!records.is_empty(), "a real derived allocation witness");
    let derived: BTreeSet<_> = records.iter().map(|record| record.origin.0).collect();
    let outer = ids(analysis, producer);
    assert!(!outer.is_empty());
    for record in records {
        assert!(outer.contains(&record.parent.0));
    }
    assert_eq!(
        ids(analysis, inner),
        derived,
        "real errors read gets the inner identities"
    );
    assert!(derived.is_disjoint(&outer), "outer Error is distinct");
    assert!(
        derived.is_disjoint(&ids(analysis, input)),
        "copied array is not its input"
    );
    metadata(analysis);
    derived
}
fn called(
    native: &Native,
    analysis: &OriginAnalysis,
    owner: uuid::Uuid,
    site: &str,
    expected: &[(&str, &str)],
) {
    let expected: BTreeSet<_> = expected
        .iter()
        .map(|(file, marker)| native.function(file, marker))
        .collect();
    assert_eq!(native.refined_calls(analysis, owner, Some(site)), expected);
}
macro_rules! pair {
    ($js:ident, $ts:ident, $body:ident) => {
        #[test]
        fn $js() {
            $body("js");
        }
        #[test]
        fn $ts() {
            $body("ts");
        }
    };
}

fn fresh_identity(ext: &str) {
    let source = "function chosen(){}function run(){const input=[chosen];const error=new AggregateError(input);const inner=error.errors;return inner[0]();}";
    let native = Native::build(ext, source);
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    identity(
        &native,
        &result,
        owner,
        "new AggregateError(input)",
        "error.errors",
        "[chosen]",
    );
    called(
        &native,
        &result,
        owner,
        "inner[0]()",
        &[(&format!("case.{ext}"), "function chosen")],
    );
    let chosen = native.function(&format!("case.{ext}"), "function chosen");
    let call = native.icfg.function_cfgs[&owner]
        .operands
        .calls
        .iter()
        .position(|call| {
            source.get(call.span.start as usize..call.span.end as usize)
                == Some("new AggregateError(input)")
        })
        .unwrap();
    assert!(
        !result
            .callable_targets
            .iter()
            .chain(&result.receiver_targets)
            .any(|target| target.target.call.caller == owner
                && target.target.call.site.0 == call as u32
                && target.target.callee == chosen),
        "retaining a payload does not invoke it"
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17).
pair!(
    i17_js_fresh_errors_identity_and_payload,
    i17_ts_fresh_errors_identity_and_payload,
    fresh_identity
);

fn repeated_reads(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function run(){const input=[chosen];const error=new AggregateError(input);const alias=error;const first=error.errors;const second=alias.errors;return second[0]();}",
    );
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    let inner = identity(
        &native,
        &result,
        owner,
        "new AggregateError(input)",
        "error.errors",
        "[chosen]",
    );
    assert_eq!(
        ids(&result, native.expression(owner, "alias.errors")),
        inner
    );
    assert_eq!(
        allocations(
            &result,
            native.expression(owner, "new AggregateError(input)")
        )
        .len(),
        inner.len()
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17).
pair!(
    i17_js_alias_reads_share_errors_identity,
    i17_ts_alias_reads_share_errors_identity,
    repeated_reads
);

fn instance_isolation(ext: &str) {
    let source = "function leftValue(){}function rightValue(){}function run(flag){const leftInput=[leftValue];const rightInput=[rightValue];const left=new AggregateError(leftInput);const right=new AggregateError(rightInput);const leftArray=left.errors;const rightArray=right.errors;const selected=flag?left:right;const mixed=selected.errors;leftArray[0]();rightArray[0]();return mixed[0]();}";
    let native = Native::build(ext, source);
    let owner = run(&native, ext);
    let result = native.origins(&[
        native.expression(owner, "[leftValue]"),
        native.expression(owner, "[rightValue]"),
    ]);
    let left = identity(
        &native,
        &result,
        owner,
        "new AggregateError(leftInput)",
        "left.errors",
        "[leftValue]",
    );
    let right = identity(
        &native,
        &result,
        owner,
        "new AggregateError(rightInput)",
        "right.errors",
        "[rightValue]",
    );
    assert!(left.is_disjoint(&right));
    assert_eq!(
        ids(&result, native.expression(owner, "selected.errors")),
        left.union(&right).copied().collect()
    );
    let file = format!("case.{ext}");
    called(
        &native,
        &result,
        owner,
        "leftArray[0]()",
        &[(&file, "function leftValue")],
    );
    called(
        &native,
        &result,
        owner,
        "rightArray[0]()",
        &[(&file, "function rightValue")],
    );
    called(
        &native,
        &result,
        owner,
        "mixed[0]()",
        &[
            (&file, "function leftValue"),
            (&file, "function rightValue"),
        ],
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17).
pair!(
    i17_js_separate_instances_and_mixed_reads,
    i17_ts_separate_instances_and_mixed_reads,
    instance_isolation
);

fn adapted_actuals(ext: &str) {
    for (prefix, invocation) in [
        ("", "AggregateError(input)"),
        ("", "Reflect.construct(AggregateError,[input])"),
        ("", "Reflect.apply(AggregateError,null,[input])"),
        ("const Build=AggregateError.bind(null);", "Build(input)"),
    ] {
        let source = format!(
            "function chosen(){{}}{prefix}function run(){{const input=[chosen];const error={invocation};const inner=error.errors;return inner[0]();}}"
        );
        let native = Native::build(ext, &source);
        let owner = run(&native, ext);
        let result = native.origins(&[native.expression(owner, "[chosen]")]);
        identity(
            &native,
            &result,
            owner,
            invocation,
            "error.errors",
            "[chosen]",
        );
        called(
            &native,
            &result,
            owner,
            "inner[0]()",
            &[(&format!("case.{ext}"), "function chosen")],
        );
    }
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [C17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17).
pair!(
    i17_js_adapter_actuals_create_distinct_errors_array,
    i17_ts_adapter_actuals_create_distinct_errors_array,
    adapted_actuals
);

fn inner_write_isolated(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function wrong(){}function run(){const input=[chosen];const error=new AggregateError(input);const inner=error.errors;inner[0]=wrong;return input[0]();}",
    );
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    identity(
        &native,
        &result,
        owner,
        "new AggregateError(input)",
        "error.errors",
        "[chosen]",
    );
    called(
        &native,
        &result,
        owner,
        "input[0]()",
        &[(&format!("case.{ext}"), "function chosen")],
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17).
pair!(
    i17_js_inner_array_write_does_not_alias_input,
    i17_ts_inner_array_write_does_not_alias_input,
    inner_write_isolated
);

fn array_object_capability(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function run(){const input=[chosen];const error=new AggregateError(input);const inner=error.errors;const copy=Array.from.call(inner,input);const weak=new WeakRef(inner);const held=weak.deref();copy[0]();return Array.prototype.at.call(held,0)();}",
    );
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    let inner = identity(
        &native,
        &result,
        owner,
        "new AggregateError(input)",
        "error.errors",
        "[chosen]",
    );
    assert_eq!(
        ids(&result, native.expression(owner, "weak.deref()")),
        inner,
        "real derived array remains an Object through retention"
    );
    let file = format!("case.{ext}");
    called(
        &native,
        &result,
        owner,
        "copy[0]()",
        &[(&file, "function chosen")],
    );
    called(
        &native,
        &result,
        owner,
        "Array.prototype.at.call(held,0)()",
        &[(&file, "function chosen")],
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [I35](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35), [I52](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i52).
pair!(
    i17_js_derived_array_keeps_array_and_object_capability,
    i17_ts_derived_array_keeps_array_and_object_capability,
    array_object_capability
);

fn no_producer_classification(ext: &str) {
    for (tail, site) in [
        ("return inner();", "inner()"),
        ("return new inner();", "new inner()"),
        (
            "const Bound=Function.prototype.bind.call(inner,null);return new Bound();",
            "new Bound()",
        ),
        ("return inner.next();", "inner.next()"),
    ] {
        let source = format!(
            "function chosen(){{}}function run(){{const input=[chosen];const error=Reflect.construct(AggregateError,[input]);const inner=error.errors;{tail}}}"
        );
        let native = Native::build(ext, &source);
        let owner = run(&native, ext);
        let result = native.origins(&[native.expression(owner, "[chosen]")]);
        let inner = identity(
            &native,
            &result,
            owner,
            "Reflect.construct(AggregateError,[input])",
            "error.errors",
            "[chosen]",
        );
        assert!(
            !result
                .callable_values
                .iter()
                .any(|value| inner.contains(&value.origin.0))
        );
        assert!(
            !result
                .constructor_values
                .iter()
                .any(|value| inner.contains(&value.origin.0))
        );
        assert!(
            !result
                .callable_targets
                .iter()
                .chain(&result.receiver_targets)
                .any(|value| inner.contains(&value.origin.0))
        );
        for transfer in &result.transfers {
            if let OriginTransferCause::DeferredYield { container, .. } = &transfer.cause {
                assert!(
                    !inner.contains(&container.0),
                    "hidden array is not a deferred container"
                );
            }
        }
        assert!(
            native.refined_calls(&result, owner, Some(site)).is_empty(),
            "a derived array cannot inherit its producer's invocation behavior"
        );
    }
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17).
pair!(
    i17_js_derived_origin_does_not_inherit_producer_callability,
    i17_ts_derived_origin_does_not_inherit_producer_callability,
    no_producer_classification
);

fn cross_function_arrival(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function build(values){return new AggregateError(values);}function run(){const input=[chosen];const error=build(input);const inner=error.errors;return inner[0]();}",
    );
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    let build = native.function(&format!("case.{ext}"), "function build");
    let producer = native.expression(build, "new AggregateError(values)");
    let records = allocations(&result, producer);
    assert!(!records.is_empty());
    let inner = records
        .iter()
        .map(|record| record.origin.0)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        ids(&result, native.expression(owner, "error.errors")),
        inner
    );
    metadata(&result);
    called(
        &native,
        &result,
        owner,
        "inner[0]()",
        &[(&format!("case.{ext}"), "function chosen")],
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [C15](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c15).
pair!(
    i17_js_callee_actuals_and_cells_can_arrive_later,
    i17_ts_callee_actuals_and_cells_can_arrive_later,
    cross_function_arrival
);

fn serialization(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function run(){const input=[chosen];const error=new AggregateError(input);const inner=error.errors;return inner[0]();}",
    );
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    identity(
        &native,
        &result,
        owner,
        "new AggregateError(input)",
        "error.errors",
        "[chosen]",
    );
    let json = serde_json::to_value(&*result).unwrap();
    let restored: OriginAnalysis = serde_json::from_value(json).unwrap();
    metadata(&restored);
    let entries = |analysis: &OriginAnalysis| {
        analysis
            .derived_allocations
            .iter()
            .map(|entry| {
                (
                    entry.origin.0,
                    entry.parent.0,
                    entry.producer.function,
                    entry.producer.expression.0,
                    format!("{:?}", entry.role),
                )
            })
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(entries(&restored), entries(&result));
    assert_eq!(restored.seeds, result.seeds);
    let ordinary = Native::build(
        ext,
        "function chosen(){}function run(){const input=[chosen];return input[0]();}",
    );
    let ordinary_run = run(&ordinary, ext);
    let old = ordinary.origins(&[ordinary.expression(ordinary_run, "[chosen]")]);
    assert!(old.derived_allocations.is_empty());
    let mut json = serde_json::to_value(&*old).unwrap();
    json.as_object_mut().unwrap().remove("derived_allocations");
    let old_restored: OriginAnalysis = serde_json::from_value(json).unwrap();
    assert!(old_restored.derived_allocations.is_empty());
    assert_eq!(old_restored.seeds, old.seeds);
    assert_eq!(
        ids(&old_restored, ordinary.expression(ordinary_run, "[chosen]")),
        ids(&old, ordinary.expression(ordinary_run, "[chosen]"))
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6).
pair!(
    i17_js_derived_metadata_roundtrip_and_legacy_default,
    i17_ts_derived_metadata_roundtrip_and_legacy_default,
    serialization
);

fn source_override(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function AggregateError(values){return {errors:values};}function run(){const input=[chosen];const error=AggregateError(input);const inner=error.errors;return inner[0]();}",
    );
    let owner = run(&native, ext);
    let input = native.expression(owner, "[chosen]");
    let result = native.origins(&[input]);
    assert!(
        result.derived_allocations.is_empty(),
        "same-named source functions do not select a builtin summary"
    );
    assert_eq!(
        ids(&result, native.expression(owner, "error.errors")),
        ids(&result, input),
        "source code explicitly aliases its input"
    );
    called(
        &native,
        &result,
        owner,
        "inner[0]()",
        &[(&format!("case.{ext}"), "function chosen")],
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [I1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1).
pair!(
    i17_js_source_override_preserves_ordinary_seed_semantics,
    i17_ts_source_override_preserves_ordinary_seed_semantics,
    source_override
);

fn array_brand_factory(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function Maker(){void this;void new.target;return {owned:chosen};}function run(){const input=[chosen];const error=new AggregateError(input);const inner=error.errors;const result=Array.from.call(Maker,inner);return result.owned();}",
    );
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    identity(
        &native,
        &result,
        owner,
        "new AggregateError(input)",
        "error.errors",
        "[chosen]",
    );
    let maker = native.function(&format!("case.{ext}"), "function Maker");
    assert!(
        result
            .invocation_transfers
            .iter()
            .any(|record| record.target.call.caller == owner && record.target.callee == maker),
        "the derived inner array satisfies the native-array source premise of the custom factory"
    );
    called(
        &native,
        &result,
        owner,
        "result.owned()",
        &[(&format!("case.{ext}"), "function chosen")],
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [I35](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i35).
pair!(
    i17_js_derived_array_is_a_factory_source,
    i17_ts_derived_array_is_a_factory_source,
    array_brand_factory
);

fn callee_read_arrival(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function read(error){const inner=error.errors;return inner[0]();}function run(){const input=[chosen];const error=new AggregateError(input);return read(error);}",
    );
    let owner = run(&native, ext);
    let result = native.origins(&[native.expression(owner, "[chosen]")]);
    let reader = native.function(&format!("case.{ext}"), "function read");
    let records = allocations(
        &result,
        native.expression(owner, "new AggregateError(input)"),
    );
    assert!(!records.is_empty());
    let inner = records
        .iter()
        .map(|record| record.origin.0)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        ids(&result, native.expression(reader, "error.errors")),
        inner
    );
    metadata(&result);
    called(
        &native,
        &result,
        reader,
        "inner[0]()",
        &[(&format!("case.{ext}"), "function chosen")],
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [C15](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c15).
pair!(
    i17_js_callee_read_receives_derived_cells,
    i17_ts_callee_read_receives_derived_cells,
    callee_read_arrival
);

fn bounded_derived_run(ext: &str) {
    let native = Native::build(
        ext,
        "function chosen(){}function run(){const input=[chosen];const error=new AggregateError(input);const inner=error.errors;return inner[0]();}",
    );
    let owner = run(&native, ext);
    let input = native.expression(owner, "[chosen]");
    let full = native.origins(&[input]);
    identity(
        &native,
        &full,
        owner,
        "new AggregateError(input)",
        "error.errors",
        "[chosen]",
    );
    let facts = full
        .values
        .iter()
        .map(|value| value.origins.len())
        .sum::<usize>();
    assert!(facts > 1);
    let seeds = [OriginSeed {
        value: input,
        type_id: None,
    }];
    let partial = OriginAnalysis::build_with_environment(
        &native.icfg,
        OriginInputs {
            seeds: &seeds,
            targets: &native.targets,
            members: &[],
            callables: &[],
            constructors: &[],
        },
        &native.environment,
        OriginLimits {
            max_facts: facts - 1,
            ..OriginLimits::default()
        },
    );
    assert!(
        partial
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic, OriginDiagnostic::LimitReached)),
        "a bounded derived-allocation analysis reports exhaustion"
    );
    metadata(&partial);
    for seed in &partial.seeds {
        let cfg = native
            .icfg
            .function_cfgs
            .get(&seed.value.function)
            .expect("a real native producer owner");
        assert!(
            cfg.operands
                .expressions
                .get(seed.value.expression.0 as usize)
                .is_some(),
            "neither limits nor hidden allocation introduce fabricated native values"
        );
    }
    assert!(
        full.seeds
            .iter()
            .any(|seed| seed.value == input && seed.type_id.is_none()),
        "ordinary supplied native seeds retain their meaning"
    );
}
// Contract: [I17](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17), [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6).
pair!(
    i17_js_derived_metadata_remains_valid_under_limits,
    i17_ts_derived_metadata_remains_valid_under_limits,
    bounded_derived_run
);
