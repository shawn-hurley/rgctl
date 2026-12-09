//! TypeScript 5.9.3 declaration-versus-runtime witnesses. No implicit compiler
//! emit configuration or successful runtime resolution is inferred from a type.
use super::{flow_support::Native, support::Graph};
use rgctl_graph::schema::NodeType;
fn ambient(file: &str, declaration: &str) {
    let native = Native::from_graph(Graph::build(&[
        (file, declaration),
        ("client.ts", "function run(){return remote(1);}"),
    ]));
    let remote = native.graph.declaration(file, "function remote");
    assert!(
        !native.icfg.function_cfgs.contains_key(&remote.id),
        "declaration-only contract has no fabricated source CFG"
    );
    let run = native.function("client.ts", "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert_eq!(
        facts.calls.len(),
        1,
        "written source call remains observable"
    );
    // An external/declaration-contract endpoint is legitimate; its representation
    // is separate from whether executable source is available.
}
// Contract: [TS7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts7)
// Layer: declaration identity/native CFG ownership. Ambient declarations can
// supply contracts but never an invented implementation body.
#[test]
fn ts7_declare_function_has_no_source_body() {
    ambient(
        "provider.ts",
        "declare function remote(value:number):number;",
    );
}
// Contract: [TS7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts7)
#[test]
fn ts7_declaration_file_has_no_source_body() {
    ambient(
        "provider.d.ts",
        "export declare function remote(value:number):number;",
    );
}
// Contract: [TS16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts16)
// Layer: native storage. An interface merge supplies no runtime property store;
// the explicit prototype assignment supplies an actual callable value separately.
#[test]
fn ts16_augmentation_and_runtime_assignment_are_distinct() {
    for (assignment, expected) in [("", 0), ("Item.prototype.step=function actual(){};", 1)] {
        let source = format!(
            "class Item{{}}interface Item{{step():void;}}{assignment}function run(item:Item){{item.step();}}"
        );
        let native = Native::build("ts", &source);
        let module = native
            .graph
            .nodes
            .iter()
            .find(|n| {
                n.node_type == NodeType::File
                    && n.file_path.as_deref() == native.graph.root.join("case.ts").to_str()
            })
            .unwrap()
            .id;
        let facts = &native.icfg.function_cfgs[&module].operands;
        let writes: Vec<_> = facts
            .field_writes
            .iter()
            .filter(|w| facts.operand_name(w.member) == Some("step"))
            .collect();
        assert_eq!(
            writes.len(),
            expected,
            "only source assignment creates runtime store evidence"
        );
        if let Some(write) = writes.first() {
            let body = native.function("case.ts", "function actual");
            assert!(
                native
                    .environment
                    .callables
                    .iter()
                    .any(|c| c.value.function == module
                        && c.value.expression == write.value
                        && c.callee == body),
                "runtime store joins the actual callable body"
            );
        }
    }
}
// Contract: [TS19](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts19)
// Layer: enum/source identity and native module initialization operands. No
// reverse-mapping helper is invented; lifecycle/emit order remains separate.
#[test]
fn ts19_enum_initializer_native_call_and_no_helper_body() {
    let source =
        "function choose(){return 1;}enum Flag{Ready=choose()}function run(){return Flag.Ready;}";
    let native = Native::build("ts", source);
    let enums: Vec<_> = native
        .graph
        .nodes
        .iter()
        .filter(|n| n.node_type == NodeType::Enum && n.name.as_str() == "Flag")
        .collect();
    assert_eq!(enums.len(), 1);
    let functions: Vec<_> = native
        .graph
        .nodes
        .iter()
        .filter(|n| {
            n.node_type == NodeType::Function
                && n.file_path.as_deref() == native.graph.root.join("case.ts").to_str()
        })
        .collect();
    assert_eq!(
        functions.len(),
        2,
        "source choose/run only; reverse mapping is data"
    );
    let module = native
        .graph
        .nodes
        .iter()
        .find(|n| {
            n.node_type == NodeType::File
                && n.file_path.as_deref() == native.graph.root.join("case.ts").to_str()
        })
        .unwrap()
        .id;
    let facts = &native.icfg.function_cfgs[&module].operands;
    assert_eq!(
        facts.calls.len(),
        1,
        "enum evaluation retains initializer call"
    );
    let call = &facts.calls[0];
    assert_eq!(
        &source[call.span.start as usize..call.span.end as usize],
        "choose()"
    );
}

// Contract: [TS9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts9)
// Layer: source profile registration. Explicit TS ESM/CJS extensions must select
// the TypeScript adapter before resolution tests can establish any language facts.
#[test]
fn ts9_explicit_esm_typescript_extension_selects_adapter() {
    let plugin = Graph::registry()
        .get_plugin_for_file(std::path::Path::new("source.mts"))
        .expect("TypeScript .mts profile");
    assert_eq!(plugin.language_id(), "typescript");
}
// Contract: [TS9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts9)
#[test]
fn ts9_explicit_commonjs_typescript_extension_selects_adapter() {
    let plugin = Graph::registry()
        .get_plugin_for_file(std::path::Path::new("source.cts"))
        .expect("TypeScript .cts profile");
    assert_eq!(plugin.language_id(), "typescript");
}

