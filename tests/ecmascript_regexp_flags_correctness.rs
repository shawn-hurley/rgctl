//! Source-visible nested reads in the intrinsic RegExp flags getter.
use support::Graph;
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;

fn flags_case(ext: &str, throws: bool) {
    let setup = if throws {
        r#"const regex=/x/g;Object.defineProperties(regex,{hasIndices:{get:function firstFlag(){return false;}},global:{get:function throwingGlobal(){throw 1;}},ignoreCase:{get:function unusedLaterFlag(){return false;}}});regex[Symbol.matchAll]=function unusedHook(){return [];};"#
    } else {
        r#"const regex=/x/g;Object.defineProperties(regex,{hasIndices:{get:function firstFlag(){return false;}},global:{get:function noGlobal(){return false;}},ignoreCase:{get:function laterFlag(){return false;}}});regex[Symbol.matchAll]=function unusedHook(){return [];};"#
    };
    let expected: &[&str] = if throws {
        &["function firstFlag", "function throwingGlobal"]
    } else {
        &[
            "function firstFlag",
            "function noGlobal",
            "function laterFlag",
        ]
    };
    let file = format!("case.{ext}");
    let source = format!("{setup}function run(){{return \"x\".matchAll(regex);}}");
    let graph = Graph::build(&[(&file, &source)]);
    let api = graph.standard("String.prototype.matchAll");
    graph.calls(graph.declaration(&file, "function run"), &[api]);
    let expected: Vec<_> = expected
        .iter()
        .map(|marker| graph.declaration(&file, marker))
        .collect();
    graph.source_calls(api, &expected);
}
// Contracts: [I23](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23), [I3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3).
// The default flags accessor reads overridden flag bits. The resulting flags
// omit g, so validation rejects the regex before selecting its custom hook.
#[test]
fn i23_js_match_all_default_flags_reads_overridden_bits() {
    flags_case("js", false);
}
#[test]
fn i23_ts_match_all_default_flags_reads_overridden_bits() {
    flags_case("ts", false);
}
// Contracts: [I23](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23), [I3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3).
// A flag getter throw preserves its earlier reads and suppresses later reads
// and hook selection. No runtime matching or generated string value is assumed.
#[test]
fn i23_js_match_all_flag_throw_stops_later_bits_and_hook() {
    flags_case("js", true);
}
#[test]
fn i23_ts_match_all_flag_throw_stops_later_bits_and_hook() {
    flags_case("ts", true);
}
