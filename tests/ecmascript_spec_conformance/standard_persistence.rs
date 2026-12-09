//! Shared standard-call facts must survive real cache and public JSON paths.
use super::support::Graph;
use rgctl_extraction::{Extractor, FactsCache, FileExtraction, GraphBuilder};
use rgctl_graph::schema::EdgeType;
use std::{collections::BTreeSet, sync::Arc};
fn assemble(extractor: &Extractor, extractions: Vec<FileExtraction>, base: &Graph) -> Graph {
    let mut builder = GraphBuilder::new();
    extractor
        .populate_graph(&extractions, &mut builder)
        .unwrap();
    let (nodes, edges) = builder.into_graph();
    Graph {
        nodes,
        edges,
        extractions,
        sources: base.sources.clone(),
        root: base.root.clone(),
    }
}
fn cache_standard_calls(ext: &str) {
    let provider = format!("provider.{ext}");
    let client = format!("client.{ext}");
    let source = format!(
        "import {{actual}} from './{provider}';export function run(){{return [1].map(actual);}}"
    );
    let (_directory, base) = Graph::project(&[
        (&provider, "export function actual(value){return value;}"),
        (&client, &source),
    ]);
    let cache = Arc::new(FactsCache::new());
    let extractor = Extractor::new(Arc::clone(Graph::registry()))
        .with_repo_root(&base.root)
        .with_facts_cache(Arc::clone(&cache));
    let extract = |extractor: &Extractor| {
        base.sources
            .iter()
            .map(|(file, source)| {
                extractor
                    .extract_file_with_source(&base.root.join(file), source.as_bytes().to_vec())
                    .unwrap()
            })
            .collect()
    };
    let cold = assemble(&extractor, extract(&extractor), &base);
    assert_eq!(cache.miss_count(), 2);
    let path = base.root.join("facts.bin");
    cache.save_to_path(&path).unwrap();
    let cache = Arc::new(FactsCache::load_from_path(&path).unwrap());
    let warm_extractor = Extractor::new(Arc::clone(Graph::registry()))
        .with_repo_root(&base.root)
        .with_facts_cache(Arc::clone(&cache));
    let warm = assemble(&warm_extractor, extract(&warm_extractor), &base);
    assert_eq!(cache.hit_count(), 2, "real persisted fact hits");
    let facts = |graph: &Graph| {
        graph
            .extractions
            .iter()
            .flat_map(|e| &e.relations)
            .filter(|r| r.standard_call.is_some())
            .map(|r| {
                serde_json::to_string(&(r.from.as_str(), &r.standard_call, &r.location)).unwrap()
            })
            .collect::<BTreeSet<_>>()
    };
    assert!(
        facts(&cold).len() >= 2,
        "fixture contains invocation and callback provenance"
    );
    assert_eq!(
        facts(&cold),
        facts(&warm),
        "API/role/span/site facts survive serialization and rebase"
    );
    for graph in [&cold, &warm] {
        let map = graph.standard("Array.prototype.map");
        graph.calls(graph.declaration(&client, "function run"), &[map]);
        graph.source_calls(map, &[graph.declaration(&provider, "function actual")]);
    }
    let calls = |graph: &Graph| {
        graph
            .edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::Calls)
            .map(|e| (e.from, e.to))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(calls(&cold), calls(&warm));
}
fn cli_json(root: &std::path::Path, args: &[&str]) -> serde_json::Value {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_rgctl"))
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
fn standard_json_parity(ext: &str) {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(format!("case.{ext}")),"function leaf(){}function actual(value){leaf();return value;}function map(){}function run(){return [1].map(actual);}").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_rgctl"))
        .current_dir(root.path())
        .args(["discover", "."])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let graph = rgctl_graph::CodeGraph::open_snapshot(
        &rgctl_graph::snapshot::MmappedGraphSnapshot::default_path(root.path()),
    )
    .unwrap();
    let snapshot = graph.snapshot().unwrap();
    let choose = |name: &str| {
        let nodes: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|n| {
                n.name.as_str() == name
                    && n.file_path
                        .as_deref()
                        .is_some_and(|p| !p.starts_with("<ecmascript:"))
            })
            .collect();
        assert_eq!(nodes.len(), 1);
        nodes[0].id
    };
    let maps: Vec<_> = snapshot
        .nodes
        .iter()
        .filter(|n| {
            n.qualified_name.as_deref() == Some("Array.prototype.map")
                && n.file_path
                    .as_deref()
                    .is_some_and(|p| p.starts_with("<ecmascript:"))
        })
        .collect();
    assert_eq!(maps.len(), 1);
    let map = maps[0].id;
    let calls: BTreeSet<_> = snapshot
        .edges
        .iter()
        .filter(|e| e.edge_type == EdgeType::Calls)
        .map(|e| (e.from, e.to))
        .collect();
    let run = choose("run");
    let actual = choose("actual");
    let leaf = choose("leaf");
    assert_eq!(
        calls,
        BTreeSet::from([(run, map), (map, actual), (actual, leaf)])
    );
    for (id, incoming) in [(run, false), (map, false), (map, true), (actual, true)] {
        let text = id.to_string();
        let key = if incoming { "callers" } else { "callees" };
        let doc = cli_json(root.path(), &[key, &text]);
        let observed: BTreeSet<_> = doc[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| uuid::Uuid::parse_str(row["id"].as_str().unwrap()).unwrap())
            .collect();
        let expected: BTreeSet<_> = calls
            .iter()
            .filter_map(|&(from, to)| {
                if incoming && to == id {
                    Some(from)
                } else if !incoming && from == id {
                    Some(to)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            observed, expected,
            "public {key} retains typed builtin/source identities"
        );
    }
    let doc = cli_json(root.path(), &["relations", "--edge", "calls"]);
    let observed: BTreeSet<_> = doc["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            (
                uuid::Uuid::parse_str(edge["source"]["id"].as_str().unwrap()).unwrap(),
                uuid::Uuid::parse_str(edge["target"]["id"].as_str().unwrap()).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        observed, calls,
        "public calls relations match typed snapshot exactly"
    );
}
// Contract: [G6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn g6_js_standard_callback_provenance_survives_real_disk_facts_hit() {
    cache_standard_calls("js");
}
// Contract: [G6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6)
// Contract: [I2](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2)
#[test]
fn g6_ts_standard_callback_provenance_survives_real_disk_facts_hit() {
    cache_standard_calls("ts");
}
// Contract: [G9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g9)
#[test]
fn g9_js_standard_api_source_callback_public_json_matches_typed_snapshot() {
    standard_json_parity("js");
}
// Contract: [G9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g9)
#[test]
fn g9_ts_standard_api_source_callback_public_json_matches_typed_snapshot() {
    standard_json_parity("ts");
}
