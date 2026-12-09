//! Actual/formal dependencies of library-selected source implementations.
use super::flow_support::Native;
use rgctl_graph::schema::NodeType;
fn roles(ext: &str, source: &str, seeds: &[(&str, &str)], expected: &[(&str, &str, &[usize])]) {
    let native = Native::build(ext, source);
    let file = format!("case.{ext}");
    let module = native
        .graph
        .nodes
        .iter()
        .find(|node| {
            node.node_type == NodeType::File
                && node.file_path.as_deref() == native.graph.root.join(&file).to_str()
        })
        .unwrap()
        .id;
    let seeds: Vec<_> = seeds
        .iter()
        .map(|(owner, text)| {
            native.expression(
                if *owner == "module" {
                    module
                } else {
                    native.function(&file, owner)
                },
                text,
            )
        })
        .collect();
    let query = native.origins(&seeds);
    for (owner, formal, indices) in expected {
        let expected: Vec<_> = indices.iter().map(|&i| seeds[i]).collect();
        let permitted =
            if source.contains("Map.prototype.set=") && matches!(*formal, "key" | "value") {
                seeds[..2].to_vec()
            } else {
                expected.clone()
            };
        // Constructor-entry projection may conservatively merge key/value.
        Native::assert_origin_bounds(
            &query,
            native.formal(native.function(&file, owner), formal),
            &expected,
            &permitted,
        );
    }
}
macro_rules! role_case {
    ($name:ident,$ext:literal,$source:literal,$seeds:expr,$expected:expr) => {
        #[test]
        fn $name() {
            roles($ext, $source, $seeds, $expected);
        }
    };
}

// Contract: [I7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i7)
role_case!(
    i7_js_assign_setter_input_and_receiver,
    "js",
    "const target={set slot(value){void this;}};const source={get slot(){return actual;}};const actual={actual:1};function run(){return Object.assign(target,source);}",
    &[
        ("module", "{actual:1}"),
        ("module", "{set slot(value){void this;}}")
    ],
    &[("set slot", "value", &[0]), ("set slot", "this", &[1])]
);
role_case!(
    i7_ts_assign_setter_input_and_receiver,
    "ts",
    "const target={set slot(value){void this;}};const source={get slot(){return actual;}};const actual={actual:1};function run(){return Object.assign(target,source);}",
    &[
        ("module", "{actual:1}"),
        ("module", "{set slot(value){void this;}}")
    ],
    &[("set slot", "value", &[0]), ("set slot", "this", &[1])]
);

// Contract: [I12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
role_case!(
    i12_js_object_group_element_argument,
    "js",
    "function selected(element,index){return \"slot\";}function run(){const actual={actual:1};return Object.groupBy([actual],selected);}",
    &[("function run", "{actual:1}")],
    &[("function selected", "element", &[0])]
);
role_case!(
    i12_ts_object_group_element_argument,
    "ts",
    "function selected(element,index){return \"slot\";}function run(){const actual={actual:1};return Object.groupBy([actual],selected);}",
    &[("function run", "{actual:1}")],
    &[("function selected", "element", &[0])]
);

// Contract: [I12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i12)
role_case!(
    i12_js_map_group_element_argument,
    "js",
    "function selected(element,index){return 1;}function run(){const actual={actual:1};return Map.groupBy([actual],selected);}",
    &[("function run", "{actual:1}")],
    &[("function selected", "element", &[0])]
);
role_case!(
    i12_ts_map_group_element_argument,
    "ts",
    "function selected(element,index){return 1;}function run(){const actual={actual:1};return Map.groupBy([actual],selected);}",
    &[("function run", "{actual:1}")],
    &[("function selected", "element", &[0])]
);

// Contract: [I22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i22)
role_case!(
    i22_js_replace_original_input_to_callback,
    "js",
    "function selected(match,offset,input){return match;}function run(){const text=\"abc\";return text.replace(/b/,selected);}",
    &[("function run", "\"abc\"")],
    &[("function selected", "input", &[0])]
);
role_case!(
    i22_ts_replace_original_input_to_callback,
    "ts",
    "function selected(match,offset,input){return match;}function run(){const text=\"abc\";return text.replace(/b/,selected);}",
    &[("function run", "\"abc\"")],
    &[("function selected", "input", &[0])]
);

