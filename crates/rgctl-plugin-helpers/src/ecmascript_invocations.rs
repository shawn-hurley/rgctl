//! Invocation-adapter operand roles. Callable identity comes from SourceFacts.
use rgctl_plugin_api::StandardCallable;
use tree_sitter::Node;

pub(crate) fn callback_reference(api: StandardCallable, call: Node<'_>) -> Option<Node<'_>> {
    match api {
        StandardCallable::EcmaFunctionCall | StandardCallable::EcmaFunctionApply => {
            super::ecmascript_receivers::unparen(call.child_by_field_name("function")?)
                .child_by_field_name("object")
        }
        StandardCallable::EcmaReflectApply | StandardCallable::EcmaReflectConstruct => {
            call.child_by_field_name("arguments")?.named_child(0)
        }
        _ => None,
    }
}

/// Effective this argument of the supported written Function.call adapter.
/// Comments are not argument slots; a spread prevents positional proof.
pub(crate) fn callback_receiver(api: StandardCallable, call: Node<'_>) -> Option<Node<'_>> {
    if api != StandardCallable::EcmaFunctionCall {
        return None;
    }
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let first = arguments
        .named_children(&mut cursor)
        .find(|argument| argument.kind() != "comment")?;
    (first.kind() != "spread_element").then_some(first)
}
