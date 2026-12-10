//! Composed source hooks and guards differ from individual primitive operations.
use super::{builtin_hooks::hook_case, flow_support::flow_case, support::dual_case};

// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
hook_case!(
    i10_js_freeze_composed_proxy_hooks,
    i10_ts_freeze_composed_proxy_hooks,
    "const target={value:1};const proxy=new Proxy(target,{preventExtensions:function prevent(t){Object.preventExtensions(t);return true;},ownKeys:function keys(){return ['value'];},getOwnPropertyDescriptor:function descriptor(t,k){return Reflect.getOwnPropertyDescriptor(t,k);},defineProperty:function define(t,k,d){return Reflect.defineProperty(t,k,d);},get:function unused(){return 1;}});",
    "Object.freeze(proxy)",
    "Object.freeze",
    &[
        "function prevent",
        "function keys",
        "function descriptor",
        "function define"
    ]
);

// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
hook_case!(
    i10_js_is_frozen_inspection_not_mutation,
    i10_ts_is_frozen_inspection_not_mutation,
    "const target=Object.freeze({value:1});const proxy=new Proxy(target,{isExtensible:function extensible(t){return Reflect.isExtensible(t);},ownKeys:function keys(){return ['value'];},getOwnPropertyDescriptor:function descriptor(t,k){return Reflect.getOwnPropertyDescriptor(t,k);},defineProperty:function unusedDefine(){return true;},get:function unusedGet(){return 1;}});",
    "Object.isFrozen(proxy)",
    "Object.isFrozen",
    &[
        "function extensible",
        "function keys",
        "function descriptor"
    ]
);

// Contract: [I11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i11)
hook_case!(
    i11_js_entry_getters_and_key_conversion,
    i11_ts_entry_getters_and_key_conversion,
    "function stored(){}const key={[Symbol.toPrimitive]:function convert(){return 'slot';}};const entry={get 0(){return key;},get 1(){return stored;}};",
    "Object.fromEntries([entry])",
    "Object.fromEntries",
    &["get 0", "get 1", "function convert"]
);

// Contract: [I11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i11)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
hook_case!(
    i11_js_primitive_entry_abrupt_close,
    i11_ts_primitive_entry_abrupt_close,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {done:false,value:1};},return:function close(){return {done:true};}};}};",
    "Object.fromEntries(source)",
    "Object.fromEntries",
    &["function acquire", "function advance", "function close"]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Custom constructor, resolve selection and thenable hooks; no settlement/winner proof.
