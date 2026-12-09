//! Source-visible iterator protocol hooks on normal and abrupt paths.
//! These endpoint assertions do not claim an engine CFG or concrete execution count.
use super::support::dual_case;

// Contract: [F24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f24)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    f24_js_body_throw_closes,
    f24_ts_body_throw_closes,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {done:false,value:1};},return:function close(){return {done:true};}};}};function run(reason){for(const value of source){throw reason;}}",
    &[(
        "function run",
        &["function acquire", "function advance", "function close"]
    )]
);

// Contract: [F24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f24)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    f24_js_next_throw_does_not_close,
    f24_ts_next_throw_does_not_close,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){throw 1;},return:function close(){return {done:true};}};}};function run(){for(const value of source){}}",
    &[("function run", &["function acquire", "function advance"])]
);

// Contract: [F24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f24)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    f24_js_value_throw_does_not_close,
    f24_ts_value_throw_does_not_close,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {done:false,get value(){throw 1;}};},return:function close(){return {done:true};}};}};function run(){for(const value of source){}}",
    &[(
        "function run",
        &["function acquire", "function advance", "get value"]
    )]
);

// Contract: [F24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f24)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    f24_js_done_true_does_not_read_value,
    f24_ts_done_true_does_not_read_value,
    "const source={[Symbol.iterator]:function acquire(){return {next:function advance(){return {get done(){return true;},get value(){throw 1;}};},return:function close(){return {done:true};}};}};function run(){for(const value of source){}}",
    &[(
        "function run",
        &["function acquire", "function advance", "get done"]
    )]
);

// Contract: [F24](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f24)
// Contract: [I54](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i54)
dual_case!(
    f24_js_next_getter_returns_actual_method,
    f24_ts_next_getter_returns_actual_method,
    "function step(){return {done:true};}function next(){}const source={[Symbol.iterator]:function acquire(){return {get next(){return step;},return:function close(){return {done:true};}};}};function run(){for(const value of source){}}",
    &[(
        "function run",
        &["function acquire", "get next", "function step"]
    )]
);
