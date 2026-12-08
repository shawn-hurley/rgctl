use super::*;

#[test]
fn test_javascript_plugin_language_id() {
    let plugin = JavaScriptPlugin::new().unwrap();
    assert_eq!(plugin.language_id(), "javascript");
}

#[test]
fn test_javascript_plugin_file_extensions() {
    let plugin = JavaScriptPlugin::new().unwrap();
    assert_eq!(plugin.file_extensions(), vec!["js", "jsx", "mjs", "cjs"]);
}

// Contract: [B6](../SPEC_GRAPH_CONTRACT.md#b6)
// Contract: [G2](../SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: exact ordinary declaration span, kind and ordered formal names.
#[test]
fn b6_test_extract_function() {
    let plugin = JavaScriptPlugin::new().unwrap();
    let source = b"function add(a, b) { return a + b; }";
    let symbols = plugin
        .extract_symbols(Path::new("test.js"), source)
        .unwrap();

    assert_eq!(symbols.len(), 1, "exact source function inventory");
    let add_fn = symbols
        .iter()
        .find(|s| s.name == "add")
        .expect("add function not found");
    assert_eq!(add_fn.symbol_type, SymbolType::Function);
    assert_eq!(
        add_fn
            .parameters
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b"]
    );
    assert_eq!(add_fn.start_byte, Some(0));
    assert_eq!(add_fn.end_byte, Some(source.len() as u32));
}

// Contract: [B21](../SPEC_GRAPH_CONTRACT.md#b21)
// Contract: [G2](../SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: bound arrow name/kind and exact expression span.
#[test]
fn b21_test_extract_arrow_function() {
    let plugin = JavaScriptPlugin::new().unwrap();
    let source = b"const multiply = (x, y) => x * y;";
    let symbols = plugin
        .extract_symbols(Path::new("test.js"), source)
        .unwrap();

    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].symbol_type, SymbolType::Function);
    assert_eq!(symbols[0].name, "multiply");
    let text = std::str::from_utf8(source).unwrap();
    let expression = "(x, y) => x * y";
    assert_eq!(
        symbols[0].start_byte,
        Some(text.find(expression).unwrap() as u32)
    );
    assert_eq!(
        symbols[0].end_byte,
        Some((text.find(expression).unwrap() + expression.len()) as u32)
    );
}

// Contract: [B21](../SPEC_GRAPH_CONTRACT.md#b21)
// plugin extraction: exact named/anonymous callable inventory; no map callback invocation
// claim.
#[test]
fn b21_test_extract_named_arrows_distinct() {
    let plugin = JavaScriptPlugin::new().unwrap();
    let source = br#"
function declaredAdd(a, b) { return a + b; }
const arrowAdd = (a, b) => a + b;
const arrowHelper = () => 1;
const api = { fetchAll: async () => 0 };
[1].map(x => x + 1);
"#;
    let symbols = plugin
        .extract_symbols(Path::new("arrows.js"), source)
        .unwrap();
    let names: Vec<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Function)
        .map(|s| s.name.as_str())
        .collect();
    let ordinary = names
        .iter()
        .copied()
        .filter(|n| !n.starts_with("anonymous@L"))
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        ordinary,
        ["declaredAdd", "arrowAdd", "arrowHelper", "fetchAll"]
            .into_iter()
            .collect()
    );
    assert_eq!(
        names.len(),
        5,
        "exact callable inventory including one anonymous callback"
    );
    assert!(names.contains(&"declaredAdd"), "{names:?}");
    assert!(names.contains(&"arrowAdd"), "{names:?}");
    assert!(names.contains(&"arrowHelper"), "{names:?}");
    assert!(names.contains(&"fetchAll"), "{names:?}");
    assert!(
        names.iter().any(|n| n.starts_with("anonymous@L")),
        "callback should stay span-disambiguated anonymous: {names:?}"
    );
    assert_eq!(
        names
            .iter()
            .filter(|n| n.starts_with("anonymous@L"))
            .count(),
        1,
        "only the map callback should be anonymous, got {names:?}"
    );
}

