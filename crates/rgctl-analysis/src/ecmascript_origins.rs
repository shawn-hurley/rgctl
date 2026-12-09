//! Query-local implicit ECMAScript invocation bindings. Arrows obtain these
//! values through declaration-owned environment links, never their own call.
use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct ImplicitBindings {
    arguments: Option<ValueRef>,
    new_target: Option<ValueRef>,
}
impl<C: InterproceduralCfgAccess + ?Sized> Query<'_, C> {
    pub(super) fn register_ecmascript(&mut self, function: Uuid) {
        let Some(cfg) = self.icfg.get_cfg(function) else {
            return;
        };
        if !matches!(
            cfg.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) {
            return;
        }
        let mut implicit = ImplicitBindings::default();
        for (i, e) in cfg.operands.expressions.iter().enumerate() {
            if !self.step() {
                return;
            }
            if e.span.is_some() {
                continue;
            }
            let ExpressionKind::Name(name) = e.kind else {
                continue;
            };
            let value = ValueRef {
                function,
                expression: ExpressionId(i as u32),
            };
            match cfg.operands.operand_name(name) {
                Some("arguments") => implicit.arguments = Some(value),
                Some("new.target") => implicit.new_target = Some(value),
                _ => {}
            }
        }
        self.ecmascript.insert(function, implicit);
        if let Some(arguments) = implicit.arguments {
            self.seed(OriginSeed {
                value: arguments,
                type_id: None,
            });
            // Lowering emits implicit element initializations only for mapped,
            // simple sloppy parameters. Reconcile subsequent writes by slot ID.
            let mapped: HashSet<_> = cfg
                .operands
                .element_writes
                .iter()
                .filter(|w| w.container == arguments.expression)
                .map(|w| w.value)
                .collect();
            let slots: HashSet<_> = cfg
                .operands
                .local_writes
                .iter()
                .filter(|w| w.value.is_some_and(|v| mapped.contains(&v)))
                .map(|w| w.slot)
                .collect();
            for formal in mapped {
                self.memory_access(
                    arguments,
                    MemoryMember::Element,
                    ValueRef {
                        function,
                        expression: formal,
                    },
                    false,
                );
            }
            for write in &cfg.operands.local_writes {
                if !self.step() {
                    return;
                }
                if slots.contains(&write.slot)
                    && let Some(expression) = write.value
                {
                    self.memory_access(
                        arguments,
                        MemoryMember::Element,
                        ValueRef {
                            function,
                            expression,
                        },
                        true,
                    );
                }
            }
        }
    }
    pub(super) fn bind_ecmascript(&mut self, target: InvocationTarget) {
        let Some(implicit) = self.ecmascript.get(&target.callee).copied() else {
            return;
        };
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return;
        };
        if let Some(value) = implicit.new_target {
            let constructed = self
                .invocation
                .actuals
                .get(&target)
                .map(|actuals| actuals.constructed)
                .unwrap_or(
                    target.receiver == ReceiverSupply::Constructed
                        || call.kind == InvocationKind::Construction,
                );
            if constructed {
                self.callable_value(value, target.callee, ReceiverSupply::None);
            } else {
                self.diagnostic(OriginDiagnostic::ImplicitValue {
                    target,
                    kind: TransferKind::ImplicitToFormal,
                });
            }
        }
        if let Some(arguments) = implicit.arguments {
            if let Some(adapted) = self.invocation.actuals.get(&target).cloned() {
                for (value, _) in adapted.arguments {
                    if !self.step() {
                        return;
                    }
                    self.memory_access(arguments, MemoryMember::Element, value, true);
                }
                return;
            }
            let selector = cfg
                .operands
                .expressions
                .get(call.callee.0 as usize)
                .and_then(|e| {
                    let ExpressionKind::Member(name) = e.kind else {
                        return None;
                    };
                    cfg.operands.operand_name(name)
                });
            // Only a proven .call convention removes the explicit thisArg.
            // Apply-array expansion and bound prefixes require distinct actuals;
            // wrapper operands must not become precise arguments-object members.
            if matches!(target.receiver, ReceiverSupply::BoundValue(_))
                || target.receiver == ReceiverSupply::FirstArgument && selector != Some("call")
                || self.opaque_callable_arguments(target)
            {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                return;
            }
            let actuals = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
            for actual in actuals.iter().skip(usize::from(
                target.receiver == ReceiverSupply::FirstArgument,
            )) {
                if !self.step() {
                    return;
                }
                let value = ValueRef {
                    function: target.call.caller,
                    expression: actual.value,
                };
                match actual.kind {
                    ArgumentKind::Positional => {
                        self.memory_access(arguments, MemoryMember::Element, value, true)
                    }
                    _ => {
                        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call))
                    }
                }
            }
        }
    }
}
