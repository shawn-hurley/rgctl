//! Standard APIs expose source-visible hooks through potential call topology.
//! These cases test selected hooks and exclusions only; ordering, storage, result
//! values, deferred execution and error completions require procedural evidence.
use super::support::Graph;
use rgctl_graph::schema::EdgeType;
pub(super) fn hooks(ext: &str, setup: &str, expression: &str, api: &str, expected: &[&str]) {
    let file = format!("case.{ext}");
    let source = format!("{setup} function run(){{return {expression};}}");
    let graph = Graph::build(&[(&file, &source)]);
    let standard = graph.standard(api);
    let run = graph.declaration(&file, "function run");
    if expression.contains(".call(") {
        // Borrowed intrinsic calls may normalize directly or retain a typed
        // Function.call adapter. Either path must reach this actual API; no
        // unrelated caller target is accepted as an adapter.
        let adapters: std::collections::BTreeSet<_> = graph
            .nodes
            .iter()
            .filter(|node| {
                node.qualified_name.as_deref() == Some("Function.prototype.call")
                    && node
                        .file_path
                        .as_deref()
                        .is_some_and(|path| path.starts_with("<ecmascript:"))
            })
            .map(|node| node.id)
            .collect();
        let direct: std::collections::BTreeSet<_> = graph
            .edges
            .iter()
            .filter(|edge| edge.edge_type == EdgeType::Calls && edge.from == run.id)
            .map(|edge| edge.to)
            .collect();
        assert!(
            direct
                .iter()
                .all(|id| *id == standard.id || adapters.contains(id)),
            "borrowed API caller has no unrelated targets"
        );
        assert!(
            direct.contains(&standard.id)
                || direct.iter().any(|adapter| adapters.contains(adapter)
                    && graph
                        .edges
                        .iter()
                        .any(|edge| edge.edge_type == EdgeType::Calls
                            && edge.from == *adapter
                            && edge.to == standard.id)),
            "actual borrowed API is reachable directly or through the observed adapter"
        );
    } else {
        graph.calls(run, &[standard]);
    }
    let targets: Vec<_> = expected
        .iter()
        .map(|marker| graph.declaration(&file, marker))
        .collect();
    graph.source_calls(standard, &targets);
}
macro_rules! hook_case {
    ($js:ident,$ts:ident,$setup:expr,$expression:expr,$api:expr,$expected:expr) => {
        #[test]
        fn $js() {
            super::builtin_hooks::hooks("js", $setup, $expression, $api, $expected);
        }
        #[test]
        fn $ts() {
            super::builtin_hooks::hooks("ts", $setup, $expression, $api, $expected);
        }
    };
}
pub(super) use hook_case;
// Contract: [I7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i7)
// Layer: base API/hook endpoints. Assign reads an enumerable source getter and
// writes through an existing target setter; it does not copy accessor descriptors.
hook_case!(
    i7_js_assign_getter_and_setter,
    i7_ts_assign_getter_and_setter,
    "const source={get value(){return 1;}};const target={set value(v){}};",
    "Object.assign(target,source)",
    "Object.assign",
    &["get value", "set value"]
);
// Contract: [I7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i7)
// A non-enumerable source getter is excluded even though it is an own property.
hook_case!(
    i7_js_assign_excludes_non_enumerable,
    i7_ts_assign_excludes_non_enumerable,
    "const source={};Object.defineProperty(source,'value',{enumerable:false,get:function hidden(){return 1;}});",
    "Object.assign({},source)",
    "Object.assign",
    &[]
);
// Contract: [I7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i7)
// Enumerable symbol-keyed properties participate; string-only enumeration is insufficient.
hook_case!(
    i7_js_assign_symbol_getter,
    i7_ts_assign_symbol_getter,
    "const key=Symbol('value');const source={get [key](){return 1;}};",
    "Object.assign({},source)",
    "Object.assign",
    &["get [key]"]
);
// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
// Querying descriptors or keys does not execute an ordinary property's getter.
hook_case!(
    i10_js_descriptor_does_not_read_getter,
    i10_ts_descriptor_does_not_read_getter,
    "const source={get value(){return 1;}};",
    "Object.getOwnPropertyDescriptor(source,'value')",
    "Object.getOwnPropertyDescriptor",
    &[]
);
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
hook_case!(
    i10_js_keys_do_not_read_getter,
    i10_ts_keys_do_not_read_getter,
    "const source={get value(){return 1;}};",
    "Object.keys(source)",
    "Object.keys",
    &[]
);
// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
hook_case!(
    i10_js_values_read_getter,
    i10_ts_values_read_getter,
    "const source={get value(){return 1;}};",
    "Object.values(source)",
    "Object.values",
    &["get value"]
);
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
hook_case!(
    i10_js_entries_read_getter,
    i10_ts_entries_read_getter,
    "const source={get value(){return 1;}};",
    "Object.entries(source)",
    "Object.entries",
    &["get value"]
);
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
// Keys consults ownKeys/descriptors but not the property's value getter.
hook_case!(
    i10_js_keys_proxy_operations,
    i10_ts_keys_proxy_operations,
    "const source=new Proxy({value:1},{ownKeys:function keys(){return ['value'];},getOwnPropertyDescriptor:function descriptor(){return {enumerable:true,configurable:true,value:1};},get:function getValue(){return 1;}});",
    "Object.keys(source)",
    "Object.keys",
    &["function keys", "function descriptor"]
);
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
// Object.prototype.toString reads Symbol.toStringTag; equal-named data is not a hook.
hook_case!(
    i13_js_object_to_string_tag_getter,
    i13_ts_object_to_string_tag_getter,
    "const source={get [Symbol.toStringTag](){return 'Custom';}};",
    "source.toString()",
    "Object.prototype.toString",
    &["get [Symbol.toStringTag]"]
);
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
hook_case!(
    i13_js_locale_string_selected_method,
    i13_ts_locale_string_selected_method,
    "const source={toString:function selected(){return 'Custom';}};",
    "source.toLocaleString()",
    "Object.prototype.toLocaleString",
    &["function selected"]
);
// Contract: [I14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i14)
// Inspecting a callable's source does not invoke that callable.
hook_case!(
    i14_js_function_source_is_data,
    i14_ts_function_source_is_data,
    "function selected(){return 1;}",
    "selected.toString()",
    "Function.prototype.toString",
    &[]
);
// Contract: [I17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i17)
// AggregateError consumes its errors iterable without invoking callable elements.
// Iterator results are valid; terminal iteration is possible after the first step.
hook_case!(
    i17_js_aggregate_error_iteration,
    i17_ts_aggregate_error_iteration,
    "function element(){}const errors={[Symbol.iterator]:function iterator(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:element};}};}};",
    "new AggregateError(errors,'message')",
    "AggregateError",
    &["function iterator", "function advance"]
);
// Contract: [I20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i20)
// A generic finite Date.toJSON receiver selects its own toISOString implementation.
hook_case!(
    i20_js_generic_date_json_selected_iso,
    i20_ts_generic_date_json_selected_iso,
    "const source={toJSON:Date.prototype.toJSON,[Symbol.toPrimitive]:function primitive(){return 1;},toISOString:function iso(){return 'value';}};",
    "source.toJSON()",
    "Date.prototype.toJSON",
    &["function primitive", "function iso"]
);
// Contract: [I20](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i20)
// A non-finite numeric primitive returns null before toISOString lookup/invocation.
hook_case!(
    i20_js_nonfinite_date_json_skips_iso,
    i20_ts_nonfinite_date_json_skips_iso,
    "const source={toJSON:Date.prototype.toJSON,[Symbol.toPrimitive]:function primitive(){return NaN;},toISOString:function iso(){return 'value';}};",
    "source.toJSON()",
    "Date.prototype.toJSON",
    &["function primitive"]
);
// Contract: [I26](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i26)
// Array slice consults species and invokes its selected ordinary constructor.
hook_case!(
    i26_js_slice_species_getter_and_constructor,
    i26_ts_slice_species_getter_and_constructor,
    "function Made(length){return [];}const source=[1];source.constructor={get [Symbol.species](){return Made;}};",
    "source.slice()",
    "Array.prototype.slice",
    &["get [Symbol.species]", "function Made"]
);
// Contract: [I26](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i26)
// toReversed creates an ordinary Array and does not consult neighboring species logic.
hook_case!(
    i26_js_copy_reverse_ignores_species,
    i26_ts_copy_reverse_ignores_species,
    "function Made(length){return [];}const source=[1];source.constructor={get [Symbol.species](){return Made;}};",
    "source.toReversed()",
    "Array.prototype.toReversed",
    &[]
);
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Copying reverse reads indexed getters; it neither calls elements nor writes source setters.
hook_case!(
    i36_js_copy_reverse_reads_index,
    i36_ts_copy_reverse_reads_index,
    "const source=[0];Object.defineProperty(source,'0',{get:function read(){return 1;},set:function write(value){}});",
    "source.toReversed()",
    "Array.prototype.toReversed",
    &["function read"]
);
// Contract: [I45](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i45)
// Set union consumes a set-like keys method after size/has method acquisition.
// Its ordinary has method is acquired but not called by this union algorithm.
hook_case!(
    i45_js_set_union_set_like_hooks,
    i45_ts_set_union_set_like_hooks,
    "const source=new Set([1]);const other={get size(){return 1;},has:function contains(value){return true;},keys:function keys(){return [2].values();}};",
    "source.union(other)",
    "Set.prototype.union",
    &["get size", "function keys"]
);
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
// Reflect.get selects a getter; descriptor lookup does not execute that getter.
hook_case!(
    i68_js_reflect_get_invokes_getter,
    i68_ts_reflect_get_invokes_getter,
    "const source={get value(){return 1;}};",
    "Reflect.get(source,'value',{})",
    "Reflect.get",
    &["get value"]
);
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    i68_js_reflect_descriptor_skips_getter,
    i68_ts_reflect_descriptor_skips_getter,
    "const source={get value(){return 1;}};",
    "Reflect.getOwnPropertyDescriptor(source,'value')",
    "Reflect.getOwnPropertyDescriptor",
    &[]
);
// Contract: [I72](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i72)
// Generic catch invokes a selected custom then. Passing a handler does not prove
// that this then calls it; its arbitrary result requires separate value-flow evidence.
hook_case!(
    i72_js_generic_catch_custom_then,
    i72_ts_generic_catch_custom_then,
    "function rejected(reason){}const source={catch:Promise.prototype.catch,then:function chosen(fulfilled,rejected){return 7;}};",
    "source.catch(rejected)",
    "Promise.prototype.catch",
    &["function chosen"]
);
// Contract: [I73](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i73)
// Generic finally can read species then invoke custom then without executing the
// finalizer. The getter returns intrinsic Promise, so no custom constructor is run.
hook_case!(
    i73_js_generic_finally_custom_then,
    i73_ts_generic_finally_custom_then,
    "function finalizer(){}const source={constructor:{get [Symbol.species](){return Promise;}},finally:Promise.prototype.finally,then:function chosen(fulfilled,rejected){return 7;}};",
    "source.finally(finalizer)",
    "Promise.prototype.finally",
    &["get [Symbol.species]", "function chosen"]
);

