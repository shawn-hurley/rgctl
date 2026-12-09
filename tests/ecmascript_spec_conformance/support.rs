use rgctl_extraction::{Extractor, GraphBuilder};
use rgctl_graph::schema::{Edge, EdgeType, Node, NodeType};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub sources: Vec<(String, String)>,
    pub extractions: Vec<rgctl_extraction::FileExtraction>,
    pub root: PathBuf,
}
impl Graph {
    pub fn build(sources: &[(&str, &str)]) -> Self {
        Self::build_in(Path::new("/ecma-spec"), sources, true, true)
    }
    /// Recovery fixtures deliberately retain parser error regions.
    pub fn recovered(sources: &[(&str, &str)]) -> Self {
        Self::build_in(Path::new("/ecma-spec"), sources, true, false)
    }
    pub(super) fn registry() -> &'static Arc<rgctl_registry::LanguageRegistry> {
        static REGISTRY: OnceLock<Arc<rgctl_registry::LanguageRegistry>> = OnceLock::new();
        REGISTRY.get_or_init(|| Arc::new(rgctl_languages::default_registry()))
    }
    /// Physical host/compiler fixtures preserve their literal source goal and
    /// load real package/tsconfig files from the same extraction repository root.
    pub fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Self) {
        let temp = tempfile::tempdir().unwrap();
        for (file, text) in files {
            let path = temp.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let sources: Vec<_> = files
            .iter()
            .copied()
            .filter(|(file, _)| {
                matches!(
                    Path::new(file).extension().and_then(|s| s.to_str()),
                    Some("js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx")
                )
            })
            .collect();
        let graph = Self::build_in(temp.path(), &sources, false, true);
        (temp, graph)
    }
    fn build_in(root: &Path, sources: &[(&str, &str)], module: bool, valid: bool) -> Self {
        let registry = Self::registry();
        let extractor = Extractor::new(Arc::clone(registry)).with_repo_root(root);
        let sources: Vec<(String, String)> = sources
            .iter()
            .map(|(file, source)| {
                let text = if module && !file.ends_with(".cjs") {
                    format!("{source}\nexport {{}};\n")
                } else {
                    source.to_string()
                };
                (file.to_string(), text)
            })
            .collect();
        let extractions: Vec<_> = sources
            .iter()
            .map(|(file, source)| {
                let path = root.join(file);
                let plugin = registry
                    .get_plugin_for_file(&path)
                    .expect("fixture language");
                let tree = rgctl_plugin_helpers::parse_source(
                    source.as_bytes(),
                    &path,
                    plugin.grammar().unwrap(),
                )
                .unwrap();
                assert!(
                    !valid || !tree.root_node().has_error(),
                    "invalid syntax in {file}: {}",
                    tree.root_node().to_sexp()
                );
                extractor
                    .extract_file_with_source(&path, source.as_bytes().to_vec())
                    .unwrap()
            })
            .collect();
        let mut builder = GraphBuilder::new();
        extractor
            .populate_graph(&extractions, &mut builder)
            .unwrap();
        let (nodes, edges) = builder.into_graph();
        Self {
            nodes,
            edges,
            sources,
            extractions,
            root: root.to_path_buf(),
        }
    }
    pub fn declaration(&self, file: &str, marker: &str) -> &Node {
        let source = &self.sources.iter().find(|(f, _)| f == file).unwrap().1;
        assert_eq!(
            source.matches(marker).count(),
            1,
            "unique source anchor {marker}"
        );
        let start = source.find(marker).unwrap() as u32;
        let end = start + marker.len() as u32;
        let path = self.root.join(file);
        let path = path.to_str().unwrap();
        let mut candidates: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| {
                matches!(n.node_type, NodeType::Function | NodeType::Class)
                    && n.file_path.as_deref() == Some(path)
                    && n.start_byte
                        .zip(n.end_byte)
                        .is_some_and(|(a, b)| a <= start && b >= end)
            })
            .collect();
        candidates.sort_by_key(|n| n.end_byte.unwrap() - n.start_byte.unwrap());
        let selected = candidates.first().unwrap_or_else(|| {
            panic!(
                "missing source declaration {file}:{marker}; {:#?}",
                self.nodes
            )
        });
        assert!(
            candidates.get(1).is_none_or(
                |n| n.start_byte != selected.start_byte || n.end_byte != selected.end_byte
            ),
            "ambiguous declaration identity"
        );
        selected
    }
    pub fn standard(&self, qualified: &str) -> &Node {
        let found: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| {
                n.node_type == NodeType::Function && n.qualified_name.as_deref() == Some(qualified)
            })
            .collect();
        assert_eq!(
            found.len(),
            1,
            "one standard callable {qualified}; {:#?}",
            self.nodes
        );
        assert!(
            found[0]
                .file_path
                .as_deref()
                .is_some_and(|p| p.starts_with("<ecmascript:")),
            "standard API must not impersonate a source declaration"
        );
        found[0]
    }
    /// Complete source-declaration target set; unresolved external placeholders are
    /// allowed but cannot substitute for any required source target or intrinsic.
    pub fn source_calls(&self, caller: &Node, expected: &[&Node]) {
        let source_ids: BTreeSet<_> = self
            .nodes
            .iter()
            .filter(|n| {
                n.file_path
                    .as_deref()
                    .is_some_and(|p| Path::new(p).starts_with(&self.root))
                    && matches!(n.node_type, NodeType::Function | NodeType::Class)
            })
            .map(|n| n.id)
            .collect();
        let actual: BTreeSet<_> = self
            .edges
            .iter()
            .filter(|e| {
                e.from == caller.id && e.edge_type == EdgeType::Calls && source_ids.contains(&e.to)
            })
            .map(|e| e.to)
            .collect();
        let wanted: BTreeSet<_> = expected.iter().map(|n| n.id).collect();
        assert_eq!(
            actual, wanted,
            "exact source targets of {:?}; nodes={:#?}; edges={:#?}",
            caller.qualified_name, self.nodes, self.edges
        );
    }
    pub fn source(&self, file: &str) -> &str {
        &self
            .sources
            .iter()
            .find(|(name, _)| name == file)
            .unwrap()
            .1
    }
    /// Re-resolve a subset of original call facts. This derives site-selected
    /// candidates from extraction, not a fixture-supplied InvocationTarget.
    pub fn at_site(&self, file: &str, start: usize, end: usize) -> Self {
        fn offset(source: &[u8], line: usize, column: usize) -> Option<usize> {
            let mut at = 0;
            for _ in 0..line.checked_sub(1)? {
                at += source.get(at..)?.iter().position(|b| *b == b'\n')? + 1;
            }
            at.checked_add(column).filter(|end| *end <= source.len())
        }
        let mut extractions = self.extractions.clone();
        for extraction in &mut extractions {
            let path_matches = extraction.path == self.root.join(file);
            let bytes = &extraction.source;
            let span = |relation: &rgctl_plugin_api::Relation| {
                let location = &relation.location;
                offset(bytes, location.start_line, location.start_column).zip(offset(
                    bytes,
                    location.end_line,
                    location.end_column,
                ))
            };
            // Original invocation spans and callback-reference spans already
            // distinguish nested prefix calls. Select the callback's smallest
            // containing matching invocation; no expected target is injected.
            let invocations: Vec<_> = extraction
                .relations
                .iter()
                .filter_map(|relation| {
                    let call = relation.standard_call.as_deref()?;
                    (call.role == rgctl_plugin_api::StandardCallRole::Invocation).then_some((
                        relation.from.clone(),
                        relation.from_identity_discriminator.clone(),
                        call.callable,
                        call.invocation_start_byte,
                        span(relation)?,
                    ))
                })
                .collect();
            extraction.relations.retain(|relation| {
                if relation.relation_type != rgctl_plugin_api::RelationType::Calls {
                    return true;
                }
                if !path_matches {
                    return false;
                }
                let reference = span(relation);
                if let Some(call) = relation.standard_call.as_deref()
                    && call.role == rgctl_plugin_api::StandardCallRole::Callback
                {
                    let Some((reference_start, reference_end)) = reference else {
                        return false;
                    };
                    let owner = invocations
                        .iter()
                        .filter(|(from, identity, api, begin, (a, b))| {
                            from == &relation.from
                                && identity == &relation.from_identity_discriminator
                                && *api == call.callable
                                && *begin == call.invocation_start_byte
                                && *a <= reference_start
                                && reference_end <= *b
                        })
                        .min_by_key(|(_, _, _, _, (a, b))| b - a)
                        .map(|(_, _, _, _, bounds)| *bounds);
                    return owner == Some((start, end));
                }
                reference == Some((start, end))
            });
        }
        let extractor = Extractor::new(Arc::clone(Self::registry())).with_repo_root(&self.root);
        let mut builder = GraphBuilder::new();
        extractor
            .populate_graph(&extractions, &mut builder)
            .unwrap();
        let (nodes, edges) = builder.into_graph();
        Self {
            nodes,
            edges,
            sources: self.sources.clone(),
            extractions,
            root: self.root.clone(),
        }
    }
    pub fn calls(&self, caller: &Node, expected: &[&Node]) {
        let actual: BTreeSet<_> = self
            .edges
            .iter()
            .filter(|e| e.from == caller.id && e.edge_type == EdgeType::Calls)
            .map(|e| e.to)
            .collect();
        let wanted: BTreeSet<_> = expected.iter().map(|n| n.id).collect();
        assert_eq!(
            actual, wanted,
            "exact targets of {:?}; nodes={:#?}; edges={:#?}",
            caller.qualified_name, self.nodes, self.edges
        );
    }
}

pub fn local(ext: &str, source: &str, expectations: &[(&str, &[&str])]) {
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(&file, source)]);
    for (caller, targets) in expectations {
        let expected: Vec<_> = targets
            .iter()
            .map(|marker| graph.declaration(&file, marker))
            .collect();
        graph.source_calls(graph.declaration(&file, caller), &expected);
    }
}

macro_rules! dual_case {
    ($js:ident,$ts:ident,$source:expr,$expected:expr) => {
        #[test]
        fn $js() {
            super::support::local("js", $source, $expected);
        }
        #[test]
        fn $ts() {
            super::support::local("ts", $source, $expected);
        }
    };
}
pub(super) use dual_case;
