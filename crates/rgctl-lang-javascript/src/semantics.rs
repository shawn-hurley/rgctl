//! JavaScript binding patterns and private function-expression names.
use rgctl_plugin_api::{
    CallFileIndex, CallNamespace, LanguageSemantics, QualifiedNameOrigin, Symbol, SymbolType,
};
use tree_sitter::Node;

pub(crate) static SEMANTICS: LanguageSemantics = LanguageSemantics {
    version: 6,
    ..LanguageSemantics::new(
        "javascript",
        CallNamespace::Values,
        true,
        rgctl_plugin_helpers::ecmascript_bindings::observe,
    )
};

pub(crate) use rgctl_plugin_helpers::ecmascript_receivers::ReceiverTargets;

/// Per-file dispatch evidence, built once rather than scanning symbols per call.
pub(crate) struct CallTargets<'a> {
    pub(crate) file_index: CallFileIndex<'a>,
    class_owners: std::collections::HashSet<&'a str>,
}

impl<'a> CallTargets<'a> {
    pub(crate) fn new(file: &'a std::path::Path, symbols: &'a [Symbol]) -> Self {
        let mut class_owners = std::collections::HashSet::new();
        for symbol in symbols {
            if symbol.symbol_type == SymbolType::Class {
                class_owners.insert(symbol.name.as_str());
                if let Some(name) = symbol.qualified_name.as_deref() {
                    class_owners.insert(name);
                }
            }
        }
        Self {
            file_index: CallFileIndex::new(file, symbols),
            class_owners,
        }
    }

    /// `#` belongs to the private property name, not an owner separator.
    /// Only a caller with a known lexical class owner supplies this hint.
    pub(crate) fn private_this_target(
        &self,
        call: Node<'_>,
        source: &[u8],
        caller: &Symbol,
    ) -> Option<String> {
        if caller.qualified_name_origin != QualifiedNameOrigin::Native {
            return None;
        }
        let member = call.child_by_field_name("function")?;
        if member.kind() != "member_expression"
            || member.child_by_field_name("object")?.kind() != "this"
        {
            return None;
        }
        let property = member.child_by_field_name("property")?;
        if property.kind() != "private_property_identifier" {
            return None;
        }
        let name = property.utf8_text(source).ok()?;
        let (owner, _) = caller.qualified_name.as_deref()?.rsplit_once('.')?;
        self.class_owners
            .contains(owner)
            .then(|| format!("{owner}.{name}"))
    }
}

/// Preserve source alias provenance before graph resolution. Lexical local
/// bindings win over imports, including known local callable declarations.
pub(crate) fn annotate_import_call(
    call: Node<'_>,
    source: &[u8],
    index: &rgctl_plugin_api::ImportCallIndex<'_>,
    values: &rgctl_plugin_api::BindingVisibility<'_>,
    relations: &mut [rgctl_plugin_api::Relation],
) {
    let constructing = call.kind() == "new_expression";
    let Some(function) = call.child_by_field_name(if constructing {
        "constructor"
    } else {
        "function"
    }) else {
        return;
    };
    let (local, member) = match function.kind() {
        "identifier" => {
            let Ok(local) = function.utf8_text(source) else {
                return;
            };
            (local, None)
        }
        "member_expression" => {
            let Some(object) = function.child_by_field_name("object") else {
                return;
            };
            if object.kind() != "identifier" {
                return;
            }
            let Some(property) = function.child_by_field_name("property") else {
                return;
            };
            if property.kind() != "property_identifier" {
                return;
            }
            let (Ok(local), Ok(member)) = (object.utf8_text(source), property.utf8_text(source))
            else {
                return;
            };
            (local, Some(member))
        }
        _ => return,
    };
    if values.binding_at(local, call.start_byte()).is_some() {
        if constructing {
            for relation in relations {
                if relation.relation_type == rgctl_plugin_api::RelationType::Instantiates {
                    relation.indirect_call = true;
                    relation.call_binding = rgctl_plugin_api::CallBinding::Unresolved;
                    relation.import_call = None;
                }
            }
        }
        return;
    }
    let selected = index.select(local, member, call.start_byte() as u32);
    for relation in relations {
        if relation.relation_type
            == if constructing {
                rgctl_plugin_api::RelationType::Instantiates
            } else {
                rgctl_plugin_api::RelationType::Calls
            }
        {
            relation.import_call = if relation.indirect_call {
                None
            } else {
                selected.clone().map(Box::new)
            };
            if relation.import_call.is_some() {
                relation.call_binding = rgctl_plugin_api::CallBinding::Named;
            }
        }
    }
}
