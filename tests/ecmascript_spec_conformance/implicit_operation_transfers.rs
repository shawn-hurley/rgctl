//! Actual source arguments/receivers of implicit standard-library operations.
use super::flow_support::Native;
use rgctl_graph::schema::NodeType;
fn module(native: &Native, file: &str) -> uuid::Uuid {
    native
        .graph
        .nodes
        .iter()
        .find(|n| {
            n.node_type == NodeType::File
                && n.file_path.as_deref() == native.graph.root.join(file).to_str()
        })
        .unwrap()
        .id
}
fn collection_callback(ext: &str, map: bool) {
    let construct = if map {
        "new Map([[key,value]])"
    } else {
        "new Set([value])"
    };
    let source = format!(
        "const key={{key:1}};const value={{value:2}};const receiver={{receiver:3}};const collection={construct};function selected(first,second,owner){{void this;}}function run(){{collection.forEach(selected,receiver);}}"
    );
    let file = format!("case.{ext}");
    let native = Native::build(ext, &source);
    let owner = module(&native, &file);
    let callback = native.function(&file, "function selected");
    let key = native.expression(owner, "{key:1}");
    let value = native.expression(owner, "{value:2}");
    let receiver = native.expression(owner, "{receiver:3}");
    let collection = native.expression(owner, construct);
    let query = native.origins(&[key, value, receiver, collection]);
    Native::assert_origins(&query, native.formal(callback, "first"), &[value]);
    Native::assert_origins(
        &query,
        native.formal(callback, "second"),
        &[if map { key } else { value }],
    );
    Native::assert_origins(&query, native.formal(callback, "owner"), &[collection]);
    Native::assert_origins(&query, native.formal(callback, "this"), &[receiver]);
}
fn proxy_get_arguments(ext: &str) {
    let source = "const target={target:1};const handler={get:function getTrap(object,key,receiver){void this;return 0;}};const proxy=new Proxy(target,handler);function run(){const key='value';return proxy[key];}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let owner = module(&native, &file);
    let run = native.function(&file, "function run");
    let trap = native.function(&file, "function getTrap");
    let target = native.expression(owner, "{target:1}");
    let handler = native.expression(
        owner,
        "{get:function getTrap(object,key,receiver){void this;return 0;}}",
    );
    let proxy = native.expression(owner, "new Proxy(target,handler)");
    let key = native.expression(run, "'value'");
    let query = native.origins(&[target, handler, proxy, key]);
    Native::assert_origins(&query, native.formal(trap, "object"), &[target]);
    Native::assert_origins(&query, native.formal(trap, "key"), &[key]);
    Native::assert_origins(&query, native.formal(trap, "receiver"), &[proxy]);
    Native::assert_origins(&query, native.formal(trap, "this"), &[handler]);
}

// Contract: [I44](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i44)
// Layer: actual callback value/key/owner/receiver origins; Set duplicates value.
#[test]
fn i44_js_set_callback_formal_roles() {
    collection_callback("js", false);
}

// Contract: [I44](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i44)
// Layer: actual callback value/key/owner/receiver origins; Set duplicates value.
#[test]
fn i44_js_map_callback_formal_roles() {
    collection_callback("js", true);
}

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Layer: handler this and get target/key/receiver source-origin roles.
#[test]
fn o30_js_get_trap_handler_and_actual_roles() {
    proxy_get_arguments("js");
}

// Contract: [I44](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i44)
// Layer: actual callback value/key/owner/receiver origins; Set duplicates value.
#[test]
fn i44_ts_set_callback_formal_roles() {
    collection_callback("ts", false);
}

// Contract: [I44](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i44)
// Layer: actual callback value/key/owner/receiver origins; Set duplicates value.
#[test]
fn i44_ts_map_callback_formal_roles() {
    collection_callback("ts", true);
}

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Layer: handler this and get target/key/receiver source-origin roles.
#[test]
fn o30_ts_get_trap_handler_and_actual_roles() {
    proxy_get_arguments("ts");
}