// Contract: [C17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c17)
// Layer: base API-to-source invocation. Receiver/array-like/result transfer is
// a distinct procedural obligation, not established by these endpoint assertions.
hook_case!(
    c17_js_reflect_apply_selected_target,
    c17_ts_reflect_apply_selected_target,
    "function selected(value){return value;}const receiver={};",
    "Reflect.apply(selected,receiver,[1])",
    "Reflect.apply",
    &["function selected"]
);
// Contract: [C18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c18)
// Executed target and newTarget differ. Merely supplying NewTarget does not run
// its body. NewTarget/prototype/instance transfers remain separate observations.
hook_case!(
    c18_js_reflect_construct_not_new_target_body,
    c18_ts_reflect_construct_not_new_target_body,
    "function Executed(){return {};}function NewTarget(){};",
    "Reflect.construct(Executed,[],NewTarget)",
    "Reflect.construct",
    &["function Executed"]
);
// Contract: [I38](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i38)
// Array.toString delegates to the actual selected join, without consulting
// function-like text returned by it as source code.
hook_case!(
    i38_js_array_string_selected_join,
    i38_ts_array_string_selected_join,
    "const source=[];source.join=function selected(){return 'phantom()';};function phantom(){}",
    "source.toString()",
    "Array.prototype.toString",
    &["function selected"]
);
// Contract: [I38](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i38)
hook_case!(
    i38_js_join_element_conversion,
    i38_ts_join_element_conversion,
    "const source=[{toString:function selected(){return 'value';}}];",
    "source.join(',')",
    "Array.prototype.join",
    &["function selected"]
);
// Contract: [I38](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i38)
hook_case!(
    i38_js_locale_string_element_method,
    i38_ts_locale_string_element_method,
    "const source=[{toLocaleString:function selected(){return 'value';}}];",
    "source.toLocaleString()",
    "Array.prototype.toLocaleString",
    &["function selected"]
);
// Contract: [I41](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i41)
// Map consumes entry iteration; stored callable values are not themselves called.
hook_case!(
    i41_js_map_constructor_iteration_not_value_call,
    i41_ts_map_constructor_iteration_not_value_call,
    "function stored(){}const entries={[Symbol.iterator]:function iterator(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:['key',stored]};}};}};",
    "new Map(entries)",
    "Map",
    &["function iterator", "function advance"]
);
// Contract: [I42](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i42)
hook_case!(
    i42_js_set_constructor_iteration_not_value_call,
    i42_ts_set_constructor_iteration_not_value_call,
    "function stored(){}const values={[Symbol.iterator]:function iterator(){let seen=false;return {next:function advance(){if(seen)return {done:true};seen=true;return {done:false,value:stored};}};}};",
    "new Set(values)",
    "Set",
    &["function iterator", "function advance"]
);
// Contract: [I55](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i55)
// Iterator.from obtains an iterator and its next method without stepping it.
hook_case!(
    i55_js_iterator_from_acquires_without_next,
    i55_ts_iterator_from_acquires_without_next,
    "const iterator={next:function advance(){return {done:true};}};const source={[Symbol.iterator]:function acquire(){return iterator;}};",
    "Iterator.from(source)",
    "Iterator.from",
    &["function acquire"]
);
// Contract: [A5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#a5)
// Layer: normative-optional legacy API hook endpoints. Node22.9 supplies escape;
// ToString invokes a source method, and the resulting encoded text stays data.
hook_case!(
    a5_js_legacy_escape_conversion,
    a5_ts_legacy_escape_conversion,
    "function phantom(){}const source={toString:function selected(){return 'phantom()';}};",
    "escape(source)",
    "escape",
    &["function selected"]
);