// Contract: [G1](../SPEC_GRAPH_CONTRACT.md#g1)
// plugin extraction: single source declaration without keyword duplicate; no identity-under-
// edit claim.
#[test]
fn g1_test_function_declaration_has_no_anonymous_duplicate() {
    let plugin = JavaScriptPlugin::new().unwrap();
    let source = b"export function gamma(n) { return n + 1; }";
    let symbols = plugin
        .extract_symbols(Path::new("gamma.js"), source)
        .unwrap();
    let fns: Vec<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Function)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(fns, vec!["gamma"], "unexpected functions: {fns:?}");
    let exports: Vec<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Import)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(exports, vec!["export:gamma"]);
    assert!(
        !exports.iter().any(|name| name.contains("return")),
        "export identity must not include the function body: {exports:?}"
    );
}

// Contract: [O1](../SPEC_GRAPH_CONTRACT.md#o1)
// Contract: [G2](../SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: exact class kind/source span and declared fields where present.
#[test]
fn o1_test_extract_class() {
    let plugin = JavaScriptPlugin::new().unwrap();
    let source = b"class User { constructor(name) { this.name = name; } }";
    let symbols = plugin
        .extract_symbols(Path::new("test.js"), source)
        .unwrap();

    assert_eq!(
        symbols
            .iter()
            .filter(|s| s.symbol_type == SymbolType::Class)
            .count(),
        1
    );
    assert_eq!(symbols[0].name, "User");
    assert_eq!(symbols[0].symbol_type, SymbolType::Class);
    assert_eq!(symbols[0].start_byte, Some(0));
    assert_eq!(symbols[0].end_byte, Some(source.len() as u32));
}

// Contract: [O1](../SPEC_GRAPH_CONTRACT.md#o1)
// Contract: [O7](../SPEC_GRAPH_CONTRACT.md#o7)
// plugin extraction: exact fields and explicit constructor ownership/formals; no instance
// value-flow claim.
#[test]
fn o1_test_extract_fields_and_constructor() {
    let source = br#"
class User {
  role = "user";
  constructor(name) {
    this.name = name;
  }
}
"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let symbols = plugin
        .extract_symbols(Path::new("User.js"), source)
        .unwrap();
    let class = symbols
        .iter()
        .find(|s| s.name == "User" && s.symbol_type == SymbolType::Class)
        .expect("class");
    assert_eq!(
        class
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        ["role", "name"].into_iter().collect()
    );
    let ctor = symbols
        .iter()
        .find(|s| {
            s.symbol_type == SymbolType::Function
                && s.metadata.get("is_constructor").and_then(|v| v.as_bool()) == Some(true)
        })
        .expect("constructor");
    assert_eq!(ctor.name, "User");
    assert_eq!(ctor.qualified_name.as_deref(), Some("User.<init>"));
    assert_eq!(ctor.parameters.len(), 1);
    assert_eq!(ctor.parameters[0].name, "name");
}

// Contract: [C1](../SPEC_GRAPH_CONTRACT.md#c1)
// plugin extraction: exact native caller/helper pair; downstream materialization covered
// separately.
#[test]
fn c1_test_extract_relations_calls() {
    let source = br#"
function caller() {
    helper();
}

function helper() {}
"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let path = Path::new("test.js");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    let actual: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| r.relation_type == RelationType::Calls)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(
        actual,
        [("test.caller", "test.helper")].into_iter().collect()
    );
}

