//! Pattern component values and fresh rest containers from native source shapes.
use super::*;

#[derive(Clone)]
pub(super) enum Shape {
    Object(Vec<OperandNameId>),
    Array(Vec<ExpressionId>),
}

/// Reuse the language's indexed lexical visibility contract. Later declarations
/// are indexed before any shape query, so TDZ and loop bindings cannot fall back
/// to an outer same-spelled literal. Nested callable bodies have separate lowers.
pub(super) fn visibility<'s>(
    root: Node<'_>,
    source: &'s [u8],
    language: &str,
) -> Result<Option<rgctl_plugin_api::BindingVisibility<'s>>> {
    let mut index = rgctl_plugin_api::LexicalCallTargets::new(language);
    let callable = function_kinds_for(language)?;
    let mut pending = vec![(root, 0usize)];
    while let Some((node, depth)) = pending.pop() {
        if depth > 2048 {
            return Ok(None);
        }
        index.observe(node, source);
        rgctl_plugin_helpers::ecmascript_bindings::observe(node, source, &mut index);
        if node.id() != root.id()
            && (callable.contains(&node.kind())
                || matches!(
                    node.kind(),
                    "class" | "class_declaration" | "abstract_class_declaration"
                ))
        {
            continue;
        }
        let start = pending.len();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            pending.push((child, depth + 1));
        }
        pending[start..].reverse();
    }
    Ok(Some(index.value_visibility()))
}

