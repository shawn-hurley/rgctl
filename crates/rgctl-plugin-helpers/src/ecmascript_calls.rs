//! One call-selection authority over the file's shared source facts.
//! Native operands and source owners are retained; only selected-target metadata
//! and source-anchored implicit callback relations are produced here.
use crate::ecmascript_receivers::{ReceiverSelection, ReceiverTargets, unparen};
use crate::ecmascript_source_facts::{CallableProof, SourceFacts};
use rgctl_plugin_api::{
    BindingVisibility, CallBinding, ImportCall, ImportCallIndex, Relation, RelationType,
    StandardCall, StandardCallRole, StandardCallable, Symbol,
};
use std::collections::HashMap;
use std::path::Path;
use tree_sitter::Node;
type Span = (usize, usize);
fn span(node: Node<'_>) -> Span {
    (node.start_byte(), node.end_byte())
}

enum Selection<'s> {
    Intrinsic(StandardCallable),
    Source {
        symbol: &'s Symbol,
        class: bool,
        bound: bool,
    },
    Import(ImportCall),
    Receiver {
        member: String,
        dispatch: rgctl_plugin_api::CallDispatch,
    },
    Native,
    Unresolved,
}

pub struct CallSelections<'tree, 'visibility, 'symbols> {
    facts: SourceFacts<'tree, 'visibility>,
    receivers: ReceiverTargets<'symbols, 'tree>,
    declarations: HashMap<Span, &'symbols Symbol>,
    imports: ImportCallIndex<'symbols>,
    values: &'visibility BindingVisibility<'tree>,
    source: &'tree [u8],
    file: String,
    module: String,
    language: &'static str,
}
impl<'tree, 'visibility, 'symbols> CallSelections<'tree, 'visibility, 'symbols> {
    pub fn new(
        root: Node<'tree>,
        source: &'tree [u8],
        symbols: &'symbols [Symbol],
        values: &'visibility BindingVisibility<'tree>,
        file: &Path,
        language: &'static str,
    ) -> Self {
        let facts = SourceFacts::new(root, source, values, symbols);
        let receivers = ReceiverTargets::new(&facts, source, symbols, values);
        let declarations = symbols
            .iter()
            .filter_map(|s| Some(((s.start_byte? as usize, s.end_byte? as usize), s)))
            .collect();
        Self {
            facts,
            receivers,
            declarations,
            imports: ImportCallIndex::new(symbols),
            values,
            source,
            file: file.to_string_lossy().into_owned(),
            module: crate::qualified_names::file_module(file),
            language,
        }
    }
    fn selection_for_proof(
        &self,
        proof: CallableProof<'tree>,
        constructing: bool,
    ) -> Option<Selection<'symbols>> {
        match proof {
            CallableProof::Intrinsic(api) => Some(
                if constructing
                    && !crate::ecmascript_builtin_calls::constructor(api.qualified_name())
                {
                    Selection::Unresolved
                } else {
                    Selection::Intrinsic(api)
                },
            ),
            CallableProof::Source {
                declaration,
                constructible,
                is_class,
                bound,
            } => {
                if constructing && !constructible || !constructing && is_class {
                    return Some(Selection::Unresolved);
                }
                self.declarations
                    .get(&span(declaration))
                    .copied()
                    .map(|symbol| Selection::Source {
                        symbol,
                        class: is_class,
                        bound,
                    })
            }
            CallableProof::NonCallable => Some(Selection::Unresolved),
            CallableProof::Unknown => None,
        }
    }
    fn import(&self, expression: Node<'_>, at: usize) -> Option<ImportCall> {
        let (local, member) = crate::ecmascript_host::import_reference(expression, self.source)?;
        let selected = self
            .imports
            .select(local, member.as_deref(), u32::try_from(at).ok()?)?;
        if self.values.binding_at(local, at).is_some_and(|binding| {
            !(binding.declaration.0..binding.declaration.1)
                .contains(&(selected.binding_start as usize))
        }) {
            return None;
        }
        Some(selected)
    }
    fn choose(&self, call: Node<'tree>, native: &[Relation]) -> Selection<'symbols> {
        let constructing = call.kind() == "new_expression";
        let Some(expression) = call
            .child_by_field_name(if constructing {
                "constructor"
            } else {
                "function"
            })
            .map(unparen)
        else {
            return Selection::Native;
        };
        if let Some(selected) =
            self.selection_for_proof(self.facts.callee(expression), constructing)
        {
            return selected;
        }
        if let Some(import) = self.import(expression, call.start_byte()) {
            return Selection::Import(import);
        }
        if constructing
            && crate::ecmascript_host::import_reference(expression, self.source)
                .is_some_and(|(local, _)| self.values.contains(local, call.start_byte()))
        {
            // A lexical value whose construction capability remains unknown is
            // not a license to resolve a shadowed import or same-named class.
            return Selection::Unresolved;
        }
        if !constructing
            && let Some(selected) =
                self.receivers
                    .select(expression, &self.facts, self.source, self.values)
        {
            return match selected {
                ReceiverSelection::Callable(proof) => self
                    .selection_for_proof(proof, false)
                    .unwrap_or(Selection::Unresolved),
                ReceiverSelection::Dispatch(member, dispatch) => {
                    Selection::Receiver { member, dispatch }
                }
                ReceiverSelection::Blocked => Selection::Unresolved,
            };
        }
        // TypeScript's declared namespace and typed member contracts remain
        // native evidence. A bare member name alone is not such evidence.
        if matches!(
            expression.kind(),
            "member_expression" | "subscript_expression"
        ) {
            if native.iter().any(|r| {
                r.dispatch.is_some()
                    || r.receiver_type_lookup.is_some()
                    || r.receiver_type_constraints.is_some()
                    || r.to_type_hint.is_some()
                    || r.to_qualified_hint.is_some() && !r.indirect_call
            }) {
                return Selection::Native;
            }
            return Selection::Unresolved;
        }
        Selection::Native
    }
    fn clear(relation: &mut Relation) {
        relation.standard_call = None;
        relation.import_call = None;
        relation.dispatch = None;
        relation.to_qualified_hint = None;
        relation.to_qualified_hint_origin = Default::default();
        relation.to_identity_discriminator = None;
        relation.to_type_hint = None;
        relation.receiver_type_lookup = None;
        relation.receiver_type_constraints = None;
        relation.extension_receiver_type = None;
        relation.exact_callable_resolution = false;
        relation.lexical_callable_target = false;
        relation.indirect_call = false;
    }
    fn source(relation: &mut Relation, symbol: &Symbol) {
        Self::clear(relation);
        relation.to = symbol
            .qualified_name
            .as_ref()
            .unwrap_or(&symbol.name)
            .clone();
        relation.to_qualified_hint = Some(relation.to.clone());
        relation.to_qualified_hint_origin = symbol.qualified_name_origin;
        relation.to_identity_discriminator =
            Some(symbol.identity_discriminator_str().unwrap_or("").into());
        relation.exact_callable_resolution = true;
        relation.lexical_callable_target =
            symbol.qualified_name_origin == rgctl_plugin_api::QualifiedNameOrigin::Lexical;
        relation.call_binding = CallBinding::Qualified;
    }
    fn intrinsic(
        relation: &mut Relation,
        api: StandardCallable,
        role: StandardCallRole,
        start: u32,
    ) {
        Self::clear(relation);
        relation.to = api.qualified_name().into();
        relation.call_binding = CallBinding::Qualified;
        relation.standard_call = Some(Box::new(StandardCall {
            callable: api,
            role,
            invocation_start_byte: start,
        }));
    }
    fn template(&self, call: Node<'tree>) -> Option<Relation> {
        let source_owner = self.facts.site_owner(call)?;
        let owner = source_owner.and_then(|n| self.declarations.get(&span(n)).copied());
        if source_owner.is_some() && owner.is_none() {
            return None;
        }
        Some(Relation {
            from: owner
                .map(|s| s.qualified_name.as_ref().unwrap_or(&s.name).clone())
                .unwrap_or_else(|| self.file.clone()),
            from_identity_discriminator: owner.and_then(|s| s.identity_discriminator.clone()),
            language: Some(rgctl_plugin_api::intern_language_cow(self.language)),
            relation_type: RelationType::Calls,
            location: crate::node_to_location(call, &self.file),
            call_site_start_byte: u32::try_from(call.start_byte()).ok(),
            call_site_byte_len: u16::try_from(call.byte_range().len()).ok(),
            ..Default::default()
        })
    }
    fn callback(
        &self,
        api: StandardCallable,
        call: Node<'tree>,
        template: &Relation,
        entry_abrupt: bool,
        out: &mut Vec<Relation>,
    ) {
        let Some(reference) =
            crate::ecmascript_standard_calls::callback_reference(api, call).map(unparen)
        else {
            return;
        };
        let proof = self.facts.source_target(reference);
        let mut relation = template.clone();
        relation.relation_type = RelationType::Calls;
        relation.location = crate::node_to_location(reference, &self.file);
        relation.call_site_start_byte = u32::try_from(reference.start_byte()).ok();
        relation.call_site_byte_len = u16::try_from(reference.byte_range().len()).ok();
        match proof {
            CallableProof::Intrinsic(target) if api == StandardCallable::EcmaFunctionCall => {
                // Keep the native invocation on its actual adapter. Only this
                // typed endpoint fact joins the two canonical builtin APIs.
                Self::intrinsic(
                    &mut relation,
                    api,
                    StandardCallRole::BuiltinCallback { target },
                    call.start_byte() as u32,
                );
                relation.to = target.qualified_name().into();
                relation.location = crate::node_to_location(call, &self.file);
                relation.call_site_start_byte = u32::try_from(call.start_byte()).ok();
                relation.call_site_byte_len = u16::try_from(call.byte_range().len()).ok();
                out.push(relation);
                if !entry_abrupt
                    && let Some(receiver) =
                        crate::ecmascript_invocations::callback_receiver(api, call)
                {
                    let class = self.receivers.instance_class(receiver, &self.facts);
                    let class =
                        class.map(|class| (class, self.receivers.instance_field_masks(class)));
                    self.source_callbacks(
                        target,
                        call,
                        template,
                        self.facts
                            .builtin_callback_targets(target, call, receiver, class)
                            .into_iter()
                            .chain(
                                self.facts
                                    .scalar_coercion_targets(target, call, 1, |operand| {
                                        self.receivers.instance_class(operand, &self.facts).map(
                                            |class| {
                                                (class, self.receivers.instance_field_masks(class))
                                            },
                                        )
                                    }),
                            )
                            .chain(self.facts.array_element_string_targets(
                                target,
                                call,
                                Some(receiver),
                                1,
                                |operand| {
                                    self.receivers.instance_class(operand, &self.facts).map(
                                        |class| (class, self.receivers.instance_field_masks(class)),
                                    )
                                },
                            ))
                            .chain(self.facts.numeric_coercion_targets(
                                target,
                                call,
                                Some(receiver),
                                1,
                                |operand| {
                                    self.receivers.instance_class(operand, &self.facts).map(
                                        |class| (class, self.receivers.instance_field_masks(class)),
                                    )
                                },
                            ))
                            .chain(self.facts.receiver_string_targets(
                                target,
                                call,
                                Some(receiver),
                                |operand| {
                                    self.receivers.instance_class(operand, &self.facts).map(
                                        |class| (class, self.receivers.instance_field_masks(class)),
                                    )
                                },
                            ))
                            .chain(self.facts.regexp_coercion_targets(
                                target,
                                call,
                                Some(receiver),
                                1,
                                |operand| {
                                    self.receivers.instance_class(operand, &self.facts).map(
                                        |class| (class, self.receivers.instance_field_masks(class)),
                                    )
                                },
                            )),
                        out,
                    );
                }
                return;
            }
            CallableProof::Source {
                declaration,
                constructible,
                is_class,
                ..
            } => {
                if api == StandardCallable::EcmaReflectConstruct && !constructible
                    || api != StandardCallable::EcmaReflectConstruct && is_class
                {
                    return;
                }
                let Some(symbol) = self.declarations.get(&span(declaration)) else {
                    return;
                };
                Self::source(&mut relation, symbol);
            }
            CallableProof::NonCallable => return,
            _ if api.callback_argument().is_none()
                || matches!(
                    api,
                    StandardCallable::EcmaReflectApply | StandardCallable::EcmaReflectConstruct
                ) =>
            {
                return;
            }
            _ => {
                Self::clear(&mut relation);
                relation.to = reference.utf8_text(self.source).unwrap_or("").into();
                if let Some(import) = self.import(reference, reference.start_byte()) {
                    relation.import_call = Some(Box::new(import));
                    relation.call_binding = CallBinding::Qualified;
                } else if reference.kind() == "identifier"
                    && !self.values.contains(&relation.to, reference.start_byte())
                {
                    relation.call_binding = CallBinding::Qualified;
                    relation.to_qualified_hint = Some(format!("{}.{}", self.module, relation.to));
                    relation.to_qualified_hint_origin = rgctl_plugin_api::QualifiedNameOrigin::File;
                } else {
                    relation.indirect_call = true;
                    relation.call_binding = CallBinding::Unresolved;
                }
            }
        }
        // Adapter endpoints preserve the written invocation's selected target;
        // ordinary API callback edges instead require possible API entry.
        if entry_abrupt
            && !matches!(
                api,
                StandardCallable::EcmaFunctionCall
                    | StandardCallable::EcmaFunctionApply
                    | StandardCallable::EcmaReflectApply
                    | StandardCallable::EcmaReflectConstruct
            )
        {
            return;
        }
        relation.standard_call = Some(Box::new(StandardCall {
            callable: api,
            role: StandardCallRole::Callback,
            invocation_start_byte: call.start_byte() as u32,
        }));
        out.push(relation);
    }
    fn coercion_callbacks(
        &self,
        api: StandardCallable,
        call: Node<'tree>,
        template: &Relation,
        out: &mut Vec<Relation>,
    ) {
        let class = self
            .facts
            .coercion_receiver(api, call)
            .and_then(|receiver| self.receivers.instance_class(receiver, &self.facts));
        let class = class.map(|class| (class, self.receivers.instance_field_masks(class)));
        let descriptor_class = self
            .facts
            .property_descriptor_receiver(api, call)
            .and_then(|receiver| self.receivers.instance_class(receiver, &self.facts));
        let descriptor_class =
            descriptor_class.map(|class| (class, self.receivers.instance_field_masks(class)));
        self.source_callbacks(
            api,
            call,
            template,
            self.facts
                .coercion_targets(api, call, class)
                .into_iter()
                .chain(
                    self.facts
                        .proxy_introspection_targets(api, call, class, descriptor_class),
                )
                .chain(
                    self.facts
                        .regexp_coercion_targets(api, call, None, 0, |operand| {
                            self.receivers
                                .instance_class(operand, &self.facts)
                                .map(|class| (class, self.receivers.instance_field_masks(class)))
                        }),
                )
                .chain(
                    self.facts
                        .receiver_string_targets(api, call, None, |operand| {
                            self.receivers
                                .instance_class(operand, &self.facts)
                                .map(|class| (class, self.receivers.instance_field_masks(class)))
                        }),
                )
                .chain(
                    self.facts
                        .array_element_string_targets(api, call, None, 0, |operand| {
                            self.receivers
                                .instance_class(operand, &self.facts)
                                .map(|class| (class, self.receivers.instance_field_masks(class)))
                        }),
                )
                .chain(self.facts.object_enumeration_targets(api, call))
                .chain(self.facts.sync_iterator_targets(api, call))
                .chain(
                    self.facts
                        .numeric_coercion_targets(api, call, None, 0, |operand| {
                            self.receivers
                                .instance_class(operand, &self.facts)
                                .map(|class| (class, self.receivers.instance_field_masks(class)))
                        }),
                ),
            out,
        );
    }
    fn source_callbacks(
        &self,
        api: StandardCallable,
        call: Node<'tree>,
        template: &Relation,
        declarations: impl IntoIterator<Item = Node<'tree>>,
        out: &mut Vec<Relation>,
    ) {
        for declaration in declarations {
            let Some(symbol) = self.declarations.get(&span(declaration)) else {
                continue;
            };
            let mut relation = template.clone();
            relation.relation_type = RelationType::Calls;
            Self::source(&mut relation, symbol);
            relation.standard_call = Some(Box::new(StandardCall {
                callable: api,
                role: StandardCallRole::Callback,
                invocation_start_byte: call.start_byte() as u32,
            }));
            out.push(relation);
        }
    }
    pub fn annotate(&self, call: Node<'tree>, relations: &mut [Relation], out: &mut Vec<Relation>) {
        if self.facts.site_owner(call).is_none() {
            // A depth/solver-limited file abandons its proof. Preserve ordinary
            // frontend extraction rather than assigning its sites to the file.
            return;
        }
        let Some(owner) = self.template(call) else {
            // A deferred site with no materialized source owner must not leak
            // into file evaluation or the nearest unrelated function.
            for relation in relations.iter_mut().filter(|relation| {
                matches!(
                    relation.relation_type,
                    RelationType::Calls | RelationType::Instantiates
                )
            }) {
                Self::clear(relation);
                relation.indirect_call = true;
                relation.call_binding = CallBinding::Unresolved;
            }
            return;
        };
        for relation in relations.iter_mut().filter(|relation| {
            matches!(
                relation.relation_type,
                RelationType::Calls | RelationType::Instantiates
            )
        }) {
            relation.from = owner.from.clone();
            relation.from_identity_discriminator = owner.from_identity_discriminator.clone();
        }
        let selected = self.choose(call, relations);
        let constructing = call.kind() == "new_expression";
        let Ok(start) = u32::try_from(call.start_byte()) else {
            return;
        };
        if matches!(selected, Selection::Native) {
            return;
        }
        let mut created = Vec::new();
        let relations = if relations.is_empty() {
            let mut template = owner;
            if constructing {
                template.relation_type = RelationType::Instantiates;
            }
            created.push(template);
            created.as_mut_slice()
        } else {
            relations
        };
        let mut callback_template = None;
        let mut source_constructor = None;
        for relation in relations.iter_mut().filter(|r| {
            r.relation_type == RelationType::Calls
                || constructing && r.relation_type == RelationType::Instantiates
        }) {
            let instantiate = relation.relation_type == RelationType::Instantiates;
            match &selected {
                Selection::Intrinsic(api) => {
                    Self::intrinsic(
                        relation,
                        *api,
                        if instantiate {
                            StandardCallRole::Construction
                        } else {
                            StandardCallRole::Invocation
                        },
                        start,
                    );
                    callback_template = Some((*api, relation.clone()));
                }
                Selection::Source {
                    symbol,
                    class,
                    bound,
                } => {
                    let written = relation.to.clone();
                    Self::source(relation, symbol);
                    if instantiate {
                        relation.to = written;
                        if !class || *bound {
                            let mut invoked = relation.clone();
                            invoked.relation_type = RelationType::Calls;
                            invoked.to = symbol
                                .qualified_name
                                .as_ref()
                                .unwrap_or(&symbol.name)
                                .clone();
                            source_constructor = Some(invoked);
                        }
                    }
                }
                Selection::Import(import) => {
                    Self::clear(relation);
                    relation.import_call = Some(Box::new(import.clone()));
                    relation.call_binding = if self.language == "javascript" {
                        CallBinding::Named
                    } else {
                        CallBinding::Qualified
                    };
                }
                Selection::Receiver { member, dispatch } => {
                    Self::clear(relation);
                    relation.to = member.clone();
                    relation.call_binding = CallBinding::Receiver;
                    relation.dispatch = Some(Box::new(dispatch.clone()));
                }
                Selection::Unresolved => {
                    Self::clear(relation);
                    relation.indirect_call = true;
                    relation.call_binding = CallBinding::Unresolved;
                }
                Selection::Native => {}
            }
        }
        if let Selection::Intrinsic(api) = selected {
            if constructing
                && !relations
                    .iter()
                    .any(|r| r.relation_type == RelationType::Calls)
            {
                let mut invoked = relations[0].clone();
                invoked.relation_type = RelationType::Calls;
                Self::intrinsic(&mut invoked, api, StandardCallRole::Invocation, start);
                out.push(invoked);
            }
        }
        if let Some((api, template)) = callback_template {
            let entry_abrupt = self.facts.call_entry_abrupt(call);
            self.callback(api, call, &template, entry_abrupt, out);
            if !entry_abrupt {
                self.coercion_callbacks(api, call, &template, out);
            }
        }
        if let Some(invoked) = source_constructor {
            out.push(invoked);
        }
        out.extend(created);
    }
    pub fn property_invocations(&self, out: &mut Vec<Relation>) {
        for operation in self
            .facts
            .nodes()
            .filter(|node| node.kind() == "for_in_statement")
        {
            for declaration in self.facts.loop_iterator_targets(operation) {
                let Some(symbol) = self.declarations.get(&span(declaration)) else {
                    continue;
                };
                let Some(mut relation) = self.template(operation) else {
                    continue;
                };
                Self::source(&mut relation, symbol);
                out.push(relation);
            }
        }
        for (expression, api) in self.facts.standard_values() {
            let Some(mut relation) = self.template(expression) else {
                continue;
            };
            Self::intrinsic(
                &mut relation,
                api,
                StandardCallRole::Reference,
                expression.start_byte() as u32,
            );
            relation.relation_type = RelationType::Uses;
            out.push(relation);
        }
        for effect in self
            .facts
            .accessor_effects()
            .iter()
            .copied()
            .chain(self.receivers.accessor_effects(&self.facts))
        {
            let Some(symbol) = self.declarations.get(&span(effect.target)) else {
                continue;
            };
            let Some(mut relation) = self.template(effect.site) else {
                continue;
            };
            Self::source(&mut relation, symbol);
            out.push(relation);
        }
        for effect in self.facts.reference_effects() {
            let derived = if effect.target.is_none() {
                let class = SourceFacts::reference_effect_operand(*effect)
                    .and_then(|operand| self.receivers.instance_class(operand, &self.facts));
                let class = class.map(|class| (class, self.receivers.instance_field_masks(class)));
                self.facts.binary_reference_targets(*effect, class)
            } else {
                Vec::new()
            };
            for target in effect.target.into_iter().chain(derived) {
                let Some(symbol) = self.declarations.get(&span(target)) else {
                    continue;
                };
                let Some(mut relation) = self.template(effect.site) else {
                    continue;
                };
                Self::source(&mut relation, symbol);
                out.push(relation);
            }
        }
        for (operator, operand) in self.facts.operator_coercion_operands() {
            let class = self.receivers.instance_class(operand, &self.facts);
            let class = class.map(|class| (class, self.receivers.instance_field_masks(class)));
            for declaration in self
                .facts
                .operator_coercion_targets(operator, operand, class)
            {
                let Some(symbol) = self.declarations.get(&span(declaration)) else {
                    continue;
                };
                let Some(mut relation) = self.template(operator) else {
                    continue;
                };
                Self::source(&mut relation, symbol);
                out.push(relation);
            }
        }
    }
    pub fn module_invocations(&self, out: &mut Vec<Relation>) {
        for call in self.facts.nodes().filter(|&node| {
            matches!(node.kind(), "call_expression" | "new_expression")
                && self.facts.unreported_invocation(node)
        }) {
            if matches!(
                self.choose(call, &[]),
                Selection::Intrinsic(_) | Selection::Source { .. } | Selection::Import(_)
            ) {
                self.annotate(call, &mut [], out);
            }
        }
    }
}
