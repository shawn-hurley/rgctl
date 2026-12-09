//! Source evaluation paths specific to ECMAScript expressions.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct FinallyFrame<'a> {
    pub(super) body: Node<'a>,
    pub(super) scope_depth: usize,
    pub(super) breakable_depth: usize,
    pub(super) catch_depth: usize,
}

impl<'a> CfgBuilder<'a> {
    pub(super) fn ecma(&self) -> bool {
        matches!(self.language, "javascript" | "js" | "typescript" | "ts")
    }

    pub(super) fn prepare_ecma_constructor(
        &mut self,
        function: Node<'a>,
        source: &[u8],
    ) -> Result<bool> {
        if !self.ecma() {
            return Ok(false);
        }
        let Some(class) = crate::operands::ecma_constructor_class(function, source) else {
            return Ok(false);
        };
        self.ecma_constructor = Some(class);
        self.ecma_derived_constructor =
            crate::operands::ecma_class_heritage_expression(class).is_some();
        let line = function.start_position().row + 1;
        if self.ecma_derived_constructor {
            self.seed_formal_definitions(line)?;
        } else {
            // Base [[Construct]] initializes instance elements before parameter
            // default evaluation/FunctionDeclarationInstantiation.
            for index in 0..self.cfg.operands.formals.len() {
                if self.cfg.operands.formals[index].kind == crate::operands::FormalKind::Receiver {
                    self.seed_formal_definition(index, line)?;
                }
            }
            self.visit_ecma_instance_initializers(source)?;
            for index in 0..self.cfg.operands.formals.len() {
                if self.cfg.operands.formals[index].kind != crate::operands::FormalKind::Receiver {
                    self.seed_formal_definition(index, line)?;
                }
            }
        }
        self.visit_ecma_parameter_defaults(function, source)?;
        Ok(true)
    }

    fn visit_ecma_parameter_defaults(&mut self, function: Node<'_>, source: &[u8]) -> Result<()> {
        let defaults: Vec<_> = self
            .cfg
            .operands
            .formals
            .iter()
            .filter_map(|formal| {
                Some((
                    self.cfg.operands.expressions[formal.value.0 as usize].span?,
                    self.cfg.operands.expressions[formal.default_value?.0 as usize].span?,
                ))
            })
            .collect();
        for (parameter, default) in defaults {
            let (Some(parameter), Some(default)) = (
                function
                    .descendant_for_byte_range(parameter.start as usize, parameter.end as usize),
                function.descendant_for_byte_range(default.start as usize, default.end as usize),
            ) else {
                continue;
            };
            self.add_statement(parameter, source, StatementKind::Branch)?;
            let choose = self.current_block;
            let evaluate = self.new_block();
            let merge = self.new_block();
            self.cfg.add_edge(choose, evaluate, CfgEdgeType::IfTrue);
            self.cfg.add_edge(choose, merge, CfgEdgeType::IfFalse);
            self.current_block = evaluate;
            self.visit_expr_for_control_flow(default, source)?;
            if self.flow_active {
                if !self.ecma_evaluated.contains(&default.id()) {
                    self.add_statement(default, source, StatementKind::Expression)?;
                }
                self.cfg
                    .add_edge(self.current_block, merge, CfgEdgeType::Next);
            }
            self.current_block = merge;
            self.flow_active = true;
        }
        Ok(())
    }

    fn visit_ecma_instance_initializers(&mut self, source: &[u8]) -> Result<()> {
        let Some(class) = self.ecma_constructor else {
            return Ok(());
        };
        for value in crate::operands::ecma_instance_initializer_roots(class) {
            let scope = self.ecma_initializer_scope(value, class);
            self.scope_frames.push(scope);
            let replay = self.ecma_replay;
            self.ecma_replay = true;
            let evaluated = std::mem::take(&mut self.ecma_evaluated);
            let result = self.visit_expr_for_control_flow(value, source);
            if result.is_ok() && self.flow_active && !self.ecma_evaluated.contains(&value.id()) {
                self.add_statement(value, source, StatementKind::Expression)?;
            }
            self.ecma_evaluated = evaluated;
            self.ecma_replay = replay;
            self.scope_frames.pop();
            result?;
            if !self.flow_active {
                break;
            }
        }
        Ok(())
    }

