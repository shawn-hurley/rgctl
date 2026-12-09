//! TypeScript binding patterns and private function-expression names.
use rgctl_plugin_api::{CallBinding, CallNamespace, LanguageSemantics};
use tree_sitter::Node;

pub(crate) static SEMANTICS: LanguageSemantics = LanguageSemantics {
    version: 34,
    ..LanguageSemantics::new(
        "typescript",
        CallNamespace::Values,
        true,
        rgctl_plugin_helpers::ecmascript_bindings::observe,
    )
};

/// Classify syntax before any same-name callable lookup. Imports and declared
/// namespaces may authorize a qualified binding after lexical visibility runs.
pub(crate) fn call_binding(node: Node<'_>) -> CallBinding {
    let Some(mut function) = node.child_by_field_name("function") else {
        return CallBinding::Unresolved;
    };
    if function.kind() == "instantiation_expression" {
        let Some(inner) = function
            .child_by_field_name("function")
            .or_else(|| function.named_child(0))
        else {
            return CallBinding::Unresolved;
        };
        function = inner;
    }
    match function.kind() {
        "identifier" => CallBinding::Named,
        "member_expression" | "subscript_expression" => CallBinding::Receiver,
        _ => CallBinding::Unresolved,
    }
}

/// Source-declared namespaces share the value namespace, but require their
/// written receiver to disambiguate same-named members in other namespaces.
pub(crate) struct NamespaceCalls<'a> {
    names: std::collections::HashSet<&'a str>,
}
impl<'a> NamespaceCalls<'a> {
    pub(crate) fn new(symbols: &'a [rgctl_plugin_api::Symbol]) -> Self {
        Self {
            names: symbols
                .iter()
                .filter(|symbol| symbol.symbol_type == rgctl_plugin_api::SymbolType::Module)
                .flat_map(|symbol| {
                    std::iter::once(symbol.name.as_str()).chain(symbol.qualified_name.as_deref())
                })
                .collect(),
        }
    }
    pub(crate) fn annotate(
        &self,
        call: Node<'_>,
        source: &[u8],
        values: &rgctl_plugin_api::BindingVisibility<'_>,
        relations: &mut [rgctl_plugin_api::Relation],
    ) {
        let Some(function) = call.child_by_field_name("function") else {
            return;
        };
        if function.kind() != "member_expression" {
            return;
        }
        let Some(object) = function.child_by_field_name("object") else {
            return;
        };
        if object.kind() != "identifier" {
            return;
        }
        let Ok(owner) = object.utf8_text(source) else {
            return;
        };
        if !self.names.contains(owner)
            || values
                .binding_at(owner, call.start_byte())
                .is_some_and(|binding| {
                    // A declared function and namespace merge in the value space.
                    // Parameters and ordinary values still mask the namespace.
                    !binding.function_declaration || !binding.callable
                })
        {
            return;
        }
        let Some(property) = function.child_by_field_name("property") else {
            return;
        };
        if property.kind() != "property_identifier" {
            return;
        }
        let Ok(member) = property.utf8_text(source) else {
            return;
        };
        for relation in relations {
            if relation.relation_type == rgctl_plugin_api::RelationType::Calls
                && !relation.indirect_call
                && relation.import_call.is_none()
            {
                let target = format!("{owner}.{member}");
                relation.to = target.clone();
                relation.to_qualified_hint = Some(target);
                relation.to_type_hint = None;
                relation.to_identity_discriminator = None;
                relation.inferred_callable_owner = false;
                relation.call_binding = CallBinding::Qualified;
            }
        }
    }
}
