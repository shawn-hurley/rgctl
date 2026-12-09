//! Borrowed per-file source proofs shared by the single ECMAScript selector.
//! These records describe source declarations and reference operations; they do
//! not model runtime heap objects or add graph/schema observation interfaces.
pub(crate) use super::ecmascript_builtin_calls::SourceFacts;
use rgctl_plugin_api::StandardCallable;
use tree_sitter::Node;

#[derive(Clone, Copy, Debug)]
pub(crate) enum CallableProof<'a> {
    Intrinsic(StandardCallable),
    Source {
        declaration: Node<'a>,
        constructible: bool,
        is_class: bool,
        bound: bool,
    },
    NonCallable,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AccessorKind {
    Get,
    Set,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct AccessorEffect<'a> {
    pub(crate) site: Node<'a>,
    pub(crate) target: Node<'a>,
    pub(crate) kind: AccessorKind,
}

/// Source reference operations are distinct from accessor declaration kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ReferenceOperation {
    Get,
    Set,
    Delete,
    Has,
    HasInstance,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReferenceEffect<'a> {
    pub(crate) site: Node<'a>,
    /// Existing reference endpoints are resolved in the source inventory;
    /// binary protocols retain their site until actual receiver context exists.
    pub(crate) target: Option<Node<'a>>,
    pub(crate) operation: ReferenceOperation,
}
