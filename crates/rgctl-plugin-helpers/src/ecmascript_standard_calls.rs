//! Standard callback operand roles, independent of callee selection.
use rgctl_plugin_api::StandardCallable;
use std::sync::OnceLock;
use tree_sitter::Node;

pub(crate) fn callback_reference(api: StandardCallable, call: Node<'_>) -> Option<Node<'_>> {
    static PROMISE: OnceLock<StandardCallable> = OnceLock::new();
    let promise = PROMISE.get_or_init(|| {
        StandardCallable::from_qualified_name("Promise").expect("fixed ECMAScript catalog identity")
    });
    // Promise's ordinary [[Call]] throws before invoking its executor. Aliases
    // retain canonical API identity; the native syntax retains construction.
    if api == *promise && call.kind() != "new_expression" {
        return None;
    }
    if let Some(index) = api.callback_argument() {
        let arguments = call.child_by_field_name("arguments")?;
        let mut cursor = arguments.walk();
        let mut position = 0;
        for argument in arguments.named_children(&mut cursor) {
            if argument.kind() == "comment" {
                continue;
            }
            // A spread before this slot has unknown arity. Later written
            // expressions do not establish the callback's actual position.
            if argument.kind() == "spread_element" {
                return None;
            }
            if position == index {
                return Some(argument);
            }
            position += 1;
        }
        None
    } else {
        super::ecmascript_invocations::callback_reference(api, call)
    }
}