// Contract: [M1](../SPEC_GRAPH_CONTRACT.md#m1)
// Contract: [M2](../SPEC_GRAPH_CONTRACT.md#m2)
// plugin extraction: exact local/module/imported/type-only facts for mixed imports.
#[test]
fn m1_test_named_and_default_import() {
    let source = br#"
import express from 'express';
import { foo, bar as Baz } from 'lodash';
"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let symbols = plugin.extract_symbols(Path::new("a.js"), source).unwrap();
    let bindings: std::collections::BTreeSet<_> = symbols
        .iter()
        .filter_map(|s| s.import_binding.as_deref())
        .filter(|b| !b.exported)
        .map(|b| {
            (
                b.local.as_ref(),
                b.module.as_deref(),
                b.imported.as_deref(),
                b.type_only,
            )
        })
        .collect();
    assert_eq!(
        bindings,
        [
            ("express", Some("express"), Some("default"), false),
            ("foo", Some("lodash"), Some("foo"), false),
            ("Baz", Some("lodash"), Some("bar"), false),
        ]
        .into_iter()
        .collect()
    );
}

// Contract: [O5](../SPEC_GRAPH_CONTRACT.md#o5)
// plugin extraction: native extends target for a built-in base; no inherited dispatch claim.
#[test]
fn o5_test_class_extends_error() {
    let source = br#"class AppError extends Error {}"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let path = Path::new("err.js");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    let class = symbols
        .iter()
        .find(|s| s.symbol_type == SymbolType::Class && s.name == "AppError")
        .unwrap();
    let from = class.qualified_name.as_deref().unwrap_or(&class.name);
    let actual: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| r.relation_type == RelationType::Extends)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(actual, [(from, "Error")].into_iter().collect());
}

#[test]
fn o1_test_method_qualified_name_and_instantiates() {
    let source = br#"
class OrderService {
  checkout() { return new OrderDto(); }
}
class OrderDto {}
"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let path = Path::new("svc.js");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let checkout = symbols.iter().find(|s| s.name == "checkout").unwrap();
    assert_eq!(
        checkout.qualified_name.as_deref(),
        Some("OrderService.checkout")
    );
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    assert!(
        relations
            .iter()
            .any(|r| r.relation_type == RelationType::Instantiates && r.to == "OrderDto")
    );
}

// Contract: [O12](../SPEC_GRAPH_CONTRACT.md#o12)
// plugin extraction: computed dynamic call retains unresolved evidence.
#[test]
fn o12_test_unresolved_dynamic_call_metadata() {
    let source = br#"
function f(obj, key) { return obj[key](); }
"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let path = Path::new("dyn.js");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    let call = relations
        .iter()
        .find(|r| r.relation_type == RelationType::Calls)
        .expect("call");
    assert_eq!(
        call.metadata.get("unresolved").and_then(|v| v.as_bool()),
        Some(true)
    );
}

// Contract: [N1](../SPEC_GRAPH_CONTRACT.md#n1)
// Contract: [N2](../SPEC_GRAPH_CONTRACT.md#n2)
// Contract: [G2](../SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: host literal require span/module facts and shadowed require negative
// control.
#[test]
fn n1_test_cjs_require_import() {
    let source =
        br#"const fs = require('fs'); function shadowed(require) { return require('decoy'); }"#;
    let plugin = JavaScriptPlugin::new().unwrap();
    let symbols = plugin.extract_symbols(Path::new("cjs.js"), source).unwrap();
    let imports: Vec<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Import)
        .collect();
    assert_eq!(
        imports.len(),
        1,
        "only the visible host require creates an import; {imports:#?}"
    );
    assert_eq!(imports[0].name, "fs");
    assert_eq!(
        imports[0]
            .metadata
            .get("module_system")
            .and_then(|v| v.as_str()),
        Some("cjs")
    );
    assert_eq!(
        imports[0].metadata.get("module").and_then(|v| v.as_str()),
        Some("fs")
    );
    let call = "require('fs')";
    let text = std::str::from_utf8(source).unwrap();
    assert_eq!(imports[0].start_byte, Some(text.find(call).unwrap() as u32));
    assert_eq!(
        imports[0].end_byte,
        Some((text.find(call).unwrap() + call.len()) as u32)
    );
}
