//! Source-class dispatch eligibility. Shared SourceFacts owns aliases and mutations.
use crate::ecmascript::{identifier_name, module_string_value};
use crate::ecmascript_source_facts::{AccessorEffect, CallableProof, SourceFacts};
use rgctl_plugin_api::{BindingVisibility, CallDispatch, DispatchKind, Symbol, SymbolType};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;
fn text<'a>(node: Node<'_>, source: &'a [u8]) -> &'a str {
    node.utf8_text(source).unwrap_or("")
}
pub(crate) fn unparen(mut node: Node<'_>) -> Node<'_> {
    for _ in 0..64 {
        if !matches!(
            node.kind(),
            "parenthesized_expression" | "instantiation_expression"
        ) {
            break;
        }
        let Some(inner) = node
            .child_by_field_name("function")
            .or_else(|| node.named_child(0))
        else {
            break;
        };
        node = inner;
    }
    node
}

pub(crate) enum ReceiverSelection<'tree> {
    Callable(CallableProof<'tree>),
    Dispatch(String, CallDispatch),
    Blocked,
}

#[derive(Clone, Copy)]
pub(crate) enum FieldMask {
    Declared,
    Written,
}

pub(crate) struct ReceiverTargets<'s, 'tree> {
    classes: HashMap<usize, &'s Symbol>,
    contexts: HashMap<usize, Option<usize>>,
    static_contexts: HashMap<usize, bool>,
    class_nodes: HashMap<usize, Node<'tree>>,
    bases: HashMap<usize, Node<'tree>>,
    field_slots: HashMap<usize, HashMap<String, FieldMask>>,
    replacing: HashSet<usize>,
}
impl<'s, 'tree> ReceiverTargets<'s, 'tree> {
    pub(crate) fn new(
        facts: &SourceFacts<'tree, '_>,
        source: &[u8],
        symbols: &'s [Symbol],
        values: &BindingVisibility<'_>,
    ) -> Self {
        let classes: HashMap<_, _> = symbols
            .iter()
            .filter(|s| s.symbol_type == SymbolType::Class)
            .filter_map(|s| Some((s.start_byte? as usize, s)))
            .collect();
        let mut contexts = HashMap::new();
        let mut static_contexts = HashMap::new();
        let mut class_nodes = HashMap::new();
        let mut constructors = HashMap::new();
        let mut field_slots: HashMap<_, HashMap<_, _>> = classes
            .iter()
            .map(|(&at, s)| {
                (
                    at,
                    s.fields
                        .iter()
                        .map(|f| (f.name.clone(), FieldMask::Declared))
                        .collect(),
                )
            })
            .collect();
        let mut replacing = HashSet::new();
        let mut method_slots = HashSet::new();
        let mut declared_fields = HashSet::new();
        let mut assignments = HashMap::new();
        // SourceFacts supplies the one parent-before-child node inventory.
        for node in facts.nodes() {
            if classes.contains_key(&node.start_byte())
                && matches!(
                    node.kind(),
                    "class" | "class_declaration" | "abstract_class_declaration"
                )
            {
                class_nodes.insert(node.start_byte(), node);
            }
            let inherited = node
                .parent()
                .and_then(|p| contexts.get(&p.id()).copied())
                .flatten();
            let owner = match node.kind() {
                "function_declaration"
                | "function_expression"
                | "generator_function"
                | "generator_function_declaration" => None,
                "method_definition" => node
                    .parent()
                    .filter(|p| p.kind() == "class_body")
                    .and_then(|p| p.parent())
                    .map(|p| p.start_byte())
                    .filter(|at| classes.contains_key(at)),
                _ => inherited,
            };
            contexts.insert(node.id(), owner);
            let static_context = if node.kind() == "class_static_block" {
                true
            } else if node.kind() == "method_definition" {
                node.children(&mut node.walk())
                    .any(|child| child.kind() == "static")
            } else if matches!(
                node.kind(),
                "function_declaration"
                    | "function_expression"
                    | "generator_function"
                    | "generator_function_declaration"
            ) {
                false
            } else {
                node.parent()
                    .and_then(|p| static_contexts.get(&p.id()).copied())
                    .unwrap_or(false)
            };
            static_contexts.insert(node.id(), static_context);
            let inherited_constructor = node
                .parent()
                .and_then(|p| constructors.get(&p.id()).copied())
                .flatten();
            let constructor = match node.kind() {
                "function_declaration"
                | "function_expression"
                | "generator_function"
                | "generator_function_declaration"
                | "arrow_function" => None,
                "method_definition" => owner.filter(|_| facts.instance_constructor(node)),
                _ => inherited_constructor,
            };
            constructors.insert(node.id(), constructor);
            if node.kind() == "method_definition"
                && let (Some(owner), Some(name)) = (owner, node.child_by_field_name("name"))
            {
                if let Some(name) = Self::member_name(name, source) {
                    method_slots.insert((owner, name.into_owned()));
                }
            }
            if matches!(node.kind(), "field_definition" | "public_field_definition")
                && let Some(owner) = node
                    .parent()
                    .filter(|p| p.kind() == "class_body")
                    .and_then(|p| p.parent())
                    .map(|p| p.start_byte())
                && let Some(name) = node
                    .child_by_field_name("property")
                    .or_else(|| node.child_by_field_name("name"))
            {
                let Some(name) = Self::member_name(name, source) else {
                    continue;
                };
                let name = name.into_owned();
                let slots = field_slots.entry(owner).or_default();
                if node
                    .children(&mut node.walk())
                    .any(|token| token.kind() == "static")
                {
                    if !declared_fields.contains(&(owner, name.clone())) {
                        slots.remove(&name);
                    }
                } else {
                    declared_fields.insert((owner, name.clone()));
                    slots.insert(name, FieldMask::Declared);
                }
            }
            if node.kind() == "assignment_expression"
                && !static_context
                && let Some(owner) = owner
                && let Some(property) = node
                    .child_by_field_name("left")
                    .and_then(|n| Self::this_property(n, source))
            {
                let proven = class_nodes.get(&owner).is_some_and(|&class| {
                    Self::same_method_bind(node, source, property.as_ref(), class, facts)
                });
                assignments
                    .entry((owner, property.into_owned()))
                    .and_modify(|all: &mut bool| *all &= proven)
                    .or_insert(proven);
            }
            if node.kind() == "return_statement"
                && let Some(owner) = constructor
                && node.named_child(0).is_some_and(|value| {
                    !(matches!(
                        value.kind(),
                        "number" | "string" | "true" | "false" | "null" | "this"
                    ) || text(value, source) == "undefined"
                        && !values.contains("undefined", value.start_byte()))
                })
            {
                replacing.insert(owner);
            }
        }
        for ((owner, property), proven) in assignments {
            let slots = field_slots.entry(owner).or_default();
            if proven
                && method_slots.contains(&(owner, property.clone()))
                && !declared_fields.contains(&(owner, property.clone()))
            {
                slots.remove(&property);
            } else {
                slots.insert(property, FieldMask::Written);
            }
        }
        let mut bases = HashMap::new();
        for (&owner, &class) in &class_nodes {
            let mut cursor = class.walk();
            let Some(heritage) = class
                .named_children(&mut cursor)
                .find(|n| n.kind() == "class_heritage")
            else {
                continue;
            };
            let mut cursor = heritage.walk();
            let base = heritage
                .named_children(&mut cursor)
                .find(|n| n.kind() != "implements_clause");
            let Some(mut base) = base else {
                continue;
            };
            if base.kind() == "extends_clause" {
                let mut cursor = base.walk();
                let Some(value) = base
                    .child_by_field_name("value")
                    .or_else(|| base.named_children(&mut cursor).next())
                else {
                    continue;
                };
                base = value;
            }
            if let CallableProof::Source {
                declaration,
                is_class: true,
                ..
            } = facts.callee(unparen(base))
            {
                bases.insert(owner, declaration);
            }
        }
        Self {
            classes,
            contexts,
            static_contexts,
            class_nodes,
            bases,
            field_slots,
            replacing,
        }
    }
    pub(crate) fn select(
        &self,
        expression: Node<'tree>,
        facts: &SourceFacts<'tree, '_>,
        source: &[u8],
        values: &BindingVisibility<'_>,
    ) -> Option<ReceiverSelection<'tree>> {
        let mut member = unparen(expression);
        if member.kind() == "identifier" {
            let binding = values.binding_at(text(member, source), member.start_byte())?;
            let id = binding.identifier?;
            if facts.binding_mutated(id) {
                return None;
            }
            let initializer = facts.initializer(id)?;
            if initializer.end_byte() > member.start_byte() {
                return None;
            }
            member = unparen(initializer);
        }
        if member.kind() != "member_expression" {
            return None;
        }
        let object = unparen(member.child_by_field_name("object")?);
        let property = member.child_by_field_name("property")?;
        if property.kind() != "property_identifier" {
            return None;
        }
        let property = Self::member_name(property, source)?;
        let property = property.as_ref();
        if !matches!(object.kind(), "this" | "super")
            && facts.property_mutated(object, Some(property))
        {
            return None;
        }
        let (class, static_receiver) = self.class_receiver(member, facts, false)?;
        let owner = class.start_byte();
        if object.kind() != "super" {
            if !static_receiver
                && self
                    .field_slots
                    .get(&owner)
                    .is_some_and(|slots| slots.contains_key(property))
            {
                return Some(ReceiverSelection::Blocked);
            }
            match facts.class_property(class, property, static_receiver, member) {
                proof @ (CallableProof::Source { .. } | CallableProof::Intrinsic(_)) => {
                    return Some(ReceiverSelection::Callable(proof));
                }
                CallableProof::NonCallable => return Some(ReceiverSelection::Blocked),
                CallableProof::Unknown
                    if !static_receiver && facts.prototype_mutated(class, Some(property)) =>
                {
                    return Some(ReceiverSelection::Blocked);
                }
                _ => {}
            }
        }
        let symbol = self.classes.get(&owner)?;
        Some(ReceiverSelection::Dispatch(
            property.to_owned(),
            CallDispatch {
                kind: if object.kind() == "super" {
                    DispatchKind::Parent
                } else if object.kind() == "this" {
                    DispatchKind::SelfReceiver
                } else {
                    DispatchKind::Receiver
                },
                owner: symbol
                    .qualified_name
                    .as_ref()
                    .unwrap_or(&symbol.name)
                    .clone()
                    .into_boxed_str(),
                selector: None,
            },
        ))
    }
    pub(crate) fn instance_field_masks(
        &self,
        class: Node<'tree>,
    ) -> Option<&HashMap<String, FieldMask>> {
        self.field_slots.get(&class.start_byte())
    }
    pub(crate) fn instance_class(
        &self,
        expression: Node<'tree>,
        facts: &SourceFacts<'tree, '_>,
    ) -> Option<Node<'tree>> {
        let origin = facts.origin(unparen(expression))?;
        if origin.kind() != "new_expression" {
            return None;
        }
        let constructor = unparen(origin.child_by_field_name("constructor")?);
        let CallableProof::Source {
            declaration,
            is_class: true,
            ..
        } = facts.callee(constructor)
        else {
            return None;
        };
        (!self.replacing.contains(&declaration.start_byte())).then_some(declaration)
    }
    fn class_receiver(
        &self,
        member: Node<'tree>,
        facts: &SourceFacts<'tree, '_>,
        lookup_super_base: bool,
    ) -> Option<(Node<'tree>, bool)> {
        let object = unparen(member.child_by_field_name("object")?);
        let (owner, static_receiver) = if matches!(object.kind(), "this" | "super") {
            (
                self.contexts.get(&member.id()).copied().flatten()?,
                self.static_contexts
                    .get(&object.id())
                    .copied()
                    .unwrap_or(false),
            )
        } else if let CallableProof::Source {
            declaration,
            is_class: true,
            ..
        } = facts.callee(object)
        {
            (declaration.start_byte(), true)
        } else {
            (self.instance_class(object, facts)?.start_byte(), false)
        };
        let class = if lookup_super_base && object.kind() == "super" {
            *self.bases.get(&owner)?
        } else {
            *self.class_nodes.get(&owner)?
        };
        Some((class, static_receiver))
    }
    pub(crate) fn accessor_effects(
        &self,
        facts: &SourceFacts<'tree, '_>,
    ) -> Vec<AccessorEffect<'tree>> {
        let mut effects = Vec::new();
        for reference in facts
            .nodes()
            .filter(|n| matches!(n.kind(), "member_expression" | "subscript_expression"))
        {
            if let Some((class, static_receiver)) = self.class_receiver(reference, facts, true) {
                effects.extend(facts.class_accessor_effects(class, reference, static_receiver));
            }
        }
        effects
    }
    fn member_name<'source>(node: Node<'_>, source: &'source [u8]) -> Option<Cow<'source, str>> {
        match node.kind() {
            "string" => module_string_value(text(node, source)).map(Cow::Owned),
            "property_identifier" | "private_property_identifier" | "identifier" => {
                identifier_name(text(node, source))
            }
            _ => None,
        }
    }
    fn this_property<'source>(
        member: Node<'_>,
        source: &'source [u8],
    ) -> Option<Cow<'source, str>> {
        if member.kind() != "member_expression"
            || member.child_by_field_name("object")?.kind() != "this"
        {
            return None;
        }
        Self::member_name(member.child_by_field_name("property")?, source)
    }

    fn same_method_bind(
        assignment: Node<'_>,
        source: &[u8],
        property: &str,
        class: Node<'_>,
        facts: &SourceFacts<'_, '_>,
    ) -> bool {
        let Some(call) = assignment.child_by_field_name("right") else {
            return false;
        };
        if call.kind() != "call_expression" {
            return false;
        }
        let Some(bind) = call.child_by_field_name("function") else {
            return false;
        };
        if bind.kind() != "member_expression"
            || bind
                .child_by_field_name("property")
                .and_then(|name| Self::member_name(name, source))
                .as_deref()
                != Some("bind")
            || bind
                .child_by_field_name("object")
                .and_then(|member| Self::this_property(member, source))
                .as_deref()
                != Some(property)
        {
            return false;
        }
        let CallableProof::Source { declaration, .. } =
            facts.class_property(class, property, false, assignment)
        else {
            return false;
        };
        if declaration.kind() != "method_definition"
            || declaration
                .parent()
                .and_then(|body| body.parent())
                .is_none_or(|owner| owner.id() != class.id())
            || declaration
                .child_by_field_name("name")
                .is_none_or(|name| Self::member_name(name, source).as_deref() != Some(property))
        {
            return false;
        }
        if !matches!(
            facts.function_property(declaration, "bind", bind),
            CallableProof::Intrinsic(rgctl_plugin_api::StandardCallable::EcmaFunctionBind)
        ) {
            return false;
        }
        call.child_by_field_name("arguments")
            .is_some_and(|arguments| {
                arguments.named_child_count() == 1
                    && arguments
                        .named_child(0)
                        .is_some_and(|argument| argument.kind() == "this")
            })
    }
}