// Contract: [I41](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i41)
role_case!(
    i41_js_map_constructor_adder_key_value_this,
    "js",
    "Map.prototype.set=function selected(key,value){void this;return this;};function run(){const key={key:1};const value={value:2};return new Map([[key,value]]);}",
    &[
        ("function run", "{key:1}"),
        ("function run", "{value:2}"),
        ("function run", "new Map([[key,value]])")
    ],
    &[
        ("function selected", "key", &[0]),
        ("function selected", "value", &[1]),
        ("function selected", "this", &[2])
    ]
);
role_case!(
    i41_ts_map_constructor_adder_key_value_this,
    "ts",
    "Map.prototype.set=function selected(key,value){void this;return this;};function run(){const key={key:1};const value={value:2};return new Map([[key,value]]);}",
    &[
        ("function run", "{key:1}"),
        ("function run", "{value:2}"),
        ("function run", "new Map([[key,value]])")
    ],
    &[
        ("function selected", "key", &[0]),
        ("function selected", "value", &[1]),
        ("function selected", "this", &[2])
    ]
);

// Contract: [I42](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i42)
role_case!(
    i42_js_set_constructor_adder_value_this,
    "js",
    "Set.prototype.add=function selected(value){void this;return this;};function run(){const value={value:1};return new Set([value]);}",
    &[
        ("function run", "{value:1}"),
        ("function run", "new Set([value])")
    ],
    &[
        ("function selected", "value", &[0]),
        ("function selected", "this", &[1])
    ]
);
role_case!(
    i42_ts_set_constructor_adder_value_this,
    "ts",
    "Set.prototype.add=function selected(value){void this;return this;};function run(){const value={value:1};return new Set([value]);}",
    &[
        ("function run", "{value:1}"),
        ("function run", "new Set([value])")
    ],
    &[
        ("function selected", "value", &[0]),
        ("function selected", "this", &[1])
    ]
);

// Contract: [I60](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i60)
role_case!(
    i60_js_thenable_observer_receiver,
    "js",
    "function selected(resolve,reject){void this;}function run(){const value={then:selected};return Promise.resolve(value);}",
    &[("function run", "{then:selected}")],
    &[("function selected", "this", &[0])]
);
role_case!(
    i60_ts_thenable_observer_receiver,
    "ts",
    "function selected(resolve,reject){void this;}function run(){const value={then:selected};return Promise.resolve(value);}",
    &[("function run", "{then:selected}")],
    &[("function selected", "this", &[0])]
);

// Contract: [I64](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i64)
role_case!(
    i64_js_promise_try_callback_supplied_actual,
    "js",
    "function selected(value){return value;}function run(){const actual={actual:1};return Promise.try(selected,actual);}",
    &[("function run", "{actual:1}")],
    &[("function selected", "value", &[0])]
);
role_case!(
    i64_ts_promise_try_callback_supplied_actual,
    "ts",
    "function selected(value){return value;}function run(){const actual={actual:1};return Promise.try(selected,actual);}",
    &[("function run", "{actual:1}")],
    &[("function selected", "value", &[0])]
);

// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
role_case!(
    i68_js_reflect_get_receiver_result,
    "js",
    "const object={get slot(){return this;}};function run(){const actual={actual:1};return Reflect.get(object,\"slot\",actual);}",
    &[("function run", "{actual:1}")],
    &[("get slot", "this", &[0])]
);
role_case!(
    i68_ts_reflect_get_receiver_result,
    "ts",
    "const object={get slot(){return this;}};function run(){const actual={actual:1};return Reflect.get(object,\"slot\",actual);}",
    &[("function run", "{actual:1}")],
    &[("get slot", "this", &[0])]
);

// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
role_case!(
    i68_js_reflect_set_receiver_value,
    "js",
    "const object={set slot(value){void this;}};function run(){const actual={actual:1};const receiver={receiver:2};return Reflect.set(object,\"slot\",actual,receiver);}",
    &[
        ("function run", "{actual:1}"),
        ("function run", "{receiver:2}")
    ],
    &[("set slot", "value", &[0]), ("set slot", "this", &[1])]
);
role_case!(
    i68_ts_reflect_set_receiver_value,
    "ts",
    "const object={set slot(value){void this;}};function run(){const actual={actual:1};const receiver={receiver:2};return Reflect.set(object,\"slot\",actual,receiver);}",
    &[
        ("function run", "{actual:1}"),
        ("function run", "{receiver:2}")
    ],
    &[("set slot", "value", &[0]), ("set slot", "this", &[1])]
);

// Contract: [I72](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i72)
role_case!(
    i72_js_generic_catch_handler_and_receiver,
    "js",
    "const receiver={then:function selected(onFulfilled,onRejected){void this;return onRejected;}};function rejected(reason){}function run(){return Promise.prototype.catch.call(receiver,rejected);}",
    &[
        (
            "module",
            "{then:function selected(onFulfilled,onRejected){void this;return onRejected;}}"
        ),
        ("function run", "rejected")
    ],
    &[
        ("function selected", "this", &[0]),
        ("function selected", "onRejected", &[1])
    ]
);
role_case!(
    i72_ts_generic_catch_handler_and_receiver,
    "ts",
    "const receiver={then:function selected(onFulfilled,onRejected){void this;return onRejected;}};function rejected(reason){}function run(){return Promise.prototype.catch.call(receiver,rejected);}",
    &[
        (
            "module",
            "{then:function selected(onFulfilled,onRejected){void this;return onRejected;}}"
        ),
        ("function run", "rejected")
    ],
    &[
        ("function selected", "this", &[0]),
        ("function selected", "onRejected", &[1])
    ]
);

