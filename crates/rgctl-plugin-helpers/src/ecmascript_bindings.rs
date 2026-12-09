//! Shared ECMAScript value binders; type syntax/property keys are not bindings.
use rgctl_plugin_api::LexicalCallTargets;
use tree_sitter::Node;

pub fn observe<'s>(node: Node<'_>, source: &'s [u8], bindings: &mut LexicalCallTargets<'s>) {
    bindings.set_name_normalizer(|name| {
        crate::ecmascript::identifier_name(name).unwrap_or(std::borrow::Cow::Borrowed(name))
    });
    if node.kind() == "program" {
        let mut cursor = node.walk();
        if node
            .named_children(&mut cursor)
            .any(|child| matches!(child.kind(), "import_statement" | "export_statement"))
        {
            bindings.redirect_unbound_calls_in_range(node.start_byte(), node.end_byte());
        }
    }
    if node.kind() == "class" {
        if let Some(name) = node.child_by_field_name("name") {
            bindings.bind_value_in_range(name, node, source, node.start_byte(), node.end_byte());
        }
        return;
    }
    if matches!(
        node.kind(),
        "class_declaration" | "abstract_class_declaration"
    ) {
        if let (Some(name), Some((start, end))) = (
            node.child_by_field_name("name"),
            bindings.current_scope_range(),
        ) {
            bindings.bind_value_in_range(name, node, source, start, end);
        }
        return;
    }
    if node.kind() == "catch_clause" {
        if let Some(parameter) = node.child_by_field_name("parameter") {
            bind_pattern(parameter, node, source, bindings);
        }
        return;
    }
    if !matches!(
        node.kind(),
        "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "method_definition"
    ) || node.child_by_field_name("body").is_none()
    {
        return;
    }
    if matches!(node.kind(), "function_expression" | "generator_function") {
        if let Some(name) = node.child_by_field_name("name") {
            // This spelling is private to the expression, even when the graph
            // displays the outer assignment name for the same declaration.
            bindings.bind_callable_in_range(name, node, source, node.start_byte(), node.end_byte());
        }
    }
    if let Some(parameters) = node
        .child_by_field_name("parameters")
        .or_else(|| node.child_by_field_name("parameter"))
    {
        bind_pattern(parameters, node, source, bindings);
    }
}

/// Visit binding positions only: property keys, default expressions, computed
/// accesses, and callback type syntax do not introduce values into this scope.
fn bind_pattern<'s>(
    pattern: Node<'_>,
    scope: Node<'_>,
    source: &'s [u8],
    bindings: &mut LexicalCallTargets<'s>,
) {
    let mut pending = vec![(pattern, 0usize)];
    while let Some((node, depth)) = pending.pop() {
        if depth > 2048 {
            continue;
        }
        match node.kind() {
            "identifier" | "shorthand_property_identifier_pattern" => {
                bindings.bind_value_in_range(
                    node,
                    node,
                    source,
                    scope.start_byte(),
                    scope.end_byte(),
                );
            }
            "pair_pattern" => {
                if let Some(value) = node.child_by_field_name("value") {
                    pending.push((value, depth + 1));
                }
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                if let Some(left) = node.child_by_field_name("left") {
                    pending.push((left, depth + 1));
                }
            }
            "required_parameter" | "optional_parameter" => {
                if let Some(pattern) = node
                    .child_by_field_name("pattern")
                    .or_else(|| node.child_by_field_name("name"))
                {
                    pending.push((pattern, depth + 1));
                }
            }
            "rest_pattern" => {
                if let Some(argument) = node.named_child(0) {
                    pending.push((argument, depth + 1));
                }
            }
            "formal_parameters" | "object_pattern" | "array_pattern" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    pending.push((child, depth + 1));
                }
            }
            _ => {}
        }
    }
}