hook_case!(
    i63_js_all_constructor_resolve_then_hooks,
    i63_ts_all_constructor_resolve_then_hooks,
    "function observe(resolve,reject){resolve(1);}function convert(value){return {get then(){return observe;}};}class Maker extends Promise{constructor(executor){super(executor);}static get resolve(){return convert;}}",
    "Maker.all([1])",
    "Promise.all",
    &[
        "constructor(executor)",
        "get resolve",
        "function convert",
        "get then",
        "function observe"
    ]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Custom constructor, resolve selection and thenable hooks; no settlement/winner proof.
hook_case!(
    i63_js_all_settled_constructor_resolve_then_hooks,
    i63_ts_all_settled_constructor_resolve_then_hooks,
    "function observe(resolve,reject){resolve(1);}function convert(value){return {get then(){return observe;}};}class Maker extends Promise{constructor(executor){super(executor);}static get resolve(){return convert;}}",
    "Maker.allSettled([1])",
    "Promise.allSettled",
    &[
        "constructor(executor)",
        "get resolve",
        "function convert",
        "get then",
        "function observe"
    ]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Custom constructor, resolve selection and thenable hooks; no settlement/winner proof.
hook_case!(
    i63_js_any_constructor_resolve_then_hooks,
    i63_ts_any_constructor_resolve_then_hooks,
    "function observe(resolve,reject){resolve(1);}function convert(value){return {get then(){return observe;}};}class Maker extends Promise{constructor(executor){super(executor);}static get resolve(){return convert;}}",
    "Maker.any([1])",
    "Promise.any",
    &[
        "constructor(executor)",
        "get resolve",
        "function convert",
        "get then",
        "function observe"
    ]
);

// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
// Custom constructor, resolve selection and thenable hooks; no settlement/winner proof.
hook_case!(
    i63_js_race_constructor_resolve_then_hooks,
    i63_ts_race_constructor_resolve_then_hooks,
    "function observe(resolve,reject){resolve(1);}function convert(value){return {get then(){return observe;}};}class Maker extends Promise{constructor(executor){super(executor);}static get resolve(){return convert;}}",
    "Maker.race([1])",
    "Promise.race",
    &[
        "constructor(executor)",
        "get resolve",
        "function convert",
        "get then",
        "function observe"
    ]
);

// Contract: [I15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i15)
// I2 topology: the caller invokes Symbol, which invokes the source conversion hook.
fn symbol_call_converts_description(ext: &str) {
    let file = format!("case.{ext}");
    let source = "const description={toString:function convert(){return 'value';}};function run(){return Symbol(description);}";
    let graph = super::support::Graph::build(&[(&file, source)]);
    let symbol = graph.standard("Symbol");
    graph.calls(graph.declaration(&file, "function run"), &[symbol]);
    graph.source_calls(symbol, &[graph.declaration(&file, "function convert")]);
}
#[test]
fn i15_js_symbol_call_converts_description() {
    symbol_call_converts_description("js");
}
#[test]
fn i15_ts_symbol_call_converts_description() {
    symbol_call_converts_description("ts");
}

// Contract: [I15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i15)
// Direct source hook eligibility; engine API endpoints are covered by selector witnesses.
dual_case!(
    i15_js_symbol_new_rejects_before_coercion,
    i15_ts_symbol_new_rejects_before_coercion,
    "const description={toString:function unused(){return 'value';}};function run(){return new Symbol(description);}",
    &[("function run", &[])]
);

// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
// Direct source hook eligibility; engine API endpoints are covered by selector witnesses.
dual_case!(
    i25_js_regexp_escape_rejects_without_coercion,
    i25_ts_regexp_escape_rejects_without_coercion,
    "const text={toString:function unused(){return 'value';}};function run(){return RegExp.escape(text);}",
    &[("function run", &[])]
);

// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
// I2 topology: getInt16 converts its offset; endian truthiness invokes no hooks.
fn dataview_offset_not_endian_coercion(ext: &str) {
    let file = format!("case.{ext}");
    let source = "const offset={valueOf:function convertOffset(){return 0;}};const endian={valueOf:function unusedEndian(){return 1;},toString:function unusedString(){return 'value';}};const view=new DataView(new ArrayBuffer(8));function run(){return view.getInt16(offset,endian);}";
    let graph = super::support::Graph::build(&[(&file, source)]);
    let get_int16 = graph.standard("DataView.prototype.getInt16");
    graph.calls(graph.declaration(&file, "function run"), &[get_int16]);
    graph.source_calls(
        get_int16,
        &[graph.declaration(&file, "function convertOffset")],
    );
}
#[test]
fn i48_js_dataview_offset_not_endian_coercion() {
    dataview_offset_not_endian_coercion("js");
}
#[test]
fn i48_ts_dataview_offset_not_endian_coercion() {
    dataview_offset_not_endian_coercion("ts");
}

// Contract: [I61](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i61)
// Layer: actual source reaction/replacer value flow, no queue/settlement execution.
flow_case!(
    i61_js_fulfilled_input_to_reaction_call,
    i61_ts_fulfilled_input_to_reaction_call,
    "function chosen(){}function fulfilled(value){return value();}function run(){return Promise.resolve(chosen).then(fulfilled);}",
    &[("function fulfilled", "value()", &["function chosen"])]
);

// Contract: [I61](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i61)
// Layer: actual source reaction/replacer value flow, no queue/settlement execution.
flow_case!(
    i61_js_reaction_result_to_awaited_value,
    i61_ts_reaction_result_to_awaited_value,
    "function original(){}function replacement(){}function fulfilled(value){return replacement;}async function run(){const held=await Promise.resolve(original).then(fulfilled);return held();}",
    &[("function run", "held()", &["function replacement"])]
);

// Contract: [I62](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i62)
// Layer: actual source reaction/replacer value flow, no queue/settlement execution.
flow_case!(
    i62_js_finally_keeps_original_fulfilled_value,
    i62_ts_finally_keeps_original_fulfilled_value,
    "function original(){}function replacement(){}function finalizer(){return replacement;}async function run(){const held=await Promise.resolve(original).finally(finalizer);return held();}",
    &[("function run", "held()", &["function original"])]
);

// Contract: [I62](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i62)
// Layer: actual source reaction/replacer value flow, no queue/settlement execution.
flow_case!(
    i62_js_finally_no_settlement_argument_uses_default,
    i62_ts_finally_no_settlement_argument_uses_default,
    "function original(){}function fallback(){}function finalizer(value=fallback){value();}function run(){return Promise.resolve(original).finally(finalizer);}",
    &[("function finalizer", "value()", &["function fallback"])]
);

// Contract: [I51](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i51)
// Layer: actual source reaction/replacer value flow, no queue/settlement execution.
flow_case!(
    i51_js_json_replacer_receives_source_callable_value,
    i51_ts_json_replacer_receives_source_callable_value,
    "function chosen(){}function replacer(key,value){if(typeof value==='function'){value();return 0;}return value;}function run(){return JSON.stringify({slot:chosen},replacer);}",
    &[("function replacer", "value()", &["function chosen"])]
);