    fn complete_ecma_super(&mut self, call: Node<'_>, source: &[u8]) -> Result<()> {
        let receiver = self
            .cfg
            .operands
            .formals
            .iter()
            .find(|formal| formal.kind == crate::operands::FormalKind::Receiver)
            .map(|formal| formal.name);
        if let Some(name) = receiver {
            let name = self
                .cfg
                .operands
                .operand_name(name)
                .unwrap_or("this")
                .to_owned();
            let scoped = self.resolve_local(&name);
            let result = self
                .operand_anchors
                .values
                .get(&(call.start_byte() as u32, call.end_byte() as u32))
                .copied();
            self.capture_formal_cell(&scoped, result)?;
            self.add_statement_to_current(Statement {
                kind: StatementKind::Assignment,
                line: call.start_position().row + 1,
                text: "this".into(),
                defined_vars: smallvec::smallvec![DefVar::Local(scoped)],
                used_vars: SmallVec::new(),
            });
        }
        self.visit_ecma_instance_initializers(source)
    }

    pub(super) fn visit_ecma_class_evaluation(
        &mut self,
        class: Node<'_>,
        source: &[u8],
    ) -> Result<()> {
        if self.ecma_evaluated.contains(&class.id()) {
            return Ok(());
        }
        // Reserve the lexical binding before evaluating class roots so a TDZ
        // read cannot resolve to an outer same-named class. Its producer is
        // installed only after class evaluation reaches normal completion.
        let class_name = class
            .child_by_field_name("name")
            .map(|name| name.utf8_text(source))
            .transpose()?;
        let declaration = if matches!(
            class.kind(),
            "class_declaration" | "abstract_class_declaration"
        ) {
            class_name.map(|name| self.bind_local(name))
        } else {
            None
        };
        // ClassDefinitionEvaluation creates a distinct inner name binding.
        // Heritage and computed keys see its TDZ; static roots see the actual
        // class value even before the outer declaration completes.
        self.push_scope_frame();
        let inner = class_name.map(|name| {
            // A named class expression has no outer declaration to force a
            // shadow suffix. Always use the existing class-initializer slot
            // convention so its private name cannot leak after this scope.
            let scoped = format!("{name}#class-initializer:{}", class.start_byte());
            if let Some(scope) = self.scope_frames.last_mut() {
                scope.insert(name.to_owned(), scoped.clone());
            }
            scoped
        });
        let mut inner_initialized = false;
        for (root, static_) in crate::operands::ecma_class_evaluation_roots(class) {
            if !self.flow_active {
                break;
            }
            if static_ && !inner_initialized {
                if let Some(name) = &inner {
                    self.capture_ecma_class_value(class, name)?;
                    self.add_statement_to_current(Statement {
                        kind: StatementKind::Declaration,
                        line: class.start_position().row + 1,
                        text: "class inner binding".into(),
                        defined_vars: smallvec::smallvec![DefVar::Local(name.clone())],
                        used_vars: SmallVec::new(),
                    });
                }
                inner_initialized = true;
            }
            if is_block_like(root.kind()) {
                self.visit_block(root, source)?;
            } else {
                self.visit_expr_for_control_flow(root, source)?;
                if self.flow_active && !self.ecma_evaluated.contains(&root.id()) {
                    self.add_statement(root, source, StatementKind::Expression)?;
                }
            }
        }
        self.pop_scope_frame();
        if self.flow_active
            && let Some(name) = declaration
        {
            self.capture_ecma_class_value(class, &name)?;
            let defined_vars = smallvec::smallvec![DefVar::Local(name)];
            self.add_statement_to_current(Statement {
                kind: StatementKind::Declaration,
                line: class.start_position().row + 1,
                text: "class".into(),
                defined_vars,
                used_vars: SmallVec::new(),
            });
        }
        self.ecma_evaluated.insert(class.id());
        Ok(())
    }