// Contract: [TS6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts6)
// Layer: declaration ownership/native formal identity. The public modifier does
// not shift the constructor parameter or create a callable body for the field.
// Define/assignment emit and parameter-to-field transfer remain separate.
#[test]
fn ts6_parameter_property_keeps_constructor_formal_identity() {
    use rgctl_analysis::operands::FormalKind;
    use rgctl_graph::schema::EdgeType;
    let native = Native::build(
        "ts",
        "class Item{constructor(public value:number,readonly other:string){}} ",
    );
    let class = native.graph.declaration("case.ts", "class Item");
    let constructor = native.graph.declaration("case.ts", "constructor(");
    assert!(native.graph.edges.iter().any(|e| e.from == class.id
        && e.to == constructor.id
        && e.edge_type == EdgeType::Contains));
    let facts = &native.icfg.function_cfgs[&constructor.id].operands;
    let params: Vec<_> = facts
        .formals
        .iter()
        .filter_map(|p| match p.kind {
            FormalKind::Positional(position) => {
                Some((position, facts.operand_name(p.name).unwrap()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(params, vec![(0, "value"), (1, "other")]);
    assert!(
        facts.calls.is_empty(),
        "parameter property declaration is not an invocation"
    );
}
// Contract: [TS11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts11)
// Layer: configured source binding only. Import-equals/export-equals preserve
// the exported callable, without claiming native ESM live-cell interoperability.
#[test]
fn ts11_export_equals_import_equals_source_target() {
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"CommonJS","moduleResolution":"Node10","esModuleInterop":false}}"#,
        ),
        ("provider.ts", "function actual(){return 1;}export=actual;"),
        (
            "client.ts",
            "import chosen=require('./provider');function run(){return chosen();}",
        ),
        ("other.ts", "export function actual(){return 2;}"),
    ]);
    graph.source_calls(
        graph.declaration("client.ts", "function run"),
        &[graph.declaration("provider.ts", "function actual")],
    );
}
// Contract: [TS17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts17)
// Layer: explicit source import roles under a verbatim fixture. A mixed import
// retains per-binding type-only flags; the value binding supplies its source body.
// These flags alone do not certify compiler import elision or emitted specifiers.
#[test]
fn ts17_mixed_type_and_value_import_roles_are_distinct() {
    let (_root, graph) = Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","verbatimModuleSyntax":true}}"#,
        ),
        (
            "provider.ts",
            "export interface Shape{value:number;}export function selected(){return 1;}",
        ),
        (
            "client.ts",
            "import {type Shape,selected} from './provider';function run(value:Shape){return selected();}",
        ),
    ]);
    let bindings: Vec<_> = graph
        .extractions
        .iter()
        .filter(|e| e.path.ends_with("client.ts"))
        .flat_map(|e| &e.symbols)
        .filter_map(|s| s.import_binding.as_deref())
        .collect();
    let shape: Vec<_> = bindings
        .iter()
        .filter(|b| b.local.as_ref() == "Shape")
        .collect();
    let selected: Vec<_> = bindings
        .iter()
        .filter(|b| b.local.as_ref() == "selected")
        .collect();
    assert_eq!(shape.len(), 1);
    assert_eq!(selected.len(), 1);
    assert!(shape[0].type_only);
    assert!(!selected[0].type_only);
    graph.source_calls(
        graph.declaration("client.ts", "function run"),
        &[graph.declaration("provider.ts", "function selected")],
    );
}

fn public_bodiless_source_guard(declaration: &str, marker: &str) {
    use rgctl_analysis::cfg_pdg_archive::{EnsureCfgPdgOpts, ensure_cfg_pdg_for_source};
    let source = format!("{declaration}class Concrete{{remote(value:number){{return value;}}}}");
    let graph = Graph::build(&[("case.ts", &source)]);
    let absent = graph.declaration("case.ts", marker);
    let concrete = graph.declaration("case.ts", "remote(value:number){return");
    let temp = tempfile::tempdir().unwrap();
    let request = |node: &rgctl_graph::schema::Node| {
        ensure_cfg_pdg_for_source(EnsureCfgPdgOpts {
            repo_root: temp.path(),
            language: "typescript",
            source: graph.source("case.ts"),
            function_name: "remote",
            file_path: Some("case.ts"),
            start_byte: node.start_byte.map(|v| v as usize),
            end_byte: node.end_byte.map(|v| v as usize),
            function_id: Some(node.id),
            persist: false,
        })
    };
    let good = request(concrete)
        .expect("same-name executable body remains available through the public API");
    assert_eq!(good.function_id, concrete.id);
    assert!(!good.cfg.operands.returns.is_empty());
    assert!(
        request(absent).is_err(),
        "exact selected ambient/abstract span cannot borrow a same-name implementation body"
    );
}
// Contract: [TS7](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts7)
// Contract: [TS9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts9)
// Public selected-source builder, not the Native adapter's bodiless filtering.
#[test]
fn ts7_public_selected_ambient_has_no_fabricated_body() {
    public_bodiless_source_guard(
        "declare function remote(value:number):number;",
        "function remote",
    );
}
// Contract: [TS15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts15)
#[test]
fn ts15_public_selected_abstract_has_no_fabricated_body() {
    public_bodiless_source_guard(
        "abstract class Contract{abstract remote(value:number):number;}",
        "abstract remote",
    );
}
