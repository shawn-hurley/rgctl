//! Cold graph and environment linking must use the same physical module selection.
//! This target is compile-red until the approved resolver contract is implemented.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/flow_support.rs"]
mod flow_support;
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "ecmascript_spec_conformance/support.rs"]
mod support;
use flow_support::Native;
use rgctl_analysis::{
    cfg_builder::ParsedSourceFile,
    environment::{
        EnvironmentDiagnostic, EnvironmentFacts, EnvironmentLimits, EnvironmentModule,
        EnvironmentProcedure, link_environment_modules_with_resolver,
    },
};
use rgctl_graph::schema::NodeType;
use rgctl_plugin_helpers::ecmascript_module_resolution::EcmaModuleResolver;
use std::collections::BTreeSet;
use support::Graph;

fn file_id(graph: &Graph, file: &str) -> uuid::Uuid {
    let path = graph.root.join(file);
    let found: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| {
            node.node_type == NodeType::File && node.file_path.as_deref() == path.to_str()
        })
        .collect();
    assert_eq!(found.len(), 1, "one physical source module");
    found[0].id
}
fn modules(native: &Native) -> Vec<EnvironmentModule> {
    native
        .graph
        .sources
        .iter()
        .map(|(file, source)| {
            let path = native.graph.root.join(file);
            let plugin = Graph::registry().get_plugin_for_file(&path).unwrap();
            let language = if matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("ts" | "mts" | "cts" | "tsx")
            ) {
                "typescript"
            } else {
                "javascript"
            };
            let parsed = ParsedSourceFile::parse_with_semantics(
                language,
                source.as_bytes(),
                plugin.semantics().unwrap(),
            )
            .unwrap();
            let module = file_id(&native.graph, file);
            let ids: BTreeSet<_> = native
                .graph
                .nodes
                .iter()
                .filter(|node| {
                    node.node_type == NodeType::Function
                        && node.file_path.as_deref() == path.to_str()
                })
                .map(|node| node.id)
                .chain([module])
                .collect();
            let procedures: Vec<_> = native
                .icfg
                .function_cfgs
                .iter()
                .filter(|(id, _)| ids.contains(id))
                .map(|(&id, cfg)| EnvironmentProcedure {
                    id,
                    operands: &cfg.operands,
                })
                .collect();
            let facts = parsed
                .environment_facts(
                    language,
                    source.as_bytes(),
                    module,
                    &procedures,
                    EnvironmentLimits::default(),
                )
                .unwrap();
            EnvironmentModule {
                path: path.to_string_lossy().into_owned(),
                language: language.into(),
                facts,
            }
        })
        .collect()
}

// Contract [N8](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n8), [M9](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m9): native ESM rejects extension guessing in both graph and environment links.
#[test]
fn n8_m9_native_esm_extension_rejection_agrees() {
    let (_directory, graph) = Graph::project(&[
        (
            "client.mjs",
            "import {state} from './provider';export function run(){return state();}",
        ),
        ("provider.js", "export function state(){return 1;}"),
        ("package.json", "{\"type\":\"module\"}"),
    ]);
    let run = graph.declaration("client.mjs", "function run");
    graph.source_calls(run, &[]);
    let native = Native::from_graph(graph);
    let read = native.expression(native.function("client.mjs", "function run"), "state");
    let files = modules(&native);
    let known: BTreeSet<_> = files.iter().map(|file| file.path.clone()).collect();
    let mut resolver = EcmaModuleResolver::default();
    let mut lookups = 0;
    let linked: EnvironmentFacts =
        link_environment_modules_with_resolver(files, 1_000_000, |file, specifier| {
            lookups += 1;
            resolver.resolve(
                &file.path,
                specifier,
                false,
                file.language == "typescript",
                &|path| known.contains(path),
            )
        });
    assert_eq!(lookups, 1, "one actual module/specifier selection");
    assert!(
        !linked.transfers.iter().any(|transfer| transfer.to == read),
        "no guessed provider supplies the native imported read"
    );
    assert!(linked.diagnostics.iter().any(|diagnostic| matches!(diagnostic, EnvironmentDiagnostic::UnresolvedImport { value, .. } if value.function == read.function && value.expression == read.expression)), "unresolved import remains explicit");
}

// Contract [N7](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n7), [M9](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m9): actual package import condition supplies the graph target and the environment binding.
#[test]
fn n7_m9_package_import_selection_agrees() {
    let (_directory, graph) = Graph::project(&[
        (
            "client.mjs",
            "import {state} from 'pkg';export function run(){return state();}",
        ),
        (
            "node_modules/pkg/package.json",
            "{\"type\":\"module\",\"exports\":{\"import\":\"./selected.mjs\",\"require\":\"./wrong.cjs\"}}",
        ),
        (
            "node_modules/pkg/selected.mjs",
            "export function state(){return 1;}",
        ),
        (
            "node_modules/pkg/wrong.cjs",
            "function wrong(){}module.exports={state:wrong};",
        ),
    ]);
    graph.source_calls(
        graph.declaration("client.mjs", "function run"),
        &[graph.declaration("node_modules/pkg/selected.mjs", "function state")],
    );
    let native = Native::from_graph(graph);
    let read = native.expression(native.function("client.mjs", "function run"), "state");
    let files = modules(&native);
    let provider_path = native.graph.root.join("node_modules/pkg/selected.mjs");
    let provider = files
        .iter()
        .find(|file| file.path == provider_path.to_string_lossy())
        .unwrap();
    let expected: Vec<_> = provider
        .facts
        .exports
        .iter()
        .filter(|export| export.name == "state")
        .map(|export| export.binding)
        .collect();
    assert_eq!(expected.len(), 1, "one actual exported source binding");
    let known: BTreeSet<_> = files.iter().map(|file| file.path.clone()).collect();
    let mut resolver = EcmaModuleResolver::default();
    let mut lookups = 0;
    let linked: EnvironmentFacts =
        link_environment_modules_with_resolver(files, 1_000_000, |file, specifier| {
            lookups += 1;
            resolver.resolve(
                &file.path,
                specifier,
                false,
                file.language == "typescript",
                &|path| known.contains(path),
            )
        });
    assert_eq!(lookups, 1, "one actual module/specifier selection");
    let actual: BTreeSet<_> = linked
        .transfers
        .iter()
        .filter(|transfer| transfer.to == read)
        .map(|transfer| {
            (
                transfer.binding.owner,
                transfer.binding.declaration.start,
                transfer.binding.declaration.end,
            )
        })
        .collect();
    let expected: BTreeSet<_> = expected
        .iter()
        .map(|binding| {
            (
                binding.owner,
                binding.declaration.start,
                binding.declaration.end,
            )
        })
        .collect();
    assert_eq!(
        actual, expected,
        "package selection supplies only the canonical provider binding"
    );
    assert!(!linked.diagnostics.iter().any(|diagnostic| matches!(diagnostic, EnvironmentDiagnostic::UnresolvedImport { value, .. } if value.function == read.function && value.expression == read.expression)));
}
