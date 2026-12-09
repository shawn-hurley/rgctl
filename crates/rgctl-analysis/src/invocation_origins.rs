//! Derived invocation conventions selected by actual intrinsic graph identity.
use super::*;
use crate::call_bindings::{AdaptedInvocation, definitely_defined};
use rgctl_plugin_api::StandardCallable;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Adapter {
    Call,
    Apply,
    Bind,
    ReflectApply,
    ReflectConstruct,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct AdapterSite {
    call: CallRef,
    adapter: Adapter,
    actuals: Option<AdaptedInvocation>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BoundArguments {
    pub(super) receiver: Option<ValueRef>,
    pub(super) prefix: Vec<ValueRef>,
}
/// Query-local view of existing bind provenance, never inferred from spelling.
pub(super) enum CallbackBoundArguments {
    Unbound,
    Known(Vec<(usize, BoundArguments)>),
    Unknown,
}
#[derive(Default)]
pub(super) struct InvocationState {
    adapters: HashMap<ValueRef, Vec<AdapterSite>>,
    unknown: HashMap<ValueRef, Vec<(CallRef, Adapter)>>,
    selected_sites: HashSet<CallRef>,
    bounds: HashMap<(OriginId, Uuid), Vec<BoundArguments>>,
    pub(super) actuals: HashMap<InvocationTarget, AdaptedInvocation>,
    deferred: HashSet<InvocationTarget>,
    bound_values: HashSet<ValueRef>,
    processed: HashSet<(InvocationTarget, AdaptedInvocation)>,
    stored_arguments: usize,
    dense_arrays: HashSet<ValueRef>,
}
impl<C: InterproceduralCfgAccess + ?Sized> Query<'_, C> {
    pub(super) fn callback_bound_arguments(
        &self,
        binding: CallableValue,
    ) -> CallbackBoundArguments {
        if let Some(variants) = self
            .invocation
            .bounds
            .get(&(binding.origin, binding.callee))
        {
            let variants: Vec<_> = variants
                .iter()
                .enumerate()
                .filter(|(_, bound)| {
                    bound
                        .receiver
                        .map(ReceiverSupply::BoundValue)
                        .unwrap_or(ReceiverSupply::None)
                        == binding.receiver
                })
                .map(|(index, bound)| (index, bound.clone()))
                .collect();
            return if variants.is_empty() {
                CallbackBoundArguments::Unknown
            } else {
                CallbackBoundArguments::Known(variants)
            };
        }
        if self
            .callables
            .opaque_argument_origins
            .contains(&binding.origin)
            || self
                .ordinary_origin_value(binding.origin)
                .is_some_and(|value| self.invocation.bound_values.contains(&value))
            || binding.receiver != ReceiverSupply::None
        {
            CallbackBoundArguments::Unknown
        } else {
            CallbackBoundArguments::Unbound
        }
    }
    pub(super) fn prepare_invocations(&mut self, targets: &[InvocationTarget]) {
        for &target in targets {
            self.invocation.selected_sites.insert(target.call);
            if !self.step() {
                return;
            }
            if self.is_standard_target(target.callee) {
                self.load(target.call.caller);
                self.standard_invocation(target);
            }
        }
        let mut pending: Vec<_> = self.invocation.bound_values.iter().copied().collect();
        pending.sort_by_key(|v| (v.function, v.expression.0));
        while let Some(value) = pending.pop() {
            for next in self.adjacency.get(&value).cloned().unwrap_or_default() {
                if !self.step() {
                    return;
                }
                if self.invocation.bound_values.len() >= self.limits.max_facts {
                    self.limit();
                    return;
                }
                if self.invocation.bound_values.insert(next) {
                    pending.push(next);
                }
            }
        }
    }
    pub(super) fn defer_bound_source_target(&mut self, target: InvocationTarget) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return false;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return false;
        };
        let value = ValueRef {
            function: target.call.caller,
            expression: call.callee,
        };
        if self.invocation.bound_values.contains(&value) {
            if self.invocation.deferred.len() >= self.limits.max_targets {
                self.limit();
                return true;
            }
            self.invocation.deferred.insert(target);
            true
        } else {
            false
        }
    }
    fn is_standard_target(&self, id: Uuid) -> bool {
        self.icfg.call_graph().standard_callable(id).is_some()
    }
    /// Calls need no constructor capability. For an effective ECMAScript
    /// construction, only the canonical intrinsic metadata or source input can
    /// establish/reject capability; absent facts preserve uncertainty.
    pub(super) fn effective_construction_capability(
        &self,
        target: InvocationTarget,
    ) -> Option<bool> {
        let caller = self.icfg.get_cfg(target.call.caller)?;
        if !matches!(
            caller.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) {
            return Some(true);
        }
        let call = caller.operands.calls.get(target.call.site.0 as usize)?;
        let constructed = self
            .invocation
            .actuals
            .get(&target)
            .map(|actuals| actuals.constructed)
            .unwrap_or(
                target.receiver == ReceiverSupply::Constructed
                    || call.kind == InvocationKind::Construction,
            );
        if !constructed {
            return Some(true);
        }
        if let Some(api) = self.icfg.call_graph().standard_callable(target.callee) {
            return Some(
                rgctl_plugin_helpers::ecmascript_builtin_calls::intrinsic_constructible(api),
            );
        }
        let callee = self.icfg.get_cfg(target.callee)?;
        if !matches!(
            callee.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) {
            return None;
        }
        callee.operands.source_constructible
    }
    pub(super) fn select_native_intrinsic_site(&mut self, call: CallRef) {
        if self.invocation.selected_sites.len() >= self.limits.max_targets
            && !self.invocation.selected_sites.contains(&call)
        {
            self.limit();
        } else {
            self.invocation.selected_sites.insert(call);
        }
    }
    pub(super) fn standard_invocation(&mut self, target: InvocationTarget) -> bool {
        let adapter = match self.icfg.call_graph().standard_callable(target.callee) {
            Some(StandardCallable::EcmaFunctionCall) => Adapter::Call,
            Some(StandardCallable::EcmaFunctionApply) => Adapter::Apply,
            Some(StandardCallable::EcmaFunctionBind) => Adapter::Bind,
            Some(StandardCallable::EcmaReflectApply) => Adapter::ReflectApply,
            Some(StandardCallable::EcmaReflectConstruct) => Adapter::ReflectConstruct,
            _ => return false,
        };
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return true;
        };
        let actuals = self.invocation.actuals.get(&target).cloned();
        let value = if let Some(actuals) = actuals.as_ref() {
            if matches!(adapter, Adapter::ReflectApply | Adapter::ReflectConstruct) {
                actuals.arguments.first().map(|&(value, _)| value)
            } else {
                actuals.receiver
            }
        } else if matches!(adapter, Adapter::ReflectApply | Adapter::ReflectConstruct) {
            call.arguments
                .slice(&cfg.operands.arguments)
                .and_then(|args| args.first())
                .map(|argument| ValueRef {
                    function: target.call.caller,
                    expression: argument.value,
                })
        } else {
            call.receiver.map(|expression| ValueRef {
                function: target.call.caller,
                expression,
            })
        };
        let Some(value) = value else {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        };
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        self.select_native_intrinsic_site(target.call);
        if adapter == Adapter::Bind {
            self.invocation.bound_values.insert(result);
        }
        if self.invocation.adapters.len() >= self.limits.max_targets {
            self.limit();
            return true;
        }
        let site = AdapterSite {
            call: target.call,
            adapter,
            actuals,
        };
        if !self
            .invocation
            .adapters
            .get(&value)
            .is_some_and(|sites| sites.contains(&site))
        {
            let arguments = site
                .actuals
                .as_ref()
                .map_or(0, |actuals| actuals.arguments.len());
            if self
                .invocation
                .stored_arguments
                .saturating_add(arguments + 1)
                >= self.limits.max_facts
            {
                self.limit();
                return true;
            }
            self.invocation.stored_arguments += arguments + 1;
            self.invocation
                .adapters
                .entry(value)
                .or_default()
                .push(site);
        }
        let origins: Vec<_> = self
            .facts
            .get(&value)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for origin in origins {
            self.queue.push_back((value, origin));
        }
        true
    }
    fn derived(
        &self,
        args: Vec<ValueRef>,
        receiver: Option<ValueRef>,
        constructed: bool,
    ) -> AdaptedInvocation {
        AdaptedInvocation {
            arguments: args
                .into_iter()
                .map(|value| {
                    (
                        value,
                        self.icfg.get_cfg(value.function).is_some_and(|cfg| {
                            definitely_defined(&cfg.operands, value.expression, 0)
                        }),
                    )
                })
                .collect(),
            receiver,
            constructed,
        }
    }
    pub(super) fn construct_array_factory(
        &mut self,
        call: CallRef,
        binding: CallableValue,
        result: ValueRef,
    ) -> bool {
        let prefixes = match self.callback_bound_arguments(binding) {
            CallbackBoundArguments::Unbound => vec![Vec::new()],
            CallbackBoundArguments::Known(variants) => variants
                .into_iter()
                .map(|(_, bound)| bound.prefix)
                .collect(),
            CallbackBoundArguments::Unknown => {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
                return false;
            }
        };
        if prefixes.is_empty() {
            return false;
        }
        self.seed(OriginSeed {
            value: result,
            type_id: None,
        });
        for prefix in prefixes {
            if !self.step() {
                break;
            }
            // Construct ignores bound this, but prepends existing actual bound
            // arguments. The real factory result is its receiver/allocation.
            self.install_adapted(call, binding, binding.origin, prefix, Some(result), true);
        }
        !self.limited
    }
    pub(super) fn register_dense_arrays(&mut self, function: Uuid) {
        let Some(cfg) = self.icfg.get_cfg(function) else {
            return;
        };
        for &expression in &cfg.operands.dense_array_literals {
            if !self.step() {
                return;
            }
            if self.invocation.dense_arrays.len() >= self.limits.max_facts {
                self.limit();
                return;
            }
            if cfg
                .operands
                .expressions
                .get(expression.0 as usize)
                .is_some_and(|e| {
                    e.kind == ExpressionKind::Collection
                        && e.inputs.slice(&cfg.operands.inputs).is_some()
                })
            {
                self.invocation.dense_arrays.insert(ValueRef {
                    function,
                    expression,
                });
            } else {
                self.diagnostic(OriginDiagnostic::InvalidValue(ValueRef {
                    function,
                    expression,
                }));
            }
        }
    }
    // Native dense-array syntax proves IsArray even after element mutations;
    // it does not prove current length, slots, or iteration cardinality.
    pub(super) fn native_array_value(&self, value: ValueRef) -> bool {
        self.invocation.dense_arrays.contains(&value)
    }
    pub(super) fn array_actuals(&mut self, value: ValueRef) -> Option<Vec<ValueRef>> {
        if !self.invocation.dense_arrays.contains(&value) {
            return None;
        }
        let cfg = self.icfg.get_cfg(value.function)?;
        let expression = cfg.operands.expressions.get(value.expression.0 as usize)?;
        let inputs = expression.inputs.slice(&cfg.operands.inputs)?;
        if inputs.len() > self.limits.max_facts {
            self.limit();
            return None;
        }
        Some(
            inputs
                .iter()
                .map(|&expression| ValueRef {
                    function: value.function,
                    expression,
                })
                .collect(),
        )
    }
    pub(super) fn install_adapted(
        &mut self,
        call: CallRef,
        binding: CallableValue,
        origin: OriginId,
        args: Vec<ValueRef>,
        receiver: Option<ValueRef>,
        constructed: bool,
    ) {
        if args.len() > self.limits.max_facts {
            self.limit();
            return;
        }
        let supply = if constructed {
            ReceiverSupply::Constructed
        } else {
            receiver
                .map(ReceiverSupply::BoundValue)
                .unwrap_or(ReceiverSupply::None)
        };
        let target = InvocationTarget {
            call,
            callee: binding.callee,
            receiver: supply,
        };
        if self.invocation.actuals.len() >= self.limits.max_targets
            && !self.invocation.actuals.contains_key(&target)
        {
            self.limit();
            return;
        }
        let actuals = self.derived(args, receiver, constructed);
        if self
            .invocation
            .processed
            .contains(&(target, actuals.clone()))
        {
            return;
        }
        if self.invocation.processed.len() >= self.limits.max_transfers
            || self
                .invocation
                .stored_arguments
                .saturating_add(actuals.arguments.len() + 1)
                >= self.limits.max_facts
        {
            self.limit();
            return;
        }
        self.invocation.stored_arguments += actuals.arguments.len() + 1;
        self.invocation.processed.insert((target, actuals.clone()));
        self.invocation.actuals.insert(target, actuals);
        // Each actual alternative runs through the same binder. Existing origin
        // edges remain possible facts, while raw wrapper operands never enter.
        let replay = self.targets.remove(&target);
        self.callable_target(call, binding, origin, supply);
        if replay || !self.targets.contains(&target) {
            self.target(target);
        }
    }

    pub(super) fn adapt_bound_call(
        &mut self,
        call: CallRef,
        binding: CallableValue,
        origin: OriginId,
    ) -> bool {
        let Some(bound) = self
            .invocation
            .bounds
            .get(&(origin, binding.callee))
            .cloned()
        else {
            return false;
        };
        let Some(cfg) = self.icfg.get_cfg(call.caller) else {
            return true;
        };
        let Some(site) = cfg.operands.calls.get(call.site.0 as usize) else {
            return true;
        };
        let actuals = site.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
        if actuals.iter().any(|a| a.kind != ArgumentKind::Positional) {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
            return true;
        }
        let constructed = site.kind == InvocationKind::Construction;
        let actuals: Vec<_> = actuals
            .iter()
            .map(|a| ValueRef {
                function: call.caller,
                expression: a.value,
            })
            .collect();
        let result = ValueRef {
            function: call.caller,
            expression: site.result,
        };
        for bound in bound.into_iter().filter(|b| {
            b.receiver
                .map(ReceiverSupply::BoundValue)
                .unwrap_or(ReceiverSupply::None)
                == binding.receiver
        }) {
            if !self.step() {
                break;
            }
            let receiver = if constructed {
                Some(result)
            } else {
                bound.receiver
            };
            let mut args = bound.prefix;
            args.extend(actuals.iter().copied());
            self.install_adapted(call, binding, origin, args, receiver, constructed);
        }
        true
    }
    pub(super) fn register_unknown_adapter(&mut self, value: ValueRef, call: CallRef, name: &str) {
        let adapter = match name {
            "call" => Adapter::Call,
            "apply" => Adapter::Apply,
            "bind" => Adapter::Bind,
            _ => return,
        };
        self.invocation
            .unknown
            .entry(value)
            .or_default()
            .push((call, adapter));
    }
    fn unknown_adapter_fact(&mut self, value: ValueRef, binding: CallableValue, origin: OriginId) {
        for (call, adapter) in self
            .invocation
            .unknown
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            if self.invocation.selected_sites.contains(&call) {
                continue;
            }
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
            let Some(cfg) = self.icfg.get_cfg(call.caller) else {
                continue;
            };
            let Some(site) = cfg.operands.calls.get(call.site.0 as usize) else {
                continue;
            };
            if adapter == Adapter::Bind {
                let result = ValueRef {
                    function: call.caller,
                    expression: site.result,
                };
                let receiver = if binding.receiver == ReceiverSupply::None {
                    site.arguments
                        .slice(&cfg.operands.arguments)
                        .and_then(|a| a.first())
                        .map(|a| {
                            ReceiverSupply::BoundValue(ValueRef {
                                function: call.caller,
                                expression: a.value,
                            })
                        })
                        .unwrap_or(ReceiverSupply::None)
                } else {
                    binding.receiver
                };
                let seed = OriginSeed {
                    value: result,
                    type_id: None,
                };
                self.seed(seed);
                if let Some(&id) = self.seed_ids.get(&seed) {
                    self.callables.opaque_argument_origins.insert(id);
                }
                self.callable_value(result, binding.callee, receiver);
            } else {
                let receiver = if binding.receiver == ReceiverSupply::None {
                    ReceiverSupply::FirstArgument
                } else {
                    binding.receiver
                };
                let target = InvocationTarget {
                    call,
                    callee: binding.callee,
                    receiver,
                };
                if self.callables.opaque_argument_targets.len() >= self.limits.max_targets {
                    self.limit();
                    return;
                }
                self.callables.opaque_argument_targets.insert(target);
                self.callable_target(call, binding, origin, receiver);
            }
        }
    }
    pub(super) fn invocation_callable_fact(
        &mut self,
        value: ValueRef,
        binding: CallableValue,
        origin: OriginId,
    ) {
        self.unknown_adapter_fact(value, binding, origin);
        for AdapterSite {
            call,
            adapter,
            actuals: adapted,
        } in self
            .invocation
            .adapters
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            let Some(cfg) = self.icfg.get_cfg(call.caller) else {
                continue;
            };
            let Some(site) = cfg.operands.calls.get(call.site.0 as usize) else {
                continue;
            };
            let values: Vec<_> = if let Some(actuals) = adapted {
                actuals
                    .arguments
                    .into_iter()
                    .map(|(value, _)| value)
                    .collect()
            } else {
                let actuals = site.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
                if actuals.iter().any(|a| a.kind != ArgumentKind::Positional) {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
                    continue;
                }
                actuals
                    .iter()
                    .map(|a| ValueRef {
                        function: call.caller,
                        expression: a.value,
                    })
                    .collect()
            };
            let previous: Vec<_> = self
                .invocation
                .bounds
                .get(&(origin, binding.callee))
                .map(|variants| {
                    variants
                        .iter()
                        .filter(|b| {
                            b.receiver
                                .map(ReceiverSupply::BoundValue)
                                .unwrap_or(ReceiverSupply::None)
                                == binding.receiver
                        })
                        .cloned()
                        .map(Some)
                        .collect()
                })
                .unwrap_or_else(|| vec![None]);
            for previous in previous {
                if !self.step() {
                    return;
                }
                if adapter == Adapter::Bind {
                    let mut prefix = previous
                        .as_ref()
                        .map(|b| b.prefix.clone())
                        .unwrap_or_default();
                    prefix.extend(values.iter().skip(1).copied());
                    let receiver = previous
                        .as_ref()
                        .map(|b| b.receiver)
                        .unwrap_or_else(|| values.first().copied());
                    let bound = BoundArguments { receiver, prefix };
                    let result = ValueRef {
                        function: call.caller,
                        expression: site.result,
                    };
                    let seed = OriginSeed {
                        value: result,
                        type_id: None,
                    };
                    self.seed(seed);
                    let Some(&bound_origin) = self.seed_ids.get(&seed) else {
                        continue;
                    };
                    if self
                        .invocation
                        .bounds
                        .get(&(bound_origin, binding.callee))
                        .is_some_and(|variants| variants.contains(&bound))
                    {
                        continue;
                    }
                    if self.invocation.bounds.len() >= self.limits.max_facts
                        || self
                            .invocation
                            .stored_arguments
                            .saturating_add(bound.prefix.len() + 1)
                            >= self.limits.max_facts
                    {
                        self.limit();
                        return;
                    }
                    self.invocation.stored_arguments += bound.prefix.len() + 1;
                    self.invocation
                        .bounds
                        .entry((bound_origin, binding.callee))
                        .or_default()
                        .push(bound);
                    self.callable_value(
                        result,
                        binding.callee,
                        receiver
                            .map(ReceiverSupply::BoundValue)
                            .unwrap_or(ReceiverSupply::None),
                    );
                    self.replay_callable_origin(bound_origin);
                    continue;
                }
                let constructed = adapter == Adapter::ReflectConstruct;
                let offset = usize::from(matches!(
                    adapter,
                    Adapter::ReflectApply | Adapter::ReflectConstruct
                ));
                let supplied_receiver = if constructed {
                    Some(ValueRef {
                        function: call.caller,
                        expression: site.result,
                    })
                } else {
                    values.get(offset).copied()
                };
                let receiver = if constructed {
                    supplied_receiver
                } else {
                    previous
                        .as_ref()
                        .map(|b| b.receiver)
                        .unwrap_or(supplied_receiver)
                };
                let expanded = if adapter == Adapter::Call {
                    Some(values.iter().skip(1).copied().collect())
                } else {
                    let index = if adapter == Adapter::ReflectApply {
                        2
                    } else {
                        1
                    };
                    values
                        .get(index)
                        .copied()
                        .and_then(|v| self.array_actuals(v))
                };
                let Some(expanded) = expanded else {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
                    continue;
                };
                let mut args = previous.map(|b| b.prefix).unwrap_or_default();
                args.extend(expanded);
                self.install_adapted(call, binding, origin, args, receiver, constructed);
            }
        }
    }
}