// Contract: [O24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o24)
// Contract: [I9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i9)
// Descriptor value/writable reads invoke their source getters, not the function
// stored by the descriptor. No concrete heap-state or failed-write proof claimed.
hook_case!(
    o24_js_descriptor_reads_not_stored_body,
    o24_ts_descriptor_reads_not_stored_body,
    "function stored(){}const target={};const descriptor={get value(){return stored;},get writable(){return false;}};",
    "Object.defineProperty(target,'slot',descriptor)",
    "Object.defineProperty",
    &["get value", "get writable"]
);

// Contract: [I66](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i66)
// Resolve can get/invoke thenable code; reject preserves its argument without
// assimilation. No concrete promise-settlement or scheduling outcome is tested.
hook_case!(
    i66_js_resolve_thenable_getter_and_method,
    i66_ts_resolve_thenable_getter_and_method,
    "const source={get then(){return function chosen(resolve,reject){resolve(1);};},otherwise:function decoy(){}};",
    "Promise.resolve(source)",
    "Promise.resolve",
    &["get then", "function chosen"]
);
// Contract: [I66](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i66)
hook_case!(
    i66_js_reject_does_not_assimilate_thenable,
    i66_ts_reject_does_not_assimilate_thenable,
    "const source={get then(){return function chosen(resolve,reject){resolve(1);};},otherwise:function decoy(){}};",
    "Promise.reject(source)",
    "Promise.reject",
    &[]
);
