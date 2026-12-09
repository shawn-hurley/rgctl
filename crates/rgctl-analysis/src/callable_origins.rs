//! Callable values supplied by canonical resolution and propagated by native flow.
use super::*;

/// Canonical possible function value at an exact native expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CallableCandidate {
    /// Expression producing this callable value.
    pub value: ValueRef,
    /// Canonical target callable.
    pub callee: Uuid,
    /// Bound receiver or first-argument convention; never a guessed invocation.
    pub receiver: ReceiverSupply,
    /// Optional exact receiver/type premise required before activating the value.
    pub requirement: Option<OriginRequirement>,
}
/// A callable member is available when this value carries the specified type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OriginRequirement {
    /// Native receiver value.
    pub value: ValueRef,
    /// Canonical possible type.
    pub type_id: Uuid,
}
/// Possible target carried by one callable-value origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CallableValue {
    /// Query-local origin of the callable value.
    pub origin: OriginId,
    /// Canonical pointed-to callable.
    pub callee: Uuid,
    /// Established or conservative receiver convention.
    pub receiver: ReceiverSupply,
}
#[derive(Default)]
pub(super) struct CallableState {
    requirements: rustc_hash::FxHashMap<(ValueRef, Uuid), Vec<CallableCandidate>>,
    values: HashMap<OriginId, HashSet<CallableValue>>,
    origin_values: HashMap<OriginId, Vec<ValueRef>>,
    invocations: HashMap<ValueRef, Vec<CallRef>>,
    calls: HashMap<ValueRef, Vec<CallRef>>,
    evidence: HashSet<ReceiverTarget>,
    pub(super) opaque_argument_origins: HashSet<OriginId>,
    pub(super) opaque_argument_targets: HashSet<InvocationTarget>,
    count: usize,
}
impl<C: InterproceduralCfgAccess + ?Sized> Query<'_, C> {
    pub(super) fn register_standard_callable_values(&mut self, function: Uuid) {
        let Some(cfg) = self.icfg.get_cfg(function) else {
            return;
        };
        if !matches!(
            cfg.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) {
            return;
        }
        if cfg.operands.standard_callable_values.len() > self.limits.max_facts {
            self.limit();
            return;
        }
        let mut values = crate::hash_maps::FxHashMap::default();
        for fact in &cfg.operands.standard_callable_values {
            if !self.step() {
                return;
            }
            let value = ValueRef {
                function,
                expression: fact.expression,
            };
            if (fact.expression.0 as usize) >= cfg.operands.expressions.len() {
                self.diagnostic(OriginDiagnostic::InvalidValue(value));
                continue;
            }
            values
                .entry(fact.expression)
                .and_modify(|known| {
                    if *known != Some(fact.callable) {
                        *known = None;
                    }
                })
                .or_insert(Some(fact.callable));
        }
        let mut values: Vec<_> = values.into_iter().collect();
        values.sort_by_key(|(expression, _)| expression.0);
        for (expression, api) in values {
            if !self.step() {
                break;
            }
            let value = ValueRef {
                function,
                expression,
            };
            let Some(api) = api else {
                self.diagnostic(OriginDiagnostic::InvalidValue(value));
                continue;
            };
            if let Some(callee) = self.icfg.call_graph().standard_callable_id(api) {
                // The exact callee operand is already proven intrinsic even if
                // its origin is processed later than its receiver. Suppress only
                // the competing unknown-method convention at these real sites.
                for call in self
                    .callables
                    .invocations
                    .get(&value)
                    .cloned()
                    .unwrap_or_default()
                {
                    self.select_native_intrinsic_site(call);
                }
                self.callable_value(value, callee, ReceiverSupply::None);
            }
        }
    }
    pub(super) fn callable_candidate(&mut self, candidate: CallableCandidate) {
        self.load(candidate.value.function);
        if !self.valid(candidate.value) {
            self.diagnostic(OriginDiagnostic::InvalidValue(candidate.value));
            return;
        }
        self.diagnose_lookup_selector(candidate.value);
        if let Some(requirement) = candidate.requirement {
            self.load(requirement.value.function);
            if !self.valid(requirement.value) {
                self.diagnostic(OriginDiagnostic::InvalidValue(requirement.value));
                return;
            }
            self.callables
                .requirements
                .entry((requirement.value, requirement.type_id))
                .or_default()
                .push(candidate);
            if self
                .facts
                .get(&requirement.value)
                .into_iter()
                .flatten()
                .any(|o| self.output.seeds[o.0 as usize].type_id == Some(requirement.type_id))
            {
                self.callable_value(candidate.value, candidate.callee, candidate.receiver);
            }
        } else {
            self.callable_value(candidate.value, candidate.callee, candidate.receiver);
        }
    }
    pub(super) fn callable_value(
        &mut self,
        value: ValueRef,
        callee: Uuid,
        receiver: ReceiverSupply,
    ) {
        if self.limited {
            return;
        }
        if !matches!(
            receiver,
            ReceiverSupply::None | ReceiverSupply::FirstArgument | ReceiverSupply::BoundValue(_)
        ) {
            self.diagnostic(OriginDiagnostic::InvalidValue(value));
            return;
        }
        self.seed(OriginSeed {
            value,
            type_id: None,
        });
        let Some(&origin) = self.seed_ids.get(&OriginSeed {
            value,
            type_id: None,
        }) else {
            return;
        };
        let binding = CallableValue {
            origin,
            callee,
            receiver,
        };
        if self
            .callables
            .values
            .get(&origin)
            .is_some_and(|s| s.contains(&binding))
        {
            return;
        }
        if self.callables.count >= self.limits.max_facts {
            self.limit();
            return;
        }
        self.callables
            .values
            .entry(origin)
            .or_default()
            .insert(binding);
        self.callables.count += 1;
        self.output.callable_values.push(binding);
        // A new possible function can arrive after its origin reached consumers.
        // Replay those consumers without inventing new value-alias edges.
        self.replay_callable_origin(origin);
    }
    pub(super) fn replay_callable_origin(&mut self, origin: OriginId) {
        for at in self
            .callables
            .origin_values
            .get(&origin)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                break;
            }
            self.queue.push_back((at, origin));
        }
    }
    pub(super) fn register_callable_calls(&mut self, function: Uuid) {
        let Some(cfg) = self.icfg.get_cfg(function) else {
            return;
        };
        for (i, call) in cfg.operands.calls.iter().enumerate() {
            if self.limited {
                break;
            }
            let site = CallRef {
                caller: function,
                site: CallSiteId(i as u32),
            };
            self.callables
                .invocations
                .entry(ValueRef {
                    function,
                    expression: call.callee,
                })
                .or_default()
                .push(site);
            // Function-object invocation conventions are language-specific.
            // A receiver carrying a callable does not make arbitrary members
            // (e.g. Java toString) invocations of that callable.
            let Some(callee_expr) = cfg.operands.expressions.get(call.callee.0 as usize) else {
                continue;
            };
            let name = match callee_expr.kind {
                ExpressionKind::Name(name) | ExpressionKind::Member(name) => {
                    cfg.operands.operand_name(name)
                }
                _ => None,
            };
            let function_object_call = matches!(
                (cfg.operands.language, name),
                (
                    OperandLanguage::Java,
                    Some(
                        "apply"
                            | "applyAsInt"
                            | "applyAsLong"
                            | "applyAsDouble"
                            | "accept"
                            | "test"
                            | "get"
                            | "getAsInt"
                            | "getAsLong"
                            | "getAsDouble"
                            | "getAsBoolean"
                            | "run"
                            | "call"
                    )
                ) | (OperandLanguage::Ruby, Some("call"))
            );
            if function_object_call && let Some(receiver) = call.receiver {
                self.callables
                    .invocations
                    .entry(ValueRef {
                        function,
                        expression: receiver,
                    })
                    .or_default()
                    .push(site);
            }
            if cfg.operands.language == OperandLanguage::Puppet
                && name == Some("call")
                && let Some(first) = call
                    .arguments
                    .slice(&cfg.operands.arguments)
                    .and_then(|args| args.first())
            {
                self.callables
                    .calls
                    .entry(ValueRef {
                        function,
                        expression: first.value,
                    })
                    .or_default()
                    .push(site);
            }
            if matches!(
                cfg.operands.language,
                OperandLanguage::JavaScript | OperandLanguage::TypeScript
            ) && let ExpressionKind::Member(name) = callee_expr.kind
                && let Some(receiver) = call.receiver
                && let Some(name) = cfg.operands.operand_name(name)
            {
                self.register_unknown_adapter(
                    ValueRef {
                        function,
                        expression: receiver,
                    },
                    site,
                    name,
                );
            }
        }
    }
    pub(super) fn function_value_origin(&self, origin: OriginId) -> bool {
        self.callables.values.get(&origin).is_some_and(|values| {
            values.iter().any(|binding| {
                self.icfg
                    .call_graph()
                    .id_to_index
                    .contains_key(&binding.callee)
            })
        })
    }
    pub(super) fn callable_fact(&mut self, value: ValueRef, origin: OriginId) {
        if let Some(type_id) = self.output.seeds[origin.0 as usize].type_id {
            let requirements = self
                .callables
                .requirements
                .get(&(value, type_id))
                .cloned()
                .unwrap_or_default();
            for candidate in requirements {
                if !self.step() {
                    return;
                }
                self.callable_value(candidate.value, candidate.callee, candidate.receiver);
            }
        }
        let mut bindings: Vec<_> = self
            .callables
            .values
            .get(&origin)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        bindings.sort_by_key(|b| (b.callee, receiver_key(b.receiver)));
        for binding in bindings {
            self.standard_callback_value(value, binding);
            if !self.step() {
                return;
            }
            for call in self
                .callables
                .invocations
                .get(&value)
                .cloned()
                .unwrap_or_default()
            {
                // An unbound ECMAScript function value acquires this from
                // the actual native Reference used to invoke it. An arrow has
                // no receiver formal and keeps its lexical environment.
                let receiver = if binding.receiver == ReceiverSupply::None {
                    self.icfg
                        .get_cfg(call.caller)
                        .filter(|cfg| {
                            matches!(
                                cfg.operands.language,
                                OperandLanguage::JavaScript | OperandLanguage::TypeScript
                            )
                        })
                        .and_then(|cfg| cfg.operands.calls.get(call.site.0 as usize))
                        .map(|site| {
                            if site.kind == InvocationKind::Construction {
                                ReceiverSupply::Constructed
                            } else if site.receiver.is_some() {
                                ReceiverSupply::Member
                            } else {
                                ReceiverSupply::None
                            }
                        })
                        .unwrap_or(binding.receiver)
                } else {
                    binding.receiver
                };
                if !self.adapt_bound_call(call, binding, origin) {
                    self.callable_target(call, binding, origin, receiver);
                }
            }
            for call in self
                .callables
                .calls
                .get(&value)
                .cloned()
                .unwrap_or_default()
            {
                self.callable_target(call, binding, origin, ReceiverSupply::FirstArgument);
            }
            self.invocation_callable_fact(value, binding, origin);
        }
    }
    pub(super) fn callable_target(
        &mut self,
        call: CallRef,
        binding: CallableValue,
        origin: OriginId,
        receiver: ReceiverSupply,
    ) {
        if !self.step() {
            return;
        }
        let target = InvocationTarget {
            call,
            callee: binding.callee,
            receiver,
        };
        if self.effective_construction_capability(target) == Some(false) {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
            return;
        }
        if self.callables.opaque_argument_origins.contains(&origin) {
            if self.callables.opaque_argument_targets.len() >= self.limits.max_targets
                && !self.callables.opaque_argument_targets.contains(&target)
            {
                self.limit();
                return;
            }
            self.callables.opaque_argument_targets.insert(target);
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
        }
        if self.defer_bound_source_target(target) && !self.invocation.actuals.contains_key(&target)
        {
            return;
        }
        let evidence = ReceiverTarget { target, origin };
        if self.callables.evidence.contains(&evidence) {
            return;
        }
        if self.callables.evidence.len() >= self.limits.max_facts {
            self.limit();
            return;
        }
        self.callables.evidence.insert(evidence);
        self.output.callable_targets.push(evidence);
        self.target(target);
    }
    pub(super) fn opaque_callable_arguments(&self, target: InvocationTarget) -> bool {
        self.callables.opaque_argument_targets.contains(&target)
    }

    pub(super) fn index_callable_origin(&mut self, value: ValueRef, origin: OriginId) {
        self.callables
            .origin_values
            .entry(origin)
            .or_default()
            .push(value);
    }
}
