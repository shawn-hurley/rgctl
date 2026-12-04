//! Source-to-final-graph helpers for ECMAScript contract tests.

use rgctl_extraction::{Extractor, GraphBuilder};
use rgctl_graph::schema::{Edge, EdgeType, Node, NodeType};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{Arc, OnceLock},
};

pub struct ContractGraph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    sources: Vec<(String, String)>,
}

impl ContractGraph {
    pub fn build(sources: &[(&str, &str)]) -> Self {
        static REGISTRY: OnceLock<Arc<rgctl_registry::LanguageRegistry>> = OnceLock::new();
        let registry = REGISTRY.get_or_init(|| Arc::new(rgctl_languages::default_registry()));
        let extractor = Extractor::new(Arc::clone(registry)).with_repo_root("/repo");
        let extractions: Vec<_> = sources
            .iter()
            .map(|(file, source)| {
                let path = Path::new("/repo").join(file);
                let plugin = registry.get_plugin_for_file(&path).expect("fixture plugin");
                let tree = rgctl_plugin_helpers::parse_source(
                    source.as_bytes(),
                    &path,
                    plugin.grammar().expect("grammar"),
                )
                .expect("parse fixture");
                assert!(
                    !tree.root_node().has_error(),
                    "invalid fixture {file}: {}",
                    tree.root_node().to_sexp()
                );
                extractor
                    .extract_file_with_source(&path, source.as_bytes().to_vec())
                    .expect("extract fixture")
            })
            .collect();
        let mut builder = GraphBuilder::new();
        builder.set_materialize_fields(true);
        extractor
            .populate_graph(&extractions, &mut builder)
            .expect("build graph");
        let (nodes, edges) = builder.into_graph();
        Self {
            nodes,
            edges,
            sources: sources
                .iter()
                .map(|(f, s)| ((*f).to_owned(), (*s).to_owned()))
                .collect(),
        }
    }

    pub fn declaration(&self, file: &str, kind: NodeType, marker: &str) -> &Node {
        let source = &self
            .sources
            .iter()
            .find(|(f, _)| f == file)
            .expect("fixture source")
            .1;
        assert_eq!(
            source.matches(marker).count(),
            1,
            "unique declaration marker {file}:{marker}"
        );
        let start = source.find(marker).unwrap() as u32;
        let end = start + marker.len() as u32;
        let path = format!("/repo/{file}");
        let found: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| {
                n.node_type == kind
                    && n.file_path.as_deref() == Some(path.as_str())
                    && n.start_byte.is_some_and(|s| s <= start)
                    && n.end_byte.is_some_and(|e| end <= e)
            })
            .collect();
        assert_eq!(
            found.len(),
            1,
            "exact source declaration {file}:{marker}; nodes={:#?}",
            self.nodes
        );
        found[0]
    }

    pub fn functions(&self, file: &str, expected: &[(&str, &str)]) {
        let path = format!("/repo/{file}");
        let actual: BTreeSet<_> = self
            .nodes
            .iter()
            .filter(|n| {
                n.node_type == NodeType::Function && n.file_path.as_deref() == Some(path.as_str())
            })
            .map(|n| n.id)
            .collect();
        let wanted: BTreeSet<_> = expected
            .iter()
            .map(|(name, marker)| {
                let n = self.declaration(file, NodeType::Function, marker);
                if !name.is_empty() {
                    assert_eq!(n.name.as_str(), *name);
                }
                n.id
            })
            .collect();
        assert_eq!(wanted.len(), expected.len(), "distinct source callables");
        assert_eq!(actual, wanted, "exact callable inventory for {file}");
    }

    pub fn edges(&self, from: &Node, kind: EdgeType, expected: &[&Node]) {
        let actual: BTreeSet<_> = self
            .edges
            .iter()
            .filter(|e| e.from == from.id && e.edge_type == kind)
            .map(|e| e.to)
            .collect();
        let wanted: BTreeSet<_> = expected.iter().map(|n| n.id).collect();
        assert_eq!(
            actual, wanted,
            "exact {kind:?} targets of {:?}; graph={:#?}",
            from.qualified_name, self.edges
        );
    }

    pub fn builtin(&self, qualified_name: &str) -> &Node {
        let matches: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| {
                n.node_type == NodeType::Function
                    && n.qualified_name.as_deref() == Some(qualified_name)
            })
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "one proven standard API callable {qualified_name}; nodes={:#?}",
            self.nodes
        );
        matches[0]
    }
}

pub fn fixture(language: &str, relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("rgctl-tests/ecommerce-{language}/{relative}"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("required fixture {}: {error}", path.display()))
}
