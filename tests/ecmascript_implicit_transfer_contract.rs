//! Approved read-only observation contract. Intentionally compile-red until
//! full test review/freeze; production must expose actual analyzed transfers.
//! Unknown below certifies a destination role, never a concrete runtime value.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/flow_support.rs"]
mod flow_support;
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use flow_support::Native;
use rgctl_analysis::{
    call_bindings::{BindingSource, CallRef, ImplicitValue, TransferKind},
    operands::CallSiteId,
    value_origins::InvocationValueTransfer,
};

fn generated_roles(
    ext: &str,
    source: &str,
    site_text: &str,
    roles: &[(&str, ImplicitValue)],
    direct_callback: bool,
) {
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let callback = native.function(&file, "function selected");
    let start = source.find(site_text).expect("unique API invocation");
    assert_eq!(source.matches(site_text).count(), 1);
    let cfg = &native.icfg.function_cfgs[&run];
    let sites: Vec<_> = cfg
        .operands
        .calls
        .iter()
        .enumerate()
        .filter(|(_, call)| {
            call.span.start as usize == start && call.span.end as usize == start + site_text.len()
        })
        .collect();
    assert_eq!(sites.len(), 1, "one actual native API call site");
    let call = CallRef {
        caller: run,
        site: CallSiteId(sites[0].0 as u32),
    };
    // Source callbacks are selected by library evidence, not supplied as an
    // invented direct target of the written API invocation.
    assert!(
        direct_callback
            || !native
                .targets
                .iter()
                .any(|target| target.call == call && target.callee == callback)
    );
    let analysis = native.origins(&[]);
    let records: Vec<&InvocationValueTransfer> = analysis
        .invocation_transfers
        .iter()
        .filter(|record| record.target.call == call && record.target.callee == callback)
        .collect();
    assert!(
        !records.is_empty(),
        "actual selected callback transfer observations"
    );
    for &(name, expected) in roles {
        let destination = native.formal(callback, name);
        let incoming: Vec<_> = records
            .iter()
            .filter(|record| record.transfer.to == destination)
            .collect();
        assert!(
            !incoming.is_empty(),
            "generated argument must reach formal {name}"
        );
        assert!(
            incoming.iter().all(
                |record| record.transfer.from == BindingSource::Implicit(expected)
                    && record.transfer.kind
                        == if name == "this" {
                            TransferKind::ReceiverToFormal
                        } else {
                            TransferKind::ImplicitToFormal
                        }
            ),
            "{name} must not acquire another actual argument or unrelated origin"
        );
    }
    assert!(
        direct_callback
            || !analysis
                .callable_targets
                .iter()
                .chain(analysis.receiver_targets.iter())
                .any(|target| target.target.call == call && target.target.callee == callback),
        "observing an implicit callback does not rewrite the direct API target"
    );
}

macro_rules! generated_case {
    ($name:ident,$ext:literal,$source:literal,$site:literal,$roles:expr) => {
        #[test]
        fn $name() {
            generated_roles($ext, $source, $site, $roles, false);
        }
    };
}