    pub(super) fn visit_ecma_switch(&mut self, node: Node<'_>, source: &[u8]) -> Result<()> {
        if let Some(value) = node.child_by_field_name("value") {
            self.visit_expr_for_control_flow(value, source)?;
            self.add_statement(value, source, StatementKind::Expression)?;
        }
        let mut cases = Vec::new();
        collect_switch_cases(node, &mut cases);
        let merge = self.new_block();
        let bodies: Vec<_> = cases.iter().map(|_| self.new_block()).collect();
        let default = cases
            .iter()
            .position(|case| is_switch_default_case(*case, source));
        let tests: Vec<_> = cases
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != default)
            .map(|(i, _)| (i, self.new_block()))
            .collect();
        self.cfg.add_edge(
            self.current_block,
            tests
                .first()
                .map(|(_, b)| *b)
                .unwrap_or_else(|| default.map(|i| bodies[i]).unwrap_or(merge)),
            CfgEdgeType::Next,
        );
        for (position, &(index, block)) in tests.iter().enumerate() {
            self.current_block = block;
            self.flow_active = true;
            if let Some(value) = cases[index].child_by_field_name("value") {
                self.visit_expr_for_control_flow(value, source)?;
                self.add_statement(value, source, StatementKind::Branch)?;
            }
            self.cfg
                .add_edge(self.current_block, bodies[index], CfgEdgeType::IfTrue);
            let next = tests
                .get(position + 1)
                .map(|(_, b)| *b)
                .unwrap_or_else(|| default.map(|i| bodies[i]).unwrap_or(merge));
            self.cfg
                .add_edge(self.current_block, next, CfgEdgeType::IfFalse);
        }
        self.breakable_stack.push(BreakableContext {
            exit: merge,
            continue_target: None,
            label: self.pending_breakable_label.take(),
        });
        for (index, case) in cases.into_iter().enumerate() {
            self.current_block = bodies[index];
            self.flow_active = true;
            let value = case.child_by_field_name("value").map(|n| n.id());
            let mut cursor = case.walk();
            for child in case.named_children(&mut cursor) {
                if Some(child.id()) != value && child.kind() != "comment" {
                    self.visit_statement(child, source)?;
                }
            }
            if self.flow_active {
                self.cfg.add_edge(
                    self.current_block,
                    bodies.get(index + 1).copied().unwrap_or(merge),
                    CfgEdgeType::Next,
                );
            }
        }
        self.breakable_stack.pop();
        self.current_block = merge;
        self.flow_active = true;
        Ok(())
    }

    pub(super) fn visit_ecma_try(&mut self, node: Node<'_>, source: &[u8]) -> Result<()> {
        let mut cursor = node.walk();
        let catches: Vec<_> = node
            .children(&mut cursor)
            .filter(|n| n.kind() == "catch_clause")
            .collect();
        let finalizer = node
            .child_by_field_name("finalizer")
            .and_then(|n| n.child_by_field_name("body"))
            .or_else(|| {
                find_direct_child_kind(node, "finally_clause")
                    .and_then(|n| n.child_by_field_name("body"))
            });
        let frame = finalizer
            .and_then(|body| {
                self.source_root.and_then(|root| {
                    root.descendant_for_byte_range(body.start_byte(), body.end_byte())
                })
            })
            .map(|body| FinallyFrame {
                body,
                scope_depth: self.scope_frames.len(),
                breakable_depth: self.breakable_stack.len(),
                catch_depth: self.try_catch_stack.len(),
            });
        let frame_count = self.ecma_finalizers.len();
        if let Some(frame) = frame {
            self.ecma_finalizers.push(frame);
        }
        let entries: Vec<_> = catches.iter().map(|_| self.new_block()).collect();
        if !entries.is_empty() {
            self.try_catch_stack.push(entries.clone());
        }
        let body = self.new_block();
        self.cfg
            .add_edge(self.current_block, body, CfgEdgeType::Next);
        self.current_block = body;
        for &entry in &entries {
            self.cfg.add_edge(body, entry, CfgEdgeType::Exception);
        }
        if let Some(body) = node.child_by_field_name("body") {
            self.visit_block(body, source)?;
        }
        if !entries.is_empty() {
            self.try_catch_stack.pop();
        }
        let mut completions = Vec::new();
        if self.flow_active {
            completions.push(self.current_block);
        }
        for (catch, entry) in catches.into_iter().zip(entries) {
            self.current_block = entry;
            self.flow_active = true;
            self.push_scope_frame();
            if let Some(parameter) = catch.child_by_field_name("parameter")
                && parameter.kind() == "identifier"
            {
                let scoped = self.bind_local(parameter.utf8_text(source)?);
                let values = self.ecma_thrown.remove(&entry).unwrap_or_default();
                if !values.is_empty() {
                    use crate::operands::{
                        ExpressionFact, ExpressionId, ExpressionKind, OperandRange,
                    };
                    let checked = |value| {
                        u32::try_from(value).map_err(|_| Error::ParseError {
                            file: "source".into(),
                            line: parameter.start_position().row + 1,
                            message: "catch operand index exceeds u32".into(),
                        })
                    };
                    let expression = ExpressionId(checked(self.cfg.operands.expressions.len())?);
                    let start = checked(self.cfg.operands.inputs.len())?;
                    let len = checked(values.len())?;
                    self.cfg.operands.inputs.extend(values);
                    self.cfg.operands.expressions.push(ExpressionFact {
                        span: None,
                        kind: ExpressionKind::Parenthesized,
                        inputs: OperandRange { start, len },
                    });
                    self.capture_formal_write(&scoped, expression)?;
                }
                self.add_statement_to_current(Statement {
                    kind: StatementKind::Declaration,
                    line: parameter.start_position().row + 1,
                    text: parameter.utf8_text(source)?.into(),
                    defined_vars: smallvec::smallvec![DefVar::local(scoped)],
                    used_vars: SmallVec::new(),
                });
            }
            if let Some(body) = catch.child_by_field_name("body") {
                self.visit_block(body, source)?;
            }
            self.pop_scope_frame();
            if self.flow_active {
                completions.push(self.current_block);
            }
        }
        let merge = self.new_block();
        let mut reaches = false;
        for completion in completions {
            self.current_block = completion;
            self.flow_active = true;
            self.unwind_ecma_finalizers(source, frame_count)?;
            if self.flow_active {
                self.cfg
                    .add_edge(self.current_block, merge, CfgEdgeType::Next);
                reaches = true;
            }
        }
        self.ecma_finalizers.truncate(frame_count);
        self.current_block = merge;
        self.flow_active = reaches;
        Ok(())
    }

    /// Replay the actual finalizer AST, retaining native operand and scope facts.
    /// Temporarily remove active frames so abrupt completion inside a finalizer
    /// replaces the pending completion and cannot recursively execute itself.
    pub(super) fn unwind_ecma_finalizers(&mut self, source: &[u8], keep: usize) -> Result<()> {
        let frames = self.ecma_finalizers.clone();
        for index in (keep..frames.len()).rev() {
            if !self.flow_active {
                break;
            }
            let frame = frames[index];
            self.ecma_finalizers.truncate(index);
            let breakables = self.breakable_stack.clone();
            self.breakable_stack.truncate(frame.breakable_depth);
            let handlers = self.try_catch_stack.clone();
            self.try_catch_stack.truncate(frame.catch_depth);
            let scopes = self.scope_frames.clone();
            self.scope_frames.truncate(frame.scope_depth);
            let evaluated = std::mem::take(&mut self.ecma_evaluated);
            let replay = self.ecma_replay;
            self.ecma_replay = true;
            let entry = self.new_block();
            self.cfg
                .add_edge(self.current_block, entry, CfgEdgeType::Next);
            self.current_block = entry;
            let result = self.visit_block(frame.body, source);
            self.ecma_replay = replay;
            self.ecma_evaluated = evaluated;
            self.scope_frames = scopes;
            self.try_catch_stack = handlers;
            self.breakable_stack = breakables;
            self.ecma_finalizers = frames.clone();
            result?;
        }
        self.ecma_finalizers = frames;
        Ok(())
    }

    pub(super) fn ecma_jump(
        &mut self,
        node: Node<'_>,
        source: &[u8],
        continuing: bool,
    ) -> Result<()> {
        self.add_statement(node, source, StatementKind::Jump)?;
        let label = Self::jump_label_of(node, source);
        let target = self
            .breakable_stack
            .iter()
            .enumerate()
            .rev()
            .find(|(_, ctx)| {
                label
                    .as_ref()
                    .is_none_or(|label| ctx.label.as_ref() == Some(label))
                    && (!continuing || ctx.continue_target.is_some())
            })
            .map(|(index, ctx)| {
                (
                    index,
                    if continuing {
                        ctx.continue_target.unwrap()
                    } else {
                        ctx.exit
                    },
                )
            });
        if let Some((index, target)) = target {
            let keep = self
                .ecma_finalizers
                .iter()
                .take_while(|frame| frame.breakable_depth <= index)
                .count();
            self.unwind_ecma_finalizers(source, keep)?;
            if self.flow_active {
                self.cfg
                    .add_edge(self.current_block, target, CfgEdgeType::Jump);
            }
        }
        self.flow_active = false;
        self.current_block = self.new_block();
        Ok(())
    }

    /// Separate conditional operands from the mandatory reference evaluation.
    /// The original expression still supplies the native value identity.
    pub(super) fn visit_ecma_expression(&mut self, node: Node<'_>, source: &[u8]) -> Result<bool> {
        if self.ecma_expression_depth >= 64 {
            self.add_statement(node, source, StatementKind::Expression)?;
            if !self.expr_walk_depth_warned {
                self.expr_walk_depth_warned = true;
                warn!(
                    language = self.language,
                    "ECMAScript expression control depth limit exceeded; retaining flat source operand facts"
                );
            }
            return Ok(true);
        }
        self.ecma_expression_depth += 1;
        let result = self.visit_ecma_expression_inner(node, source);
        self.ecma_expression_depth -= 1;
        result
    }

    fn visit_ecma_expression_inner(&mut self, node: Node<'_>, source: &[u8]) -> Result<bool> {
        if self.ecma_evaluated.contains(&node.id()) {
            return Ok(true);
        }
        let operator = node
            .child_by_field_name("operator")
            .and_then(|op| op.utf8_text(source).ok());
        if (node.kind() == "binary_expression" && matches!(operator, Some("&&" | "||" | "??")))
            || (node.kind() == "augmented_assignment_expression"
                && matches!(operator, Some("&&=" | "||=" | "??=")))
        {
            let (Some(left), Some(right)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            ) else {
                return Ok(false);
            };
            self.visit_expr_for_control_flow(left, source)?;
            self.add_statement(left, source, StatementKind::Branch)?;
            let branch = self.current_block;
            let rhs = self.new_block();
            let merge = self.new_block();
            let inverted = matches!(operator, Some("||" | "||=" | "??" | "??="));
            self.cfg.add_edge(
                branch,
                rhs,
                if inverted {
                    CfgEdgeType::IfFalse
                } else {
                    CfgEdgeType::IfTrue
                },
            );
            self.cfg.add_edge(
                branch,
                merge,
                if inverted {
                    CfgEdgeType::IfTrue
                } else {
                    CfgEdgeType::IfFalse
                },
            );
            self.current_block = rhs;
            self.visit_expr_for_control_flow(right, source)?;
            if self.flow_active {
                if node.kind() == "augmented_assignment_expression" {
                    self.add_statement(node, source, StatementKind::Assignment)?;
                } else if !self.ecma_evaluated.contains(&right.id()) {
                    self.add_statement(right, source, StatementKind::Expression)?;
                }
                self.cfg
                    .add_edge(self.current_block, merge, CfgEdgeType::Next);
            }
            self.current_block = merge;
            self.flow_active = true;
            self.ecma_evaluated.insert(node.id());
            return Ok(true);
        }
        if node.kind() == "call_expression" {
            let callee = node.child_by_field_name("function");
            if self.ecma_derived_constructor
                && callee.is_some_and(|callee| callee.kind() == "super")
            {
                if let Some(arguments) = node.child_by_field_name("arguments") {
                    self.visit_expr_for_control_flow(arguments, source)?;
                }
                self.add_statement(node, source, StatementKind::FunctionCall)?;
                self.complete_ecma_super(node, source)?;
                self.ecma_evaluated.insert(node.id());
                return Ok(true);
            }
            let optional = |candidate: Node<'_>| {
                let mut cursor = candidate.walk();
                candidate
                    .children(&mut cursor)
                    .any(|child| matches!(child.kind(), "optional_chain" | "?."))
            };
            if optional(node) || callee.is_some_and(optional) {
                let Some(callee) = callee else {
                    return Ok(false);
                };
                let base = if matches!(callee.kind(), "member_expression" | "subscript_expression")
                {
                    callee.child_by_field_name("object").unwrap_or(callee)
                } else {
                    callee
                };
                self.visit_expr_for_control_flow(base, source)?;
                self.add_statement(base, source, StatementKind::Branch)?;
                let branch = self.current_block;
                let invoke = self.new_block();
                let merge = self.new_block();
                self.cfg.add_edge(branch, invoke, CfgEdgeType::IfTrue);
                self.cfg.add_edge(branch, merge, CfgEdgeType::IfFalse);
                self.current_block = invoke;
                self.add_statement(node, source, StatementKind::FunctionCall)?;
                self.cfg
                    .add_edge(self.current_block, merge, CfgEdgeType::Next);
                self.current_block = merge;
                self.ecma_evaluated.insert(node.id());
                return Ok(true);
            }
        }
        if node.kind() == "update_expression" {
            self.add_statement(node, source, StatementKind::Assignment)?;
            return Ok(true);
        }
        Ok(false)
    }
}