impl Lowerer<'_> {
    fn synthetic(
        &mut self,
        kind: ExpressionKind,
        children: &[ExpressionId],
    ) -> Result<ExpressionId> {
        let id = ExpressionId(checked_operand_index(self.facts.expressions.len())?);
        let inputs = self.inputs(children)?;
        self.facts.expressions.push(ExpressionFact {
            span: None,
            kind,
            inputs,
        });
        Ok(id)
    }

    fn shape(&mut self, node: Node<'_>, value: ExpressionId) -> Result<Option<Shape>> {
        if node.kind() == "object" {
            let mut keys = Vec::new();
            for child in native_operand_children(node) {
                let key = child.child_by_field_name("key").or_else(|| {
                    if child.kind() == "shorthand_property_identifier" {
                        Some(child)
                    } else {
                        None
                    }
                });
                let Some(key) = key else {
                    return Ok(None);
                };
                if !matches!(
                    key.kind(),
                    "property_identifier" | "identifier" | "shorthand_property_identifier"
                ) {
                    return Ok(None);
                }
                if child.kind() == "pair" && key.utf8_text(self.source)? == "__proto__" {
                    // The colon form changes [[Prototype]] rather than creating
                    // an own property. Inherited Get cannot use own-key absence.
                    return Ok(None);
                }
                keys.push(self.node_name(key)?);
            }
            return Ok(Some(Shape::Object(keys)));
        }
        if native_dense_array(node, self.facts.language) {
            let inputs = self.facts.expressions[value.0 as usize]
                .inputs
                .slice(&self.facts.inputs)
                .unwrap_or(&[])
                .to_vec();
            return Ok(Some(Shape::Array(inputs)));
        }
        if node.kind() == "identifier" {
            let name = node.utf8_text(self.source)?;
            return Ok(self
                .ecma_visibility
                .as_ref()
                .and_then(|index| index.binding_at(name, node.start_byte()))
                .and_then(|binding| binding.identifier)
                .and_then(|binding| self.ecma_shapes.get(&binding))
                .cloned());
        }
        Ok(None)
    }

    pub(super) fn ecma_pattern_node(&mut self, node: Node<'_>) -> Result<()> {
        let target = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("left"));
        let value = node
            .child_by_field_name("value")
            .or_else(|| node.child_by_field_name("right"));
        let Some(target) = target else {
            return Ok(());
        };
        let Some(value_node) = value else {
            return Ok(());
        };
        let value = self.expression(value_node, 0)?;
        let shape = self.shape(value_node, value)?;
        if target.kind() == "identifier" {
            if let Some(binding) = self
                .ecma_visibility
                .as_ref()
                .and_then(|index| {
                    index.binding_at(target.utf8_text(self.source).ok()?, target.start_byte())
                })
                .and_then(|binding| binding.identifier)
            {
                if let Some(shape) = shape {
                    self.ecma_shapes.insert(binding, shape);
                } else {
                    self.ecma_shapes.remove(&binding);
                }
            }
        } else if matches!(target.kind(), "object_pattern" | "array_pattern") {
            self.pattern(target, value, shape.as_ref(), 0)?;
        }
        Ok(())
    }

    fn pattern(
        &mut self,
        pattern: Node<'_>,
        value: ExpressionId,
        shape: Option<&Shape>,
        depth: usize,
    ) -> Result<()> {
        if depth >= EXPRESSION_DEPTH_LIMIT {
            return self.diagnostic(pattern, OperandDiagnosticKind::DepthLimit);
        }
        match pattern.kind() {
            "identifier" | "shorthand_property_identifier_pattern" => {
                self.facts.assignment_values.push(AssignmentValueFact {
                    target: native_operand_span(pattern)?,
                    value,
                });
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                if let (Some(left), Some(right)) = (
                    pattern.child_by_field_name("left"),
                    pattern.child_by_field_name("right"),
                ) {
                    let fallback = self.expression(right, depth + 1)?;
                    let combined = self.synthetic(
                        ExpressionKind::Conditional { condition: value },
                        &[value, fallback],
                    )?;
                    self.pattern(left, combined, None, depth + 1)?;
                }
            }
            "array_pattern" => {
                let mut cursor = pattern.walk();
                let mut index = 0usize;
                for child in pattern.children(&mut cursor) {
                    if child.kind() == "," {
                        index += 1;
                        continue;
                    }
                    if !child.is_named() || child.kind() == "comment" {
                        continue;
                    }
                    if child.kind() == "rest_pattern" {
                        let children = match shape {
                            Some(Shape::Array(values)) => {
                                values.get(index..).unwrap_or(&[]).to_vec()
                            }
                            _ => vec![self.synthetic(ExpressionKind::Element, &[value])?],
                        };
                        let rest = self.synthetic(ExpressionKind::Collection, &children)?;
                        if let Some(target) = child.named_child(0) {
                            self.pattern(target, rest, None, depth + 1)?;
                        }
                    } else {
                        let selected = match shape {
                            Some(Shape::Array(values)) if index < values.len() => values[index],
                            _ => self.synthetic(ExpressionKind::Element, &[value])?,
                        };
                        self.pattern(child, selected, None, depth + 1)?;
                    }
                }
            }
            "object_pattern" => {
                // A field read from an unknown object can invoke Get/proxy
                // semantics. Until that producer is available, preserve the
                // existing unmodeled-write contract instead of asserting an
                // ordinary property projection is a complete binding value.
                if !matches!(shape, Some(Shape::Object(_))) {
                    return self.diagnostic(pattern, OperandDiagnosticKind::LocalWriteShape);
                }
                let children = native_operand_children(pattern);
                let mut excluded = FxHashSet::default();
                for child in &children {
                    if child.kind() == "rest_pattern" {
                        continue;
                    }
                    let key = child
                        .child_by_field_name("key")
                        .or_else(|| child.child_by_field_name("left"))
                        .unwrap_or(*child);
                    if matches!(
                        key.kind(),
                        "property_identifier"
                            | "identifier"
                            | "shorthand_property_identifier_pattern"
                    ) {
                        excluded.insert(self.node_name(key)?);
                    }
                }
                for child in children {
                    if child.kind() == "rest_pattern" {
                        let rest = self.synthetic(ExpressionKind::Collection, &[])?;
                        if let Some(Shape::Object(keys)) = shape {
                            for &member in keys {
                                if excluded.contains(&member) {
                                    continue;
                                }
                                let selected =
                                    self.synthetic(ExpressionKind::Member(member), &[value])?;
                                self.facts.field_writes.push(FieldWriteFact {
                                    receiver: rest,
                                    member,
                                    value: selected,
                                });
                            }
                        } else {
                            self.diagnostic(child, OperandDiagnosticKind::LocalWriteShape)?;
                        }
                        if let Some(target) = child.named_child(0) {
                            self.pattern(target, rest, None, depth + 1)?;
                        }
                    } else {
                        let key = child
                            .child_by_field_name("key")
                            .or_else(|| child.child_by_field_name("left"))
                            .unwrap_or(child);
                        let target = child.child_by_field_name("value").unwrap_or(child);
                        if !matches!(
                            key.kind(),
                            "property_identifier"
                                | "identifier"
                                | "shorthand_property_identifier_pattern"
                        ) {
                            self.diagnostic(child, OperandDiagnosticKind::LocalWriteShape)?;
                            continue;
                        }
                        let member = self.node_name(key)?;
                        let absent =
                            matches!(shape, Some(Shape::Object(keys)) if !keys.contains(&member));
                        if absent
                            && matches!(
                                target.kind(),
                                "assignment_pattern" | "object_assignment_pattern"
                            )
                        {
                            if let (Some(left), Some(right)) = (
                                target.child_by_field_name("left"),
                                target.child_by_field_name("right"),
                            ) {
                                let fallback = self.expression(right, depth + 1)?;
                                self.pattern(left, fallback, None, depth + 1)?;
                            }
                        } else {
                            let selected =
                                self.synthetic(ExpressionKind::Member(member), &[value])?;
                            self.pattern(target, selected, None, depth + 1)?;
                        }
                    }
                }
            }
            _ => self.diagnostic(pattern, OperandDiagnosticKind::LocalWriteShape)?,
        }
        Ok(())
    }
}
