//! Syntax-proven standard calls shared by JavaScript and TypeScript.
use rgctl_plugin_api::{
    BindingVisibility, CallBinding, ImportCallIndex, Relation, RelationType, StandardCall,
    StandardCallRole, StandardCallable, Symbol, SymbolType,
};
use std::collections::HashMap;
use tree_sitter::Node;

pub struct StandardCalls<'a> {
    declarations: HashMap<(u32, u32), &'a Symbol>,
    array_prototype_exposed: bool,
    file_module: String,
}
impl<'a> StandardCalls<'a> {
    pub fn new(symbols: &'a [Symbol], file_module: String, array_prototype_exposed: bool) -> Self {
        let declarations = symbols
            .iter()
            .filter(|s| matches!(s.symbol_type, SymbolType::Function | SymbolType::Method))
            .filter_map(|s| Some(((s.start_byte?, s.end_byte?), s)))
            .collect();
        Self {
            declarations,
            array_prototype_exposed,
            file_module,
        }
    }

    pub fn annotate(
        &self,
        call: Node<'_>,
        source: &[u8],
        values: &BindingVisibility<'_>,
        imports: &ImportCallIndex<'_>,
        relations: &mut [Relation],
        callbacks: &mut Vec<Relation>,
    ) {
        if self.array_prototype_exposed {
            return;
        }
        let Some(member) = call
            .child_by_field_name("function")
            .filter(|n| n.kind() == "member_expression")
        else {
            return;
        };
        if member
            .child_by_field_name("property")
            .and_then(|n| n.utf8_text(source).ok())
            != Some("map")
        {
            return;
        }
        let Some(mut receiver) = member.child_by_field_name("object") else {
            return;
        };
        for _ in 0..64 {
            if receiver.kind() != "parenthesized_expression" {
                break;
            }
            let Some(inner) = receiver.named_child(0) else {
                return;
            };
            receiver = inner;
        }
        if receiver.kind() != "array" {
            return;
        }
        let Ok(invocation_start_byte) = u32::try_from(call.start_byte()) else {
            return;
        };
        let api = StandardCallable::EcmaArrayMap;
        let callback = call
            .child_by_field_name("arguments")
            .and_then(|a| a.named_child(api.callback_argument()));
        for relation in relations
            .iter_mut()
            .filter(|r| r.relation_type == RelationType::Calls)
        {
            relation.standard_call = Some(Box::new(StandardCall {
                callable: api,
                role: StandardCallRole::Invocation,
                invocation_start_byte,
            }));
            relation.indirect_call = false;
            relation.to = api.qualified_name().into();
            relation.to_qualified_hint = None;
            relation.to_type_hint = None;
            relation.import_call = None;
            relation.dispatch = None;
            let Some(mut argument) = callback else {
                continue;
            };
            for _ in 0..64 {
                if argument.kind() != "parenthesized_expression" {
                    break;
                }
                let Some(inner) = argument.named_child(0) else {
                    break;
                };
                argument = inner;
            }
            let mut target = Relation {
                from: relation.from.clone(),
                from_identity_discriminator: relation.from_identity_discriminator.clone(),
                language: relation.language.clone(),
                relation_type: RelationType::Calls,
                location: crate::node_to_location(argument, &relation.location.file),
                call_site_start_byte: u32::try_from(argument.start_byte()).ok(),
                call_site_byte_len: u16::try_from(argument.byte_range().len()).ok(),
                standard_call: Some(Box::new(StandardCall {
                    callable: api,
                    role: StandardCallRole::Callback,
                    invocation_start_byte,
                })),
                ..Default::default()
            };
            let direct = self
                .declarations
                .get(&(argument.start_byte() as u32, argument.end_byte() as u32))
                .copied();
            if argument.kind() == "identifier" {
                let Ok(name) = argument.utf8_text(source) else {
                    continue;
                };
                target.to = name.into();
                if let Some(binding) = values.binding_at(name, argument.start_byte()) {
                    let known = binding
                        .callable
                        .then(|| {
                            self.declarations
                                .get(&(binding.declaration.0 as u32, binding.declaration.1 as u32))
                                .copied()
                        })
                        .flatten();
                    if let Some(declaration) = known {
                        Self::select(&mut target, declaration);
                    } else {
                        target.indirect_call = true;
                    }
                } else {
                    target.import_call = u32::try_from(argument.start_byte())
                        .ok()
                        .and_then(|at| imports.select(name, None, at))
                        .map(Box::new);
                    if target.import_call.is_none() {
                        // An unbound callback is not a license to capture a
                        // unique same-spelled function from another module.
                        target.call_binding = CallBinding::Qualified;
                        target.to_qualified_hint = Some(format!("{}.{name}", self.file_module));
                        target.to_qualified_hint_origin =
                            rgctl_plugin_api::QualifiedNameOrigin::File;
                    }
                }
            } else if let Some(declaration) = direct {
                Self::select(&mut target, declaration);
            } else {
                target.indirect_call = true;
            }
            callbacks.push(target);
        }
    }

    fn select(relation: &mut Relation, declaration: &Symbol) {
        relation.to = declaration
            .qualified_name
            .as_deref()
            .unwrap_or(&declaration.name)
            .into();
        relation.to_qualified_hint = Some(relation.to.clone());
        relation.to_qualified_hint_origin = declaration.qualified_name_origin;
        relation.to_identity_discriminator = Some(
            declaration
                .identity_discriminator_str()
                .unwrap_or("")
                .into(),
        );
        relation.call_binding = CallBinding::Qualified;
        relation.lexical_callable_target = true;
    }
}

/// Called by the plugin's existing AST traversal, without an additional walk.
pub fn exposes_array_prototype(node: Node<'_>, source: &[u8]) -> bool {
    matches!(node.kind(), "member_expression" | "subscript_expression")
        && node
            .child_by_field_name("object")
            .and_then(|n| n.utf8_text(source).ok())
            == Some("Array")
        && (node.kind() == "subscript_expression"
            || node
                .child_by_field_name("property")
                .and_then(|n| n.utf8_text(source).ok())
                == Some("prototype"))
}
