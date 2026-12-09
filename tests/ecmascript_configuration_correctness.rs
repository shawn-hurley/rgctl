//! Configuration and loader regressions approved for review and freeze before source fixes.
//! Physical host inputs, cache hits, and real graph targets are observed independently.
use rgctl_extraction::{Extractor, FactsCache, FileExtraction, GraphBuilder};
use rgctl_graph::{
    CodeGraph,
    schema::{Edge, EdgeType, Node, NodeType},
};
use rgctl_incremental::{ChangeSet, IncrementalUpdater, UpdateOptions};
use rgctl_registry::LanguageRegistry;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

struct Built {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
}
fn registry() -> &'static Arc<LanguageRegistry> {
    static REGISTRY: OnceLock<Arc<LanguageRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Arc::new(rgctl_languages::default_registry()))
}
fn write(root: &Path, files: &[(&str, &str)]) {
    for (file, text) in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}
fn source_files(
    root: &Path,
    files: &[&str],
    cache: Option<Arc<FactsCache>>,
) -> (Built, Vec<FileExtraction>) {
    let extractor = Extractor::new(Arc::clone(registry())).with_repo_root(root);
    let extractor = if let Some(cache) = cache {
        extractor.with_facts_cache(cache)
    } else {
        extractor
    };
    let facts: Vec<_> = files
        .iter()
        .map(|file| {
            let path = root.join(file);
            extractor
                .extract_file_with_source(&path, std::fs::read(&path).unwrap())
                .unwrap()
        })
        .collect();
    let mut builder = GraphBuilder::new();
    builder.set_materialize_fields(true);
    extractor.populate_graph(&facts, &mut builder).unwrap();
    let (nodes, edges) = builder.into_graph();
    (Built { nodes, edges }, facts)
}
fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}
fn declaration<'a>(built: &'a Built, root: &Path, file: &str, marker: &str) -> &'a Node {
    let source = std::fs::read_to_string(root.join(file)).unwrap();
    assert_eq!(source.matches(marker).count(), 1);
    let start = source.find(marker).unwrap() as u32;
    let wanted = canonical(&root.join(file));
    let nodes: Vec<_> = built
        .nodes
        .iter()
        .filter(|n| {
            n.node_type == NodeType::Function
                && n.start_byte == Some(start)
                && n.file_path
                    .as_deref()
                    .is_some_and(|p| canonical(Path::new(p)) == wanted)
        })
        .collect();
    assert_eq!(
        nodes.len(),
        1,
        "one actual source declaration {file}:{marker}"
    );
    nodes[0]
}
fn exact_calls(built: &Built, root: &Path, client: &str, caller: &str, targets: &[(&str, &str)]) {
    let from = declaration(built, root, client, caller).id;
    let actual: BTreeSet<_> = built
        .edges
        .iter()
        .filter(|e| e.edge_type == EdgeType::Calls && e.from == from)
        .map(|e| e.to)
        .collect();
    let wanted: BTreeSet<_> = targets
        .iter()
        .map(|(file, marker)| declaration(built, root, file, marker).id)
        .collect();
    assert_eq!(
        actual, wanted,
        "exact call targets exclude source decoys and phantom parallel stubs"
    );
}
fn no_source_calls(built: &Built, root: &Path, client: &str, caller: &str) {
    let from = declaration(built, root, client, caller).id;
    let source_ids: BTreeSet<_> = built
        .nodes
        .iter()
        .filter(|n| {
            matches!(n.node_type, NodeType::Function | NodeType::Class)
                && n.file_path
                    .as_deref()
                    .is_some_and(|p| canonical(Path::new(p)).starts_with(root))
        })
        .map(|n| n.id)
        .collect();
    let actual: BTreeSet<_> = built
        .edges
        .iter()
        .filter(|e| e.edge_type == EdgeType::Calls && e.from == from && source_ids.contains(&e.to))
        .map(|e| e.to)
        .collect();
    assert!(
        actual.is_empty(),
        "unsupported host capability cannot establish a source target: {actual:?}"
    );
}
fn snapshot(root: &Path) -> Built {
    let graph = CodeGraph::open_snapshot(&root.join(".rgctl/graph.snapshot.bin")).unwrap();
    let snapshot = graph.snapshot().unwrap();
    Built {
        nodes: snapshot.nodes,
        edges: snapshot.edges,
    }
}
fn same_graph(left: &Built, right: &Built) {
    let nodes = |g: &Built| {
        g.nodes
            .iter()
            .map(|n| {
                (
                    n.id,
                    format!("{:?}", n.node_type),
                    n.name.to_string(),
                    n.qualified_name.as_deref().map(str::to_owned),
                    n.file_path.as_deref().map(str::to_owned),
                    n.start_byte,
                    n.end_byte,
                )
            })
            .collect::<BTreeSet<_>>()
    };
    let edges = |g: &Built| {
        g.edges
            .iter()
            .map(|e| (e.from, e.to, format!("{:?}", e.edge_type)))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        nodes(left),
        nodes(right),
        "warm/incremental inventory agrees with clean rebuild"
    );
    assert_eq!(
        edges(left),
        edges(right),
        "warm/incremental topology agrees with clean rebuild"
    );
}
struct CliBinary {
    _directory: tempfile::TempDir,
    path: PathBuf,
}
fn cli_executable() -> &'static Path {
    static BINARY: OnceLock<CliBinary> = OnceLock::new();
    &BINARY
        .get_or_init(|| {
            // Pin one executable for this test process when other checkouts share a target.
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("rgctl");
            std::fs::copy(env!("CARGO_BIN_EXE_rgctl"), &path).unwrap();
            let output = std::process::Command::new(&path)
                .arg("--version")
                .output()
                .unwrap();
            assert!(output.status.success());
            assert!(
                String::from_utf8(output.stdout)
                    .unwrap()
                    .contains(env!("CARGO_PKG_VERSION"))
            );
            CliBinary {
                _directory: directory,
                path,
            }
        })
        .path
}
fn cli_json(root: &Path, args: &[&str]) -> serde_json::Value {
    let output = std::process::Command::new(cli_executable())
        .current_dir(root)
        .args(["-f", "json"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "CLI {args:?}: {} {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn discover(root: &Path) {
    let doc = cli_json(root, &["discover", "."]);
    assert_eq!(doc["command"], "discover");
}
fn cold_cjs_fixture(root: &Path, provider: &str, client: &str) {
    write(
        root,
        &[
            ("package.json", r#"{"type":"commonjs"}"#),
            ("provider.js", provider),
            (
                client,
                "const {chosen}=require('./provider.js');function run(){return chosen();}",
            ),
            (
                "decoy.cjs",
                "function actual(){}function chosen(){}module.exports={chosen:actual};",
            ),
        ],
    );
}
fn mode_fixture_unchanged(root: &Path, provider: &[u8], client: &[u8], client_file: &str) {
    assert_eq!(std::fs::read(root.join("provider.js")).unwrap(), provider);
    assert_eq!(std::fs::read(root.join(client_file)).unwrap(), client);
}

// Contract [N3](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n3), [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6): real CLI and memory producers must agree on both object-slot forms.
#[test]
fn n3_cold_cli_cjs_pair_and_shorthand_exports() {
    for (provider, marker) in [
        (
            "function actual(){return 1;}module.exports={chosen:actual};",
            "function actual",
        ),
        (
            "function chosen(){return 1;}module.exports={chosen};",
            "function chosen",
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let root = canonical(directory.path());
        cold_cjs_fixture(&root, provider, "client.cjs");
        let (memory, _) = source_files(&root, &["provider.js", "client.cjs", "decoy.cjs"], None);
        exact_calls(
            &memory,
            &root,
            "client.cjs",
            "function run",
            &[("provider.js", marker)],
        );
        discover(&root);
        let persisted = snapshot(&root);
        exact_calls(
            &persisted,
            &root,
            "client.cjs",
            "function run",
            &[("provider.js", marker)],
        );
        let caller = declaration(&persisted, &root, "client.cjs", "function run")
            .id
            .to_string();
        let doc = cli_json(&root, &["callees", &caller]);
        let actual: BTreeSet<_> = doc["callees"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| uuid::Uuid::parse_str(row["id"].as_str().unwrap()).unwrap())
            .collect();
        assert_eq!(
            actual,
            BTreeSet::from([declaration(&persisted, &root, "provider.js", marker).id])
        );
        // Compare semantic source selection across paths; same-UUID parity is tested
        // within one physical root by the cache and incremental cases below.
    }
}

// Contract [N1](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n1), [N10](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n10), [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6): approved typed loader fact, no cold CJS JSON, legacy API compatibility.
#[test]
fn n1_typed_loader_fact_survives_cached_cold_extraction() {
    let directory = tempfile::tempdir().unwrap();
    let root = canonical(directory.path());
    write(
        &root,
        &[
            (
                "provider.cjs",
                "function actual(){return 1;}module.exports=actual;",
            ),
            (
                "client.cjs",
                "const selected=require('./provider.cjs');function run(){return selected();}",
            ),
            (
                "members.cjs",
                "function actualMember(){return 3;}module.exports={chosen:actualMember};",
            ),
            (
                "destructured.cjs",
                "const {chosen:selectedMember}=require('./members.cjs');function runMember(){return selectedMember();}",
            ),
            (
                "namespace.mjs",
                "import * as namespace from './provider.cjs';function probe(){return namespace();}",
            ),
            (
                "decoy.cjs",
                "function actual(){return 2;}module.exports=actual;",
            ),
        ],
    );
    let files = [
        "provider.cjs",
        "client.cjs",
        "members.cjs",
        "destructured.cjs",
        "namespace.mjs",
        "decoy.cjs",
    ];
    let cache = Arc::new(FactsCache::new());
    let (cold, cold_facts) = source_files(&root, &files, Some(Arc::clone(&cache)));
    assert_eq!(cache.miss_count(), files.len() as u64);
    exact_calls(
        &cold,
        &root,
        "client.cjs",
        "function run",
        &[("provider.cjs", "function actual")],
    );
    no_source_calls(&cold, &root, "namespace.mjs", "function probe");
    let cache_path = directory.path().join("facts.bin");
    cache.save_to_path(&cache_path).unwrap();
    let warm_cache = Arc::new(FactsCache::load_from_path(&cache_path).unwrap());
    let (warm, warm_facts) = source_files(&root, &files, Some(Arc::clone(&warm_cache)));
    assert_eq!(
        warm_cache.hit_count(),
        files.len() as u64,
        "actual disk cache hits are required"
    );
    exact_calls(
        &warm,
        &root,
        "client.cjs",
        "function run",
        &[("provider.cjs", "function actual")],
    );
    no_source_calls(&warm, &root, "namespace.mjs", "function probe");
    same_graph(&cold, &warm);
    for built in [&cold, &warm] {
        exact_calls(
            built,
            &root,
            "destructured.cjs",
            "function runMember",
            &[("members.cjs", "function actualMember")],
        );
    }
    for facts in [&cold_facts, &warm_facts] {
        // Check every loader form observed here, including destructured aliases.
        let mut typed_loaders = std::collections::BTreeMap::new();
        for symbol in facts.iter().flat_map(|file| &file.symbols) {
            let Some(binding) = symbol.import_binding.as_deref() else {
                continue;
            };
            let fact = serde_json::to_value(binding).unwrap();
            if matches!(binding.local.as_ref(), "selected" | "selectedMember") {
                assert_eq!(
                    fact.get("commonjs").and_then(serde_json::Value::as_bool),
                    Some(true)
                );
                *typed_loaders
                    .entry(binding.local.to_string())
                    .or_insert(0usize) += 1;
            }
            if fact.get("commonjs").and_then(serde_json::Value::as_bool) == Some(true) {
                assert!(
                    symbol.metadata.is_null(),
                    "all cold typed loader bindings avoid per-import JSON"
                );
            }
        }
        assert_eq!(
            typed_loaders,
            std::collections::BTreeMap::from([
                ("selected".to_owned(), 1),
                ("selectedMember".to_owned(), 1)
            ])
        );

        let namespace: Vec<_> = facts
            .iter()
            .filter(|f| f.path.ends_with("namespace.mjs"))
            .flat_map(|f| &f.symbols)
            .filter(|s| {
                s.import_binding
                    .as_ref()
                    .is_some_and(|b| b.local.as_ref() == "namespace")
            })
            .collect();
        assert_eq!(namespace.len(), 1);
        let fact = serde_json::to_value(namespace[0].import_binding.as_deref().unwrap()).unwrap();
        assert!(
            !fact
                .get("commonjs")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            "ESM namespace never gains a require capability"
        );
    }
    let file = root.join("client.cjs");
    let plugin = registry().get_plugin_for_file(&file).unwrap();
    let legacy = plugin
        .extract_symbols(&file, &std::fs::read(&file).unwrap())
        .unwrap();
    let legacy: Vec<_> = legacy
        .iter()
        .filter(|s| {
            s.import_binding
                .as_ref()
                .is_some_and(|b| b.local.as_ref() == "selected")
        })
        .collect();
    assert_eq!(legacy.len(), 1);
    assert_eq!(
        legacy[0]
            .metadata
            .get("module_system")
            .and_then(serde_json::Value::as_str),
        Some("cjs")
    );
    assert_eq!(
        legacy[0]
            .metadata
            .get("module")
            .and_then(serde_json::Value::as_str),
        Some("./provider.cjs")
    );
}

// Contract [N8](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n8), [G6](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6): provider source is identical; package scope is a producer input.
#[test]
fn n8_package_mode_edit_warm_matches_clean() {
    let directory = tempfile::tempdir().unwrap();
    let root = canonical(directory.path());
    cold_cjs_fixture(
        &root,
        "function actual(){return 1;}module.exports={chosen:actual};",
        "client.cjs",
    );
    let files = ["provider.js", "client.cjs", "decoy.cjs"];
    let provider = std::fs::read(root.join("provider.js")).unwrap();
    let client = std::fs::read(root.join("client.cjs")).unwrap();
    let cache = Arc::new(FactsCache::new());
    let (before, _) = source_files(&root, &files, Some(Arc::clone(&cache)));
    exact_calls(
        &before,
        &root,
        "client.cjs",
        "function run",
        &[("provider.js", "function actual")],
    );
    let cache_path = directory.path().join("facts.bin");
    cache.save_to_path(&cache_path).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    mode_fixture_unchanged(&root, &provider, &client, "client.cjs");
    let warm_cache = Arc::new(FactsCache::load_from_path(&cache_path).unwrap());
    assert_eq!(
        warm_cache.len(),
        files.len(),
        "real persisted pre-edit facts are loaded"
    );
    let (warm, _) = source_files(&root, &files, Some(Arc::clone(&warm_cache)));
    assert_eq!(
        warm_cache.hit_count() + warm_cache.miss_count(),
        files.len() as u64,
        "every source consults the loaded cache"
    );
    no_source_calls(&warm, &root, "client.cjs", "function run");
    let (clean, _) = source_files(&root, &files, Some(Arc::new(FactsCache::new())));
    no_source_calls(&clean, &root, "client.cjs", "function run");
    same_graph(&warm, &clean);
    // Exact cache invalidation granularity is not an oracle requirement. A
    // repeated extraction under the new profile must produce genuine hits.
    let hits = warm_cache.hit_count();
    let (repeat, _) = source_files(&root, &files, Some(Arc::clone(&warm_cache)));
    assert_eq!(warm_cache.hit_count() - hits, files.len() as u64);
    same_graph(&repeat, &clean);
}

// Contract [N8](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n8), [G7](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g7): only package.json is in the real incremental ChangeSet.
#[test]
fn n8_config_only_incremental_importer_mode_matches_clean() {
    let directory = tempfile::tempdir().unwrap();
    let root = canonical(directory.path());
    write(
        &root,
        &[
            ("package.json", r#"{"type":"commonjs"}"#),
            (
                "provider.cjs",
                "function actual(){return 1;}module.exports={chosen:actual};",
            ),
            (
                "client.js",
                "const {chosen}=require('./provider.cjs');function run(){return chosen();}",
            ),
            (
                "decoy.cjs",
                "function actual(){return 2;}module.exports={chosen:actual};",
            ),
        ],
    );
    let source_files_unchanged = [
        (
            "provider.cjs",
            std::fs::read(root.join("provider.cjs")).unwrap(),
        ),
        ("client.js", std::fs::read(root.join("client.js")).unwrap()),
    ];
    discover(&root);
    let before = snapshot(&root);
    exact_calls(
        &before,
        &root,
        "client.js",
        "function run",
        &[("provider.cjs", "function actual")],
    );
    let mut graph = CodeGraph::open_snapshot(&root.join(".rgctl/graph.snapshot.bin")).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    for (file, bytes) in &source_files_unchanged {
        assert_eq!(std::fs::read(root.join(file)).unwrap(), *bytes);
    }
    let updater = IncrementalUpdater::with_options(
        Arc::clone(registry()),
        UpdateOptions {
            cascade_depth: 0,
            show_progress: false,
            thread_count: Some(1),
            ..Default::default()
        },
    );
    updater
        .apply_change_set(
            &mut graph,
            &root,
            ChangeSet {
                changed: vec!["package.json".into()],
                ..Default::default()
            },
        )
        .unwrap();
    let updated = graph.snapshot().unwrap();
    let updated = Built {
        nodes: updated.nodes,
        edges: updated.edges,
    };
    no_source_calls(&updated, &root, "client.js", "function run");
    graph.save_snapshot(&root).unwrap();
    let persisted = snapshot(&root);
    same_graph(&updated, &persisted);
    // Remove generated state only; the changed package config and all source bytes survive.
    std::fs::remove_dir_all(root.join(".rgctl")).unwrap();
    discover(&root);
    let clean = snapshot(&root);
    no_source_calls(&clean, &root, "client.js", "function run");
    same_graph(&persisted, &clean);
}

// Contract [TS10](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts10):
// TS 5.9 Bundler compiler-source lookup: exact keys win, then longest prefix.
// This source lookup view does not assert runtime alias rewriting.
#[test]
fn ts10_paths_exact_and_longest_prefix_win() {
    for reverse in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let root = canonical(directory.path());
        let mut entries = vec![
            r#""@app/*":["broad/*"]"#,
            r#""@app/special/*":["specific/*"]"#,
            r#""@app/special/exact":["exact.ts"]"#,
        ];
        if reverse {
            entries.reverse();
        }
        let config = format!(
            r#"{{"compilerOptions":{{"target":"ES2022","module":"ESNext","moduleResolution":"Bundler","baseUrl":".","paths":{{{}}}}}}}"#,
            entries.join(",")
        );
        write(
            &root,
            &[
                ("tsconfig.json", &config),
                (
                    "client.ts",
                    "import {chosen as exact} from '@app/special/exact';import {chosen as longest} from '@app/special/item';function runExact(){return exact();}function runLongest(){return longest();}",
                ),
                ("exact.ts", "export function chosen(){return 1;}"),
                ("specific/item.ts", "export function chosen(){return 2;}"),
                ("specific/exact.ts", "export function chosen(){return 3;}"),
                (
                    "broad/special/item.ts",
                    "export function chosen(){return 4;}",
                ),
                (
                    "broad/special/exact.ts",
                    "export function chosen(){return 5;}",
                ),
                (
                    "node_modules/@app/special/package.json",
                    r#"{"name":"@app/special","types":"index.ts"}"#,
                ),
                (
                    "node_modules/@app/special/item.ts",
                    "export function chosen(){return 6;}",
                ),
                (
                    "node_modules/@app/special/exact.ts",
                    "export function chosen(){return 7;}",
                ),
            ],
        );
        let files = [
            "client.ts",
            "exact.ts",
            "specific/item.ts",
            "specific/exact.ts",
            "broad/special/item.ts",
            "broad/special/exact.ts",
            "node_modules/@app/special/item.ts",
            "node_modules/@app/special/exact.ts",
        ];
        let (built, _) = source_files(&root, &files, None);
        exact_calls(
            &built,
            &root,
            "client.ts",
            "function runExact",
            &[("exact.ts", "function chosen")],
        );
        exact_calls(
            &built,
            &root,
            "client.ts",
            "function runLongest",
            &[("specific/item.ts", "function chosen")],
        );
    }
}

// Contract [N7](../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#n7): duplicate JSON values overwrite without moving the first key position.
#[test]
fn n7_duplicate_json_key_last_value_original_position() {
    for exports in [
        r#"{"import":"./a.js","default":"./fallback.js","import":"./b.js"}"#,
        r#"{"default":"./fallback.js","import":"./a.js","import":"./b.js"}"#,
    ] {
        let directory = tempfile::tempdir().unwrap();
        let root = canonical(directory.path());
        let package = format!(r#"{{"name":"pkg","type":"module","exports":{exports}}}"#);
        write(
            &root,
            &[
                (
                    "client.mjs",
                    "import selected from 'pkg';function run(){return selected();}",
                ),
                ("node_modules/pkg/package.json", &package),
                (
                    "node_modules/pkg/a.js",
                    "export default function a(){return 1;}",
                ),
                (
                    "node_modules/pkg/b.js",
                    "export default function b(){return 2;}",
                ),
                (
                    "node_modules/pkg/fallback.js",
                    "export default function fallback(){return 3;}",
                ),
            ],
        );
        let (built, _) = source_files(
            &root,
            &[
                "client.mjs",
                "node_modules/pkg/a.js",
                "node_modules/pkg/b.js",
                "node_modules/pkg/fallback.js",
            ],
            None,
        );
        let (file, marker) = if exports.starts_with("{\"import\"") {
            ("node_modules/pkg/b.js", "function b")
        } else {
            ("node_modules/pkg/fallback.js", "function fallback")
        };
        exact_calls(
            &built,
            &root,
            "client.mjs",
            "function run",
            &[(file, marker)],
        );
    }
}
