//! Shared API edges must have the same lifecycle as their source contributions.
use rgctl_extraction::{Extractor, GraphBuilder};
use rgctl_graph::{
    CodeGraph,
    backend::GraphBackend,
    schema::{EdgeType, NodeType},
};
use rgctl_incremental::{ChangeSet, IncrementalUpdater, UpdateOptions};
use rgctl_registry::LanguageRegistry;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Copy)]
enum Backend {
    Memory,
    Snapshot,
    Synthetic,
}

fn build(
    root: &Path,
    sources: &BTreeMap<String, String>,
    registry: &Arc<LanguageRegistry>,
) -> CodeGraph {
    let extractor = Extractor::new(Arc::clone(registry)).with_repo_root(root);
    let extractions: Vec<_> = sources
        .iter()
        .map(|(file, source)| {
            extractor
                .extract_file_with_source(&root.join(file), source.as_bytes().to_vec())
                .unwrap()
        })
        .collect();
    let mut builder = GraphBuilder::new();
    extractor
        .populate_graph(&extractions, &mut builder)
        .unwrap();
    let (nodes, edges) = builder.into_graph();
    let mut graph = CodeGraph::new();
    graph.load(nodes, edges).unwrap();
    graph
}

fn calls(graph: &CodeGraph) -> BTreeSet<(String, String)> {
    let nodes = graph.backend().all_nodes().unwrap();
    let names: BTreeMap<_, _> = nodes
        .iter()
        .map(|node| {
            (
                node.id,
                format!(
                    "{}:{}",
                    node.file_path.as_deref().unwrap_or(""),
                    node.qualified_name.as_deref().unwrap_or(&node.name)
                ),
            )
        })
        .collect();
    graph
        .backend()
        .all_edges()
        .unwrap()
        .iter()
        .filter(|e| e.edge_type == EdgeType::Calls)
        .map(|e| (names[&e.from].clone(), names[&e.to].clone()))
        .collect()
}

// Contract: [I27](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i27)
// Contract: [I2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
// Source-to-final-graph: edits retract only obsolete shared callback contributions;
// callback declarations survive call removal, and another source may contribute the same edge.
fn lifecycle(ext: &str, backend: Backend, threads: usize, imported: bool) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let registry = Arc::new(rgctl_languages::default_registry());
    let mut sources = BTreeMap::new();
    sources.insert(
        format!("provider.{ext}"),
        "export function left(x) { return x; } export function right(x) { return x; }".into(),
    );
    for (file, callback, caller) in [("a", "left", "first"), ("b", "right", "second")] {
        let binding = if imported {
            format!("import {{ left, right }} from './provider.{ext}';")
        } else {
            "function left(x) { return x; } function right(x) { return x; }".into()
        };
        sources.insert(
            format!("{file}.{ext}"),
            format!("{binding} export function {caller}() {{ return [1].map({callback}); }}"),
        );
    }
    for (file, source) in &sources {
        std::fs::write(root.join(file), source).unwrap();
    }
    let mut graph = build(root, &sources, &registry);
    let updater = IncrementalUpdater::with_options(
        Arc::clone(&registry),
        UpdateOptions {
            cascade_depth: 0,
            show_progress: false,
            thread_count: Some(threads),
            ..Default::default()
        },
    );
    let snapshot = rgctl_graph::snapshot::MmappedGraphSnapshot::default_path(root);
    // Retarget an existing contribution, remove it while retaining its declarations,
    // remove the last use, then add uses and delete their files one at a time.
    for (step, file, replacement, expected_callbacks) in [
        (0, "a", Some("same"), 1usize + usize::from(!imported)),
        (1, "a", Some("none"), 1),
        (2, "b", Some("none"), 0),
        (3, "a", Some("left"), 1),
        (4, "b", Some("right"), 2),
        (5, "a", None, 1),
        (6, "b", None, 0),
    ] {
        match backend {
            Backend::Memory => {
                if snapshot.exists() {
                    std::fs::remove_file(&snapshot).unwrap();
                }
            }
            Backend::Snapshot | Backend::Synthetic => {
                graph.save_snapshot(root).unwrap();
            }
        }
        let filename = format!("{file}.{ext}");
        let changes = if let Some(mode) = replacement {
            let original = &sources[&filename];
            let binding = original.split(" export function").next().unwrap();
            let caller = if file == "a" { "first" } else { "second" };
            let body = match mode {
                "none" => "0".to_owned(),
                "same" => "[1].map(right)".to_owned(),
                callback => format!("[1].map({callback})"),
            };
            let source = format!("{binding} export function {caller}() {{ return {body}; }}");
            std::fs::write(root.join(&filename), &source).unwrap();
            sources.insert(filename.clone(), source);
            ChangeSet {
                changed: vec![filename],
                ..Default::default()
            }
        } else {
            std::fs::remove_file(root.join(&filename)).unwrap();
            sources.remove(&filename);
            ChangeSet {
                deleted: vec![filename],
                ..Default::default()
            }
        };
        match backend {
            Backend::Synthetic => {
                let output = root.join(format!(".rgctl/delta-{step}.bin"));
                updater
                    .apply_change_set_to_snapshot(
                        &snapshot,
                        &output,
                        &root.join(".rgctl/work"),
                        root,
                        changes,
                    )
                    .unwrap();
                graph = CodeGraph::open_snapshot(&output).unwrap();
            }
            _ => {
                updater.apply_change_set(&mut graph, root, changes).unwrap();
            }
        }
        let clean = build(root, &sources, &registry);
        assert_eq!(
            calls(&graph),
            calls(&clean),
            "clean rebuild parity at step {step}"
        );
        let nodes = graph.backend().all_nodes().unwrap();
        let maps: Vec<_> = nodes
            .iter()
            .filter(|n| {
                n.node_type == NodeType::Function
                    && n.qualified_name.as_deref() == Some("Array.prototype.map")
            })
            .collect();
        assert_eq!(
            maps.len(),
            usize::from(expected_callbacks > 0),
            "catalog node lifecycle at step {step}"
        );
        if let Some(map) = maps.first() {
            let callbacks: BTreeSet<_> = graph
                .backend()
                .all_edges()
                .unwrap()
                .iter()
                .filter(|e| e.from == map.id && e.edge_type == EdgeType::Calls)
                .map(|e| e.to)
                .collect();
            assert_eq!(
                callbacks.len(),
                expected_callbacks,
                "exact callback count at step {step}"
            );
        }
    }
}

macro_rules! cases {
    ($name:ident, $ext:literal, $backend:ident, $threads:literal, $imported:literal) => {
        #[test]
        fn $name() {
            lifecycle($ext, Backend::$backend, $threads, $imported);
        }
    };
}
cases!(i27_js_memory_local, "js", Memory, 1, false);
cases!(i27_js_snapshot_local, "js", Snapshot, 1, false);
cases!(i27_js_synthetic_local, "js", Synthetic, 1, false);
cases!(i27_ts_memory_local, "ts", Memory, 4, false);
cases!(i27_ts_snapshot_local, "ts", Snapshot, 4, false);
cases!(i27_ts_synthetic_local, "ts", Synthetic, 4, false);
cases!(i27_js_memory_imported, "js", Memory, 4, true);
cases!(i27_js_snapshot_imported, "js", Snapshot, 4, true);
cases!(i27_js_synthetic_imported, "js", Synthetic, 4, true);
cases!(i27_ts_memory_imported, "ts", Memory, 1, true);
cases!(i27_ts_snapshot_imported, "ts", Snapshot, 1, true);
cases!(i27_ts_synthetic_imported, "ts", Synthetic, 1, true);