fn comparator_elements(ext: &str, copy: bool) {
    let initial = "[first,second]";
    let method = if copy { "toSorted" } else { "sort" };
    let source = format!(
        "function selected(left,right){{return 0;}}function run(){{const first={{first:1}};const second={{second:2}};const input={initial};return input.{method}(selected);}}"
    );
    let native = Native::build(ext, &source);
    let file = format!("case.{ext}");
    let run = native.function(&file, "function run");
    let callback = native.function(&file, "function selected");
    // No comparison schedule/order is promised. Source object elements are
    // distinct labels; a numeric typed-array comparison uses native elements
    // and is handled by the generated-argument observer rather than these labels.
    let first = native.expression(run, "{first:1}");
    let second = native.expression(run, "{second:2}");
    let query = native.origins(&[first, second]);
    let allowed = std::collections::BTreeSet::from([
        (first.function, first.expression.0),
        (second.function, second.expression.0),
    ]);
    let left = query.labeled_origins(native.formal(callback, "left"));
    let right = query.labeled_origins(native.formal(callback, "right"));
    assert!(!left.is_empty() && !right.is_empty());
    assert!(left.is_subset(&allowed) && right.is_subset(&allowed));
    assert_eq!(
        left.union(&right)
            .copied()
            .collect::<std::collections::BTreeSet<_>>(),
        allowed,
        "both input elements contribute, without imposing comparison order"
    );
}
// Contract: [I33](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i33)
#[test]
fn i33_js_sort_comparator_element_roles() {
    comparator_elements("js", false);
}
#[test]
fn i33_ts_sort_comparator_element_roles() {
    comparator_elements("ts", false);
}
#[test]
fn i33_js_to_sorted_comparator_element_roles() {
    comparator_elements("js", true);
}
#[test]
fn i33_ts_to_sorted_comparator_element_roles() {
    comparator_elements("ts", true);
}

// Contract: [I24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i24)
role_case!(
    i24_js_custom_exec_input_receiver,
    "js",
    "const regex={exec:function selected(input){void this;return null;}};function run(){const text='x';return RegExp.prototype.test.call(regex,text);}",
    &[
        (
            "module",
            "{exec:function selected(input){void this;return null;}}"
        ),
        ("function run", "'x'")
    ],
    &[
        ("function selected", "this", &[0]),
        ("function selected", "input", &[1])
    ]
);
role_case!(
    i24_ts_custom_exec_input_receiver,
    "ts",
    "const regex={exec:function selected(input){void this;return null;}};function run(){const text='x';return RegExp.prototype.test.call(regex,text);}",
    &[
        (
            "module",
            "{exec:function selected(input){void this;return null;}}"
        ),
        ("function run", "'x'")
    ],
    &[
        ("function selected", "this", &[0]),
        ("function selected", "input", &[1])
    ]
);

// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
// subarray species receives the actual original buffer, not a view or length.
role_case!(
    i40_js_subarray_species_actual_buffer,
    "js",
    "function Made(buffer,offset,length){return new Uint8Array(buffer,offset,length);}function run(){const buffer=new ArrayBuffer(8);const input=new Uint8Array(buffer);input.constructor={[Symbol.species]:Made};return input.subarray(0);}",
    &[("function run", "new ArrayBuffer(8)")],
    &[("function Made", "buffer", &[0])]
);
role_case!(
    i40_ts_subarray_species_actual_buffer,
    "ts",
    "function Made(buffer,offset,length){return new Uint8Array(buffer,offset,length);}function run(){const buffer=new ArrayBuffer(8);const input=new Uint8Array(buffer);input.constructor={[Symbol.species]:Made};return input.subarray(0);}",
    &[("function run", "new ArrayBuffer(8)")],
    &[("function Made", "buffer", &[0])]
);

// Contract: [I22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i22)
role_case!(
    i22_js_named_capture_original_input_position,
    "js",
    "function selected(match,first,second,offset,input,groups,extra){return match;}function run(){const text='ab';return text.replace(/(a)(?<name>b)/,selected);}",
    &[("function run", "'ab'")],
    &[("function selected", "input", &[0])]
);
role_case!(
    i22_ts_named_capture_original_input_position,
    "ts",
    "function selected(match,first,second,offset,input,groups,extra){return match;}function run(){const text='ab';return text.replace(/(a)(?<name>b)/,selected);}",
    &[("function run", "'ab'")],
    &[("function selected", "input", &[0])]
);
