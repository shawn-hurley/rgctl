//! JavaScript binding patterns and private function-expression names.
use rgctl_plugin_api::{
    CallFileIndex, CallNamespace, LanguageSemantics, QualifiedNameOrigin, Symbol, SymbolType,
};
use tree_sitter::Node;

pub(crate) static SEMANTICS: LanguageSemantics = LanguageSemantics {
    version: 33,
    ..LanguageSemantics::new(
        "javascript",
        CallNamespace::Values,
        true,
        rgctl_plugin_helpers::ecmascript_bindings::observe,
    )
};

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