// Contract: [I27](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// map supplies an unknown generated index and undefined fourth positional input.
generated_case!(
    i27_js_map_generated_index_and_absent_extra,
    "js",
    "function selected(value,index,array,extra){void index;void extra;}function run(){return [1].map(selected);}",
    "[1].map(selected)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i27_ts_map_generated_index_and_absent_extra,
    "ts",
    "function selected(value,index,array,extra){void index;void extra;}function run(){return [1].map(selected);}",
    "[1].map(selected)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I50](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i50)
// Edition16 InternalizeJSONProperty supplies name/value, without sourceContext.
generated_case!(
    i50_js_reviver_generated_roles,
    "js",
    "function selected(key,value,extra){void this;void key;return value;}function run(){return JSON.parse('1',selected);}",
    "JSON.parse('1',selected)",
    &[
        ("key", ImplicitValue::Unknown),
        ("this", ImplicitValue::Unknown),
        ("value", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i50_ts_reviver_generated_roles,
    "ts",
    "function selected(key,value,extra){void this;void key;return value;}function run(){return JSON.parse('1',selected);}",
    "JSON.parse('1',selected)",
    &[
        ("key", ImplicitValue::Unknown),
        ("this", ImplicitValue::Unknown),
        ("value", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I22](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i22)
// No captures: match, offset, original input, then absent extra argument.
generated_case!(
    i22_js_replacer_generated_match_offset,
    "js",
    "function selected(match,offset,input,extra){void offset;return match;}function run(){return 'abc'.replace(/b/,selected);}",
    "'abc'.replace(/b/,selected)",
    &[
        ("match", ImplicitValue::Unknown),
        ("offset", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i22_ts_replacer_generated_match_offset,
    "ts",
    "function selected(match,offset,input,extra){void offset;return match;}function run(){return 'abc'.replace(/b/,selected);}",
    "'abc'.replace(/b/,selected)",
    &[
        ("match", ImplicitValue::Unknown),
        ("offset", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I12](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
generated_case!(
    i12_js_group_by_generated_index,
    "js",
    "function selected(value,index,extra){return \"slot\";}function run(){return Object.groupBy([1],selected);}",
    "Object.groupBy([1],selected)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i12_ts_group_by_generated_index,
    "ts",
    "function selected(value,index,extra){return \"slot\";}function run(){return Object.groupBy([1],selected);}",
    "Object.groupBy([1],selected)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I32](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i32)
generated_case!(
    i32_js_reduce_generated_index,
    "js",
    "function selected(acc,value,index,array,extra){return acc;}function run(){return [1,2].reduce(selected,0);}",
    "[1,2].reduce(selected,0)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i32_ts_reduce_generated_index,
    "ts",
    "function selected(acc,value,index,array,extra){return acc;}function run(){return [1,2].reduce(selected,0);}",
    "[1,2].reduce(selected,0)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I58](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i58)
generated_case!(
    i58_js_iterator_find_generated_index,
    "js",
    "function selected(value,index,extra){return true;}function run(){return Iterator.from([1]).find(selected);}",
    "Iterator.from([1]).find(selected)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i58_ts_iterator_find_generated_index,
    "ts",
    "function selected(value,index,extra){return true;}function run(){return Iterator.from([1]).find(selected);}",
    "Iterator.from([1]).find(selected)",
    &[
        ("index", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I60](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i60)
generated_case!(
    i60_js_thenable_generated_resolvers,
    "js",
    "const value={then:function selected(resolve,reject,extra){void resolve;void reject;}};function run(){return Promise.resolve(value);}",
    "Promise.resolve(value)",
    &[
        ("resolve", ImplicitValue::Unknown),
        ("reject", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i60_ts_thenable_generated_resolvers,
    "ts",
    "const value={then:function selected(resolve,reject,extra){void resolve;void reject;}};function run(){return Promise.resolve(value);}",
    "Promise.resolve(value)",
    &[
        ("resolve", ImplicitValue::Unknown),
        ("reject", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I59](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i59)
generated_case!(
    i59_js_executor_generated_resolvers,
    "js",
    "function selected(resolve,reject,extra){void resolve;void reject;}function run(){return new Promise(selected);}",
    "new Promise(selected)",
    &[
        ("resolve", ImplicitValue::Unknown),
        ("reject", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i59_ts_executor_generated_resolvers,
    "ts",
    "function selected(resolve,reject,extra){void resolve;void reject;}function run(){return new Promise(selected);}",
    "new Promise(selected)",
    &[
        ("resolve", ImplicitValue::Unknown),
        ("reject", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);

// Contract: [I72](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i72)
generated_case!(
    i72_js_generic_catch_absent_fulfillment,
    "js",
    "const value={then:function selected(fulfilled,rejected){return rejected;}};function fail(){}function run(){return Promise.prototype.catch.call(value,fail);}",
    "Promise.prototype.catch.call(value,fail)",
    &[("fulfilled", ImplicitValue::Undefined)]
);
generated_case!(
    i72_ts_generic_catch_absent_fulfillment,
    "ts",
    "const value={then:function selected(fulfilled,rejected){return rejected;}};function fail(){}function run(){return Promise.prototype.catch.call(value,fail);}",
    "Promise.prototype.catch.call(value,fail)",
    &[("fulfilled", ImplicitValue::Undefined)]
);

// Contract: [L2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2)
// Contract: [C12](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c12)
// Generated template-site argument is distinct from the source substitution.
// raw versus cooked access keeps its source property/index roles; no string VM.
fn template_site_roles(ext: &str) {
    let source = "function selected(site,value,extra){void site.raw[0];void site[0];return value;}function run(){const actual={actual:1};return selected`line\\n${actual}`;}";
    generated_roles(
        ext,
        source,
        "selected`line\\n${actual}`",
        &[
            ("site", ImplicitValue::Unknown),
            ("extra", ImplicitValue::Undefined),
        ],
        true,
    );
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let selected = native.function(&file, "function selected");
    let run = native.function(&file, "function run");
    let actual = native.expression(run, "{actual:1}");
    let query = native.origins(&[actual]);
    Native::assert_origins(&query, native.formal(selected, "value"), &[actual]);
    let facts = &native.icfg.function_cfgs[&selected].operands;
    let raw = native.expression(selected, "site.raw");
    let cooked = native.expression(selected, "site[0]");
    assert!(
        matches!(facts.expressions[raw.expression.0 as usize].kind,rgctl_analysis::operands::ExpressionKind::Member(name) if facts.operand_name(name)==Some("raw"))
    );
    assert_eq!(
        facts.expressions[cooked.expression.0 as usize].kind,
        rgctl_analysis::operands::ExpressionKind::Element
    );
    let raw_element = native.expression(selected, "site.raw[0]");
    let raw_inputs = facts.expressions[raw.expression.0 as usize]
        .inputs
        .slice(&facts.inputs)
        .unwrap();
    assert_eq!(raw_inputs.len(), 1);
    let site = native.formal(selected, "site");
    let labeled = native.origins(&[site]);
    Native::assert_origins(
        &labeled,
        rgctl_analysis::call_bindings::ValueRef {
            function: selected,
            expression: raw_inputs[0],
        },
        &[site],
    );
    for (element, expected_base) in [(raw_element, Some(raw.expression)), (cooked, None)] {
        let inputs = facts.expressions[element.expression.0 as usize]
            .inputs
            .slice(&facts.inputs)
            .unwrap();
        assert_eq!(inputs.len(), 2, "element retains receiver and index");
        if let Some(expected_base) = expected_base {
            assert_eq!(inputs[0], expected_base);
        } else {
            Native::assert_origins(
                &labeled,
                rgctl_analysis::call_bindings::ValueRef {
                    function: selected,
                    expression: inputs[0],
                },
                &[site],
            );
        }
        let index = &facts.expressions[inputs[1].0 as usize];
        assert_eq!(
            index.kind,
            rgctl_analysis::operands::ExpressionKind::Literal
        );
        let span = index.span.unwrap();
        assert_eq!(&source[span.start as usize..span.end as usize], "0");
    }
}
// Contract: [L2](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l2)
// Contract: [C12](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c12)
#[test]
fn l2_js_tag_generated_site_raw_and_cooked_roles() {
    template_site_roles("js");
}
#[test]
fn l2_ts_tag_generated_site_raw_and_cooked_roles() {
    template_site_roles("ts");
}

// Contract: [I22](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i22)
// Two captures plus named groups move offset/input/groups into distinct positions.
generated_case!(
    i22_js_named_capture_arity,
    "js",
    "function selected(match,first,second,offset,input,groups,extra){return match;}function run(){return 'ab'.replace(/(a)(?<name>b)/,selected);}",
    "'ab'.replace(/(a)(?<name>b)/,selected)",
    &[
        ("match", ImplicitValue::Unknown),
        ("first", ImplicitValue::Unknown),
        ("second", ImplicitValue::Unknown),
        ("offset", ImplicitValue::Unknown),
        ("groups", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
generated_case!(
    i22_ts_named_capture_arity,
    "ts",
    "function selected(match,first,second,offset,input,groups,extra){return match;}function run(){return 'ab'.replace(/(a)(?<name>b)/,selected);}",
    "'ab'.replace(/(a)(?<name>b)/,selected)",
    &[
        ("match", ImplicitValue::Unknown),
        ("first", ImplicitValue::Unknown),
        ("second", ImplicitValue::Unknown),
        ("offset", ImplicitValue::Unknown),
        ("groups", ImplicitValue::Unknown),
        ("extra", ImplicitValue::Undefined)
    ]
);
