//! Typed builtin identity projection contract, frozen before implementation.
use super::*;
use rgctl_graph::{CodeGraph, schema::Node};
use rgctl_plugin_api::StandardCallable;

fn builtin(api: StandardCallable) -> Node {
    Node::new(NodeType::Function, api.qualified_name())
        .with_qualified_name(api.qualified_name())
        .with_file_path(api.profile())
        .with_label("standard_library".into())
}
fn project(nodes: Vec<Node>) -> CallGraph {
    let mut graph = CodeGraph::new();
    graph.load(nodes, Vec::new()).unwrap();
    CallGraph::from_backend(graph.backend()).unwrap()
}

// Contract [I1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [I2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2): every fixed-edition callable has its canonical typed identity.
#[test]
fn i1_i2_every_catalog_identity_projects_from_memory() {
    let nodes: Vec<_> = StandardCallable::catalog().map(builtin).collect();
    let identities: HashSet<_> = nodes.iter().map(|node| node.id).collect();
    assert_eq!(identities.len(), nodes.len(), "canonical IDs are distinct");
    let graph = project(nodes);
    assert_eq!(graph.function_count(), StandardCallable::catalog().count());
    for api in StandardCallable::catalog() {
        assert_eq!(
            graph.standard_callable(builtin(api).id),
            Some(api),
            "{}",
            api.qualified_name()
        );
    }
}

// Contract [I1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [I2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2): name, profile, or label alone cannot certify a source function.
#[test]
fn i1_i2_source_and_classification_lookalikes_stay_unclassified() {
    let api = StandardCallable::EcmaArrayMap;
    let canonical = builtin(api);
    let lookalikes = vec![
        Node::new(NodeType::Function, api.qualified_name())
            .with_qualified_name(api.qualified_name())
            .with_file_path("/source/ordinary.js"),
        Node::new(NodeType::Function, "ordinary")
            .with_qualified_name("ordinary")
            .with_file_path(api.profile()),
        Node::new(NodeType::Function, api.qualified_name())
            .with_qualified_name(api.qualified_name())
            .with_file_path("/source/labelled.js")
            .with_label("standard_library".into()),
        Node::new(NodeType::Function, api.qualified_name())
            .with_qualified_name(api.qualified_name())
            .with_file_path(api.profile()),
        {
            let mut node = canonical.clone();
            node.id = Uuid::new_v4();
            node
        },
        Node::new(NodeType::Function, api.qualified_name())
            .with_qualified_name(api.qualified_name())
            .with_file_path("<ecmascript:2026>")
            .with_label("standard_library".into()),
    ];
    for node in lookalikes {
        let id = node.id;
        let control = builtin(StandardCallable::EcmaReflectApply);
        let control_id = control.id;
        let graph = project(vec![node, control]);
        assert_eq!(graph.standard_callable(id), None, "lookalike {id}");
        assert_eq!(
            graph.standard_callable(control_id),
            Some(StandardCallable::EcmaReflectApply)
        );
    }
}

// Contract [I1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [G3](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g3): synthetic classification cannot override a real source anchor.
#[test]
fn i1_g3_each_source_coordinate_blocks_builtin_classification() {
    let api = StandardCallable::EcmaArrayMap;
    for coordinate in 0..7 {
        let mut node = builtin(api);
        match coordinate {
            0 => node.start_line = Some(0),
            1 => node.end_line = Some(0),
            2 => node.start_byte = Some(0),
            3 => node.end_byte = Some(0),
            4 => node.name_rel_offset = Some(0),
            5 => node.name_span_overflow = Some((0, 0)),
            6 => node.name_token_len = Some(0),
            _ => unreachable!(),
        }
        let id = node.id;
        assert_eq!(
            project(vec![node]).standard_callable(id),
            None,
            "coordinate {coordinate}; zero is a valid source value"
        );
    }
}

// Contract [I1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [I2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i2): public display columns do not redefine established identity.
#[test]
fn i1_i2_projected_identity_survives_display_changes_and_clone() {
    let mut graph = project(StandardCallable::catalog().map(builtin).collect());
    for name in &mut graph.names {
        *name = "display only".into();
    }
    for path in &mut graph.file_paths {
        *path = "/display/only".into();
    }
    let cloned = graph.clone();
    for api in StandardCallable::catalog() {
        let id = builtin(api).id;
        assert_eq!(graph.standard_callable(id), Some(api));
        assert_eq!(cloned.standard_callable(id), Some(api));
    }
}

// Contract [I1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [G3](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g3): a catalog UUID must actually belong to a function in this view.
#[test]
fn i1_g3_absent_and_nonfunction_vertices_have_no_builtin_identity() {
    let api = StandardCallable::EcmaArrayMap;
    let id = builtin(api).id;
    assert_eq!(CallGraph::default().standard_callable(id), None);
    let mut class = builtin(api);
    class.node_type = NodeType::Class;
    assert_eq!(project(vec![class]).standard_callable(id), None);
}

// Contract [I1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i1), [G6](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g6): cold snapshot loading reconstructs the same typed identities.
#[test]
fn i1_g6_catalog_identity_survives_snapshot_roundtrip() {
    let directory = tempfile::tempdir().unwrap();
    let mut source = CodeGraph::new();
    source
        .load(
            StandardCallable::catalog().map(builtin).collect(),
            Vec::new(),
        )
        .unwrap();
    let original = CallGraph::from_backend(source.backend()).unwrap();
    let path = source.save_snapshot(directory.path()).unwrap();
    let loaded = CodeGraph::open_snapshot(&path).unwrap();
    let restored = CallGraph::from_backend(loaded.backend()).unwrap();
    assert_eq!(original.function_count(), restored.function_count());
    assert_eq!(
        source.backend().all_edges().unwrap().len(),
        loaded.backend().all_edges().unwrap().len()
    );
    for api in StandardCallable::catalog() {
        let id = builtin(api).id;
        assert_eq!(original.standard_callable(id), Some(api));
        assert_eq!(restored.standard_callable(id), Some(api));
    }
}
