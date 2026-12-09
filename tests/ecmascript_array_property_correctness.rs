//! I21: String.raw reads and converts literal-array elements through ordinary properties.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use support::Graph;

fn raw_array(ext: &str, proxy: bool) {
    let file = format!("case.{ext}");
    let setup = "const raw=[{toString:function conversion(){return 'x';},valueOf:function wrong(){return 'bad';}}];";
    let source = if proxy {
        format!(
            "{setup}function fetch(){{return raw;}}const template=new Proxy({{}},{{get:fetch}});function run(){{return String.raw(template);}}"
        )
    } else {
        format!("{setup}function run(){{return String.raw({{raw}});}}")
    };
    let graph = Graph::build(&[(&file, &source)]);
    let mut expected = vec![graph.declaration(&file, "function conversion")];
    if proxy {
        expected.push(graph.declaration(&file, "function fetch"));
    }
    graph.source_calls(graph.standard("String.raw"), &expected);
}

// Contract: [I21](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
#[test]
fn i21_js_raw_literal_array_element_conversion() {
    raw_array("js", false);
}
// Contract: [I21](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
#[test]
fn i21_ts_raw_literal_array_element_conversion() {
    raw_array("ts", false);
}
// Contract: [I21](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
#[test]
fn i21_js_proxy_raw_literal_array_element_conversion() {
    raw_array("js", true);
}
// Contract: [I21](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
#[test]
fn i21_ts_proxy_raw_literal_array_element_conversion() {
    raw_array("ts", true);
}
