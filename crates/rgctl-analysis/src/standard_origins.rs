//! Query-local summaries for canonical, resolver-selected ECMAScript APIs.
use super::*;
use crate::hash_maps::{FxHashMap, FxHashSet};
use rgctl_plugin_api::StandardCallable;
use std::sync::{Arc, OnceLock};
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ArrayResult {
    MappedElements,
    OriginalElements,
    OriginalValue,
    Scalar,
    Reduce,
    ReduceRight,
    Sort,
    Sorted,
    Flat,
    FlatMappedElements,
    ConstructedElements,
    OfElements,
    FromElements,
    Grouping,
    ElementValue,
    CopiedElements,
    MutatedReceiver,
    FilledReceiver,
}
fn array_result(api: StandardCallable) -> Option<ArrayResult> {
    static POLICIES: OnceLock<Vec<(StandardCallable, ArrayResult)>> = OnceLock::new();
    POLICIES
        .get_or_init(|| {
            let mut policies = vec![(StandardCallable::EcmaArrayMap, ArrayResult::MappedElements)];
            for (name, result) in [
                ("Array", ArrayResult::ConstructedElements),
                ("Array.of", ArrayResult::OfElements),
                ("Array.from", ArrayResult::FromElements),
                ("Object.groupBy", ArrayResult::Grouping),
                ("Map.groupBy", ArrayResult::Grouping),
                ("Array.prototype.at", ArrayResult::ElementValue),
                ("Array.prototype.slice", ArrayResult::CopiedElements),
                ("Array.prototype.pop", ArrayResult::ElementValue),
                ("Array.prototype.shift", ArrayResult::ElementValue),
                ("Array.prototype.splice", ArrayResult::CopiedElements),
                ("Array.prototype.reverse", ArrayResult::MutatedReceiver),
                ("Array.prototype.copyWithin", ArrayResult::MutatedReceiver),
                ("Array.prototype.fill", ArrayResult::FilledReceiver),
                ("Array.prototype.reduce", ArrayResult::Reduce),
                ("Array.prototype.reduceRight", ArrayResult::ReduceRight),
                ("Array.prototype.sort", ArrayResult::Sort),
                ("Array.prototype.toSorted", ArrayResult::Sorted),
                ("Array.prototype.flat", ArrayResult::Flat),
                ("Array.prototype.flatMap", ArrayResult::FlatMappedElements),
                ("Array.prototype.filter", ArrayResult::OriginalElements),
                ("Array.prototype.find", ArrayResult::OriginalValue),
                ("Array.prototype.findLast", ArrayResult::OriginalValue),
                ("Array.prototype.forEach", ArrayResult::Scalar),
                ("Array.prototype.some", ArrayResult::Scalar),
                ("Array.prototype.every", ArrayResult::Scalar),
                ("Array.prototype.findIndex", ArrayResult::Scalar),
                ("Array.prototype.findLastIndex", ArrayResult::Scalar),
            ] {
                policies.push((
                    StandardCallable::from_qualified_name(name)
                        .expect("fixed ECMAScript catalog identity"),
                    result,
                ));
            }
            policies
        })
        .iter()
        .find_map(|&(id, result)| (id == api).then_some(result))
}
#[derive(Clone, Copy)]
struct ArrayCallbackInvocation {
    call: CallRef,
    api: Uuid,
    receiver: ValueRef,
    result: ValueRef,
    this_arg: Option<ValueRef>,
    result_kind: ArrayResult,
    initial: Option<ValueRef>,
}
/// Captured native operands of one factory alternative, shared by sparse
/// subscriptions so a later receiver proof cannot read a different adapter's
/// argument vector. This is invocation metadata, not a separate heap model.
#[derive(Clone, PartialEq, Eq, Hash)]
struct ArrayFactoryInvocation {
    target: InvocationTarget,
    result_kind: ArrayResult,
    result: ValueRef,
    receiver: Option<ValueRef>,
    args: Vec<ValueRef>,
}
#[derive(Clone)]
struct ReductionBinding {
    invocation: ArrayCallbackInvocation,
    target: InvocationTarget,
    accumulator: Option<ValueRef>,
    element: Option<ValueRef>,
    returns: Vec<ValueRef>,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum ElementCopyMode {
    Direct,
    FlattenOne,
    /// Copy an ordinary named member between distinct native object cells.
    Field(u32),
    /// Copy elements into an explicitly derived origin, not its producer value.
    Derived(u32),
    /// Copy one source member into a specific accepted destination origin.
    Members {
        source: MemoryMember,
        target: MemoryMember,
        object: u32,
    },
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ElementCopy {
    result: ValueRef,
    call: CallRef,
    mode: ElementCopyMode,
}
impl ElementCopy {
    fn key(self) -> (Uuid, u32, Uuid, u32, ElementCopyMode) {
        (
            self.result.function,
            self.result.expression.0,
            self.call.caller,
            self.call.site.0,
            self.mode,
        )
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum WeakReferenceRole {
    Construct,
    Dereference,
}
fn weak_reference_role(api: StandardCallable) -> Option<WeakReferenceRole> {
    static POLICIES: OnceLock<[(StandardCallable, WeakReferenceRole); 2]> = OnceLock::new();
    POLICIES
        .get_or_init(|| {
            [
                (
                    StandardCallable::from_qualified_name("WeakRef")
                        .expect("fixed ECMAScript catalog identity"),
                    WeakReferenceRole::Construct,
                ),
                (
                    StandardCallable::from_qualified_name("WeakRef.prototype.deref")
                        .expect("fixed ECMAScript catalog identity"),
                    WeakReferenceRole::Dereference,
                ),
            ]
        })
        .iter()
        .find_map(|&(candidate, role)| (candidate == api).then_some(role))
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct WeakConstruction {
    result: ValueRef,
    call: CallRef,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FixedCallbackRole {
    JsonReviver,
}
fn fixed_callback_role(api: StandardCallable) -> Option<FixedCallbackRole> {
    static REVIVER: OnceLock<StandardCallable> = OnceLock::new();
    (*REVIVER.get_or_init(|| {
        StandardCallable::from_qualified_name("JSON.parse")
            .expect("fixed ECMAScript catalog identity")
    }) == api)
        .then_some(FixedCallbackRole::JsonReviver)
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FixedCallbackInvocation {
    call: CallRef,
    result: ValueRef,
    role: FixedCallbackRole,
}
struct CallbackOperands {
    formals: Vec<FormalFact>,
    returns: Vec<ValueRef>,
    return_partial: bool,
}
type SummaryObservationKey = ((Uuid, u32, Uuid, (u8, Uuid, u32)), ValueTransferKey);
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum CallbackActual {
    Value(ValueRef),
    /// ToString can preserve only proven String producer origins.
    StringInput(Option<ValueRef>),
    /// A role cell on one validated collection origin, not the mixed receiver.
    CollectionMember(OriginId, MemoryMember),
    /// Preserve only this accepted owner origin without an adjacency edge.
    Origin(ValueRef, OriginId),
    Undefined,
    Unknown,
}
impl CallbackActual {
    fn source(self) -> BindingSource {
        match self {
            Self::Value(value) => BindingSource::Expression(value),
            Self::Undefined => BindingSource::Implicit(ImplicitValue::Undefined),
            Self::Unknown
            | Self::StringInput(_)
            | Self::CollectionMember(..)
            | Self::Origin(..) => BindingSource::Implicit(ImplicitValue::Unknown),
        }
    }
}
#[derive(Clone, PartialEq, Eq, Hash)]
struct SuppliedCallback {
    target: InvocationTarget,
    constructor: ValueRef,
    callback: ValueRef,
    arguments: Vec<CallbackActual>,
    unknown_tail: bool,
}
/// A language-defined call of a method read from this actual receiver. The
/// selected method value stays separate from the outer invocation result.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ReceiverDelegate {
    target: InvocationTarget,
    receiver: ValueRef,
    member: MemoryMember,
    rejection: Option<CallbackActual>,
    exec_input: Option<CallbackActual>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct StringInputTransfer {
    from: ValueRef,
    to: ValueRef,
    target: InvocationTarget,
}
/// Actual canonical reject allocation and its unassimilated reason.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PromiseRejection {
    target: InvocationTarget,
    result: ValueRef,
    reason: CallbackActual,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RejectionReaction {
    target: InvocationTarget,
    receiver: ValueRef,
    callback: ValueRef,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RejectionCallback {
    reaction: RejectionReaction,
    reason: CallbackActual,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum CollectionKind {
    Map,
    Set,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CollectionInput {
    call: CallRef,
    object: OriginId,
    kind: CollectionKind,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CollectionForEach {
    target: InvocationTarget,
    receiver: ValueRef,
    callback: ValueRef,
    this_arg: Option<ValueRef>,
    kind: CollectionKind,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum CollectionIteratorRole {
    MapKeys,
    MapValues,
    SetValues,
}
impl CollectionIteratorRole {
    fn kind(self) -> CollectionKind {
        match self {
            Self::MapKeys | Self::MapValues => CollectionKind::Map,
            Self::SetValues => CollectionKind::Set,
        }
    }
    fn slot(self) -> MemoryMember {
        match self {
            Self::MapKeys => MemoryMember::MapIteratorKeys,
            Self::MapValues => MemoryMember::MapIteratorValues,
            Self::SetValues => MemoryMember::SetIteratorValues,
        }
    }
    fn source(self) -> MemoryMember {
        match self {
            Self::MapKeys => MemoryMember::MapKey,
            Self::MapValues => MemoryMember::MapValue,
            Self::SetValues => MemoryMember::SetValue,
        }
    }
    fn from_slot(member: MemoryMember) -> Option<Self> {
        match member {
            MemoryMember::MapIteratorKeys => Some(Self::MapKeys),
            MemoryMember::MapIteratorValues => Some(Self::MapValues),
            MemoryMember::SetIteratorValues => Some(Self::SetValues),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CollectionIteratorFactory {
    target: InvocationTarget,
    receiver: ValueRef,
    result: ValueRef,
    role: CollectionIteratorRole,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CollectionIteratorNext {
    target: InvocationTarget,
    receiver: ValueRef,
    result: ValueRef,
    kind: CollectionKind,
}
/// Consumers share the same indexed receiver arrival/admission path. Iterator
/// state retains only an actual collection/role, never a cursor or cardinality.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum CollectionUse {
    ForEach(CollectionForEach),
    Factory(CollectionIteratorFactory),
    Next(CollectionIteratorNext),
}
impl CollectionUse {
    fn receiver(self) -> ValueRef {
        match self {
            Self::ForEach(call) => call.receiver,
            Self::Factory(call) => call.receiver,
            Self::Next(call) => call.receiver,
        }
    }
}
#[derive(Clone, Copy)]
enum CollectionOperation {
    Construct(CollectionKind),
    ForEach(CollectionKind),
    Factory(CollectionIteratorRole),
    Next(CollectionKind),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CollectionCallback {
    invocation: CollectionForEach,
    object: OriginId,
}
struct CollectionFormal {
    target: InvocationTarget,
    formal: FormalFact,
}
#[derive(Default)]
pub(super) struct StandardState {
    collection_origins: FxHashSet<(OriginId, CollectionKind)>,
    collection_inputs: FxHashMap<ValueRef, Vec<CollectionInput>>,
    collection_input_subscriptions: FxHashSet<(ValueRef, CollectionInput)>,
    collection_input_bindings: FxHashSet<(CollectionInput, OriginId)>,
    collection_entries: FxHashMap<ValueRef, Vec<CollectionInput>>,
    collection_entry_subscriptions: FxHashSet<(ValueRef, CollectionInput)>,
    collection_entry_bindings: FxHashSet<(CollectionInput, OriginId)>,
    collection_receivers: FxHashMap<ValueRef, Vec<CollectionUse>>,
    collection_invocations: FxHashSet<CollectionUse>,
    collection_objects: FxHashMap<OriginId, Vec<CollectionUse>>,
    collection_object_bindings: FxHashSet<(OriginId, CollectionUse)>,
    collection_callbacks: FxHashMap<ValueRef, Vec<CollectionCallback>>,
    collection_callback_subscriptions: FxHashSet<CollectionCallback>,
    collection_callback_bindings: FxHashSet<(CollectionCallback, CallableValue, Option<usize>)>,
    collection_formals: FxHashMap<(OriginId, MemoryMember), Vec<Arc<CollectionFormal>>>,
    collection_formal_subscriptions:
        FxHashSet<(OriginId, MemoryMember, InvocationTarget, ExpressionId)>,
    reject_constructors: FxHashMap<ValueRef, Vec<PromiseRejection>>,
    reject_invocations: FxHashSet<(ValueRef, PromiseRejection)>,
    reject_ready: FxHashSet<PromiseRejection>,
    rejected_undefined: FxHashSet<OriginId>,
    rejection_receivers: FxHashMap<ValueRef, Vec<RejectionReaction>>,
    rejection_invocations: FxHashSet<RejectionReaction>,
    rejection_objects: FxHashMap<OriginId, Vec<RejectionReaction>>,
    rejection_object_bindings: FxHashSet<(OriginId, RejectionReaction)>,
    rejection_callbacks: FxHashMap<ValueRef, Vec<RejectionCallback>>,
    rejection_subscriptions: FxHashSet<RejectionCallback>,
    rejection_bindings: FxHashSet<(RejectionCallback, CallableValue, Option<usize>)>,
    string_inputs: FxHashMap<ValueRef, Vec<StringInputTransfer>>,
    string_input_subscriptions: FxHashSet<StringInputTransfer>,
    string_input_bindings: FxHashSet<(StringInputTransfer, OriginId)>,
    supplied_constructors: FxHashMap<ValueRef, Vec<Arc<SuppliedCallback>>>,
    supplied_ready: FxHashSet<Arc<SuppliedCallback>>,
    supplied_callbacks: FxHashMap<ValueRef, Vec<Arc<SuppliedCallback>>>,
    supplied_invocations: FxHashSet<(ValueRef, Arc<SuppliedCallback>)>,
    supplied_bindings: FxHashSet<(Arc<SuppliedCallback>, CallableValue, Option<usize>)>,
    supplied_arguments: usize,
    delegate_receivers: FxHashMap<ValueRef, Vec<ReceiverDelegate>>,
    delegate_objects: FxHashMap<(OriginId, MemoryMember), Vec<ReceiverDelegate>>,
    delegate_values: FxHashMap<ValueRef, Vec<ReceiverDelegate>>,
    delegate_invocations: FxHashSet<ReceiverDelegate>,
    delegate_receiver_bindings: FxHashSet<(OriginId, ReceiverDelegate)>,
    delegate_stores: FxHashSet<(ValueRef, ReceiverDelegate)>,
    delegate_bindings: FxHashSet<(ReceiverDelegate, CallableValue, Option<usize>)>,
    callbacks_by_value: HashMap<ValueRef, Vec<ArrayCallbackInvocation>>,
    element_copies: HashMap<ValueRef, Vec<ElementCopy>>,
    copies_by_origin: HashMap<OriginId, Vec<ElementCopy>>,
    copy_bindings: HashSet<(OriginId, ElementCopy)>,
    copied_members: HashSet<(OriginId, ElementCopy, ValueRef)>,
    pending_copies: VecDeque<(ElementCopy, ValueRef)>,
    flatten_values: FxHashMap<ValueRef, Vec<ElementCopy>>,
    flatten_bindings: FxHashSet<(ValueRef, ElementCopy)>,
    flatten_evidence: FxHashSet<(OriginId, ValueRef, ElementCopy)>,
    single_array_arguments: FxHashMap<ValueRef, Vec<ElementCopy>>,
    single_array_bindings: FxHashSet<(ValueRef, ElementCopy)>,
    single_array_evidence: FxHashSet<(OriginId, ValueRef, ElementCopy)>,
    callbacks: HashSet<InvocationTarget>,
    accepted_calls: HashSet<CallRef>,
    reductions: HashMap<ValueRef, Vec<ReductionBinding>>,
    reduction_evidence: HashSet<(OriginId, InvocationTarget)>,
    element_receivers: HashMap<ValueRef, Vec<(ValueRef, InvocationTarget)>>,
    element_formals: HashSet<(ValueRef, ValueRef, InvocationTarget)>,
    elements: HashMap<(OriginId, ValueRef), Vec<InvocationTarget>>,
    element_evidence: HashSet<(OriginId, ValueRef, InvocationTarget)>,
    observations: HashSet<SummaryObservationKey>,
    weak_constructors: FxHashMap<ValueRef, Vec<WeakConstruction>>,
    weak_constructor_bindings: FxHashSet<(ValueRef, WeakConstruction)>,
    weak_reads: FxHashMap<ValueRef, Vec<InvocationTarget>>,
    weak_read_bindings: FxHashSet<(ValueRef, InvocationTarget)>,
    fixed_callbacks: FxHashMap<ValueRef, Vec<FixedCallbackInvocation>>,
    fixed_invocations: FxHashSet<(ValueRef, FixedCallbackInvocation)>,
    fixed_bindings: FxHashSet<(OriginId, InvocationTarget, FixedCallbackRole, Option<usize>)>,
    factories: FxHashMap<ValueRef, Vec<Arc<ArrayFactoryInvocation>>>,
    factory_invocations: FxHashSet<Arc<ArrayFactoryInvocation>>,
    factory_storage: FxHashSet<Arc<ArrayFactoryInvocation>>,
    factory_arguments: usize,
    factory_sources: FxHashMap<ValueRef, Vec<(Arc<ArrayFactoryInvocation>, CallableValue)>>,
    factory_source_bindings: FxHashSet<(Arc<ArrayFactoryInvocation>, CallableValue)>,
}
fn receiver_delegate_member(api: StandardCallable) -> Option<&'static str> {
    static POLICIES: OnceLock<[(StandardCallable, &str); 5]> = OnceLock::new();
    POLICIES
        .get_or_init(|| {
            [
                (
                    StandardCallable::from_qualified_name("Date.prototype.toJSON")
                        .expect("fixed ECMAScript catalog identity"),
                    "toISOString",
                ),
                (
                    StandardCallable::from_qualified_name("RegExp.prototype.test")
                        .expect("fixed ECMAScript catalog identity"),
                    "exec",
                ),
                (
                    StandardCallable::from_qualified_name("Promise.prototype.catch")
                        .expect("fixed ECMAScript catalog identity"),
                    "then",
                ),
                (
                    StandardCallable::from_qualified_name("Object.prototype.toLocaleString")
                        .expect("fixed ECMAScript catalog identity"),
                    "toString",
                ),
                (
                    StandardCallable::from_qualified_name("Array.prototype.toString")
                        .expect("fixed ECMAScript catalog identity"),
                    "join",
                ),
            ]
        })
        .iter()
        .find_map(|&(candidate, member)| (candidate == api).then_some(member))
}
impl<C: InterproceduralCfgAccess + ?Sized> Query<'_, C> {
    fn standard_receiver_delegate(&mut self, target: InvocationTarget, member: &str) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return true;
        };
        if call.kind != InvocationKind::Call
            || !matches!(
                cfg.operands.language,
                OperandLanguage::JavaScript | OperandLanguage::TypeScript
            )
        {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let receiver = if let Some(actuals) = self.invocation.actuals.get(&target) {
            if actuals.constructed {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                return true;
            }
            actuals.receiver
        } else {
            call.receiver.map(|expression| ValueRef {
                function: target.call.caller,
                expression,
            })
        };
        let Some(receiver) = receiver else {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        };
        if self.field_names.len() >= self.limits.max_transfers
            && !self.field_names.contains_key(member)
        {
            self.limit();
            return true;
        }
        let rejection = if member == "then" {
            Some(
                if let Some(actuals) = self.invocation.actuals.get(&target) {
                    actuals
                        .arguments
                        .first()
                        .map(|&(value, _)| CallbackActual::Value(value))
                        .unwrap_or(CallbackActual::Undefined)
                } else {
                    match call
                        .arguments
                        .slice(&cfg.operands.arguments)
                        .and_then(|arguments| arguments.first())
                    {
                        Some(argument) if argument.kind == ArgumentKind::Positional => {
                            CallbackActual::Value(ValueRef {
                                function: target.call.caller,
                                expression: argument.value,
                            })
                        }
                        Some(_) => CallbackActual::Unknown,
                        None => CallbackActual::Undefined,
                    }
                },
            )
        } else {
            None
        };
        let exec_input = if member == "exec" {
            let input = if let Some(actuals) = self.invocation.actuals.get(&target) {
                actuals.arguments.first().map(|&(value, _)| value)
            } else {
                call.arguments
                    .slice(&cfg.operands.arguments)
                    .and_then(|arguments| arguments.first())
                    .filter(|argument| argument.kind == ArgumentKind::Positional)
                    .map(|argument| ValueRef {
                        function: target.call.caller,
                        expression: argument.value,
                    })
            };
            Some(CallbackActual::StringInput(input))
        } else {
            None
        };
        let next = self.field_names.len() as u32;
        let member =
            MemoryMember::Field(*self.field_names.entry(member.to_owned()).or_insert(next));
        let invocation = ReceiverDelegate {
            target,
            receiver,
            member,
            rejection,
            exec_input,
        };
        if self.standard.delegate_invocations.contains(&invocation) {
            return true;
        }
        if self.standard.delegate_invocations.len() >= self.limits.max_targets {
            self.limit();
            return true;
        }
        self.standard.delegate_invocations.insert(invocation);
        self.standard
            .delegate_receivers
            .entry(receiver)
            .or_default()
            .push(invocation);
        // Native memory has positive stores, not a proof of property absence,
        // accessor completion, or noncallable-join fallback. Qualify that scope.
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
        let mut origins: Vec<_> = self
            .facts
            .get(&receiver)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                break;
            }
            self.bind_receiver_delegate(origin, invocation);
        }
        true
    }
    fn bind_receiver_delegate(&mut self, object: OriginId, invocation: ReceiverDelegate) {
        // ToObject does not turn writes to a primitive source value into
        // properties of the boxed receiver. Reuse the existing origin capability
        // proof; opaque origins remain possible objects with qualified behavior.
        match self.weak_reference_origin(object) {
            Some(false) => return,
            Some(true) => {}
            None => self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                invocation.target.call,
            )),
        }
        if self
            .standard
            .delegate_receiver_bindings
            .contains(&(object, invocation))
        {
            return;
        }
        if self.standard.delegate_receiver_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .delegate_receiver_bindings
            .insert((object, invocation));
        self.standard
            .delegate_objects
            .entry((object, invocation.member))
            .or_default()
            .push(invocation);
        let mut stores: Vec<_> = self
            .field_stores
            .get(&(object, invocation.member))
            .into_iter()
            .flatten()
            .copied()
            .collect();
        stores.sort_by_key(|value| (value.function, value.expression.0));
        for source in stores {
            if !self.step() {
                break;
            }
            self.subscribe_receiver_delegate(source, invocation);
        }
    }
    fn subscribe_receiver_delegate(&mut self, value: ValueRef, invocation: ReceiverDelegate) {
        if self.standard.delegate_stores.contains(&(value, invocation)) {
            return;
        }
        if self.standard.delegate_stores.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.delegate_stores.insert((value, invocation));
        self.standard
            .delegate_values
            .entry(value)
            .or_default()
            .push(invocation);
        let mut origins: Vec<_> = self
            .facts
            .get(&value)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                break;
            }
            // Replay through the same callable activation path as later facts.
            self.queue.push_back((value, origin));
        }
    }
    fn receiver_delegate_value(&mut self, value: ValueRef, binding: CallableValue) {
        for invocation in self
            .standard
            .delegate_values
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            let variants = match self.callback_bound_arguments(binding) {
                invocation_origins::CallbackBoundArguments::Unbound => {
                    vec![(None, Some(invocation.receiver), Vec::new())]
                }
                invocation_origins::CallbackBoundArguments::Known(variants) => variants
                    .into_iter()
                    .map(|(index, bound)| (Some(index), bound.receiver, bound.prefix))
                    .collect(),
                invocation_origins::CallbackBoundArguments::Unknown => {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        invocation.target.call,
                    ));
                    continue;
                }
            };
            for (variant, receiver, prefix) in variants {
                if !self.step() {
                    return;
                }
                let key = (invocation, binding, variant);
                if self.standard.delegate_bindings.contains(&key) {
                    continue;
                }
                if self.standard.delegate_bindings.len() >= self.limits.max_targets {
                    self.limit();
                    return;
                }
                self.standard.delegate_bindings.insert(key);
                if let Some(input) = invocation.exec_input {
                    self.bind_summary_callback(
                        InvocationTarget {
                            call: invocation.target.call,
                            callee: binding.callee,
                            receiver: receiver
                                .map(ReceiverSupply::BoundValue)
                                .unwrap_or(ReceiverSupply::None),
                        },
                        &prefix,
                        &[input],
                        false,
                        None,
                    );
                    continue;
                }
                if let Some(rejection) = invocation.rejection {
                    let Some(cfg) = self.icfg.get_cfg(invocation.target.call.caller) else {
                        continue;
                    };
                    let Some(call) = cfg
                        .operands
                        .calls
                        .get(invocation.target.call.site.0 as usize)
                    else {
                        continue;
                    };
                    let result = ValueRef {
                        function: invocation.target.call.caller,
                        expression: call.result,
                    };
                    self.bind_summary_callback(
                        InvocationTarget {
                            call: invocation.target.call,
                            callee: binding.callee,
                            receiver: receiver
                                .map(ReceiverSupply::BoundValue)
                                .unwrap_or(ReceiverSupply::None),
                        },
                        &prefix,
                        &[CallbackActual::Undefined, rejection],
                        false,
                        Some(result),
                    );
                    continue;
                }
                static DATE_JSON: OnceLock<StandardCallable> = OnceLock::new();
                if self
                    .icfg
                    .call_graph()
                    .standard_callable(invocation.target.callee)
                    == Some(*DATE_JSON.get_or_init(|| {
                        StandardCallable::from_qualified_name("Date.prototype.toJSON")
                            .expect("fixed ECMAScript catalog identity")
                    }))
                {
                    // Native receiver cells prove this method value, not the
                    // preceding ToPrimitive completion or finite-number gate.
                    // Retain only a qualified possible normal-result branch.
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        invocation.target.call,
                    ));
                    let Some(cfg) = self.icfg.get_cfg(invocation.target.call.caller) else {
                        continue;
                    };
                    let Some(call) = cfg
                        .operands
                        .calls
                        .get(invocation.target.call.site.0 as usize)
                    else {
                        continue;
                    };
                    let result = ValueRef {
                        function: invocation.target.call.caller,
                        expression: call.result,
                    };
                    // Existing callback binding forwards only covered ordinary
                    // returns. Async/generator body returns stay unknown, while
                    // receiver/argument evidence is still retained. Outer key
                    // arguments are not supplied to toISOString.
                    self.bind_summary_callback(
                        InvocationTarget {
                            call: invocation.target.call,
                            callee: binding.callee,
                            receiver: receiver
                                .map(ReceiverSupply::BoundValue)
                                .unwrap_or(ReceiverSupply::None),
                        },
                        &prefix,
                        &[],
                        false,
                        Some(result),
                    );
                    continue;
                }
                // Neither API forwards its outer arguments. A bound method
                // still supplies its captured prefix and bound receiver.
                self.install_adapted(
                    invocation.target.call,
                    binding,
                    binding.origin,
                    prefix,
                    receiver,
                    false,
                );
            }
        }
    }
    fn subscribe_string_input(&mut self, transfer: StringInputTransfer) {
        if self.standard.string_input_subscriptions.contains(&transfer) {
            return;
        }
        if self.standard.string_input_subscriptions.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.string_input_subscriptions.insert(transfer);
        self.standard
            .string_inputs
            .entry(transfer.from)
            .or_default()
            .push(transfer);
        let mut origins: Vec<_> = self
            .facts
            .get(&transfer.from)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                return;
            }
            self.string_input_origin(transfer, origin);
        }
    }
    fn string_input_origin(&mut self, transfer: StringInputTransfer, origin: OriginId) {
        let proven = self.ordinary_origin_value(origin).is_some_and(|producer| {
            self.icfg.get_cfg(producer.function).is_some_and(|cfg| {
                cfg.operands
                    .primitive_string_literals
                    .binary_search_by_key(&producer.expression.0, |id| id.0)
                    .is_ok()
            })
        });
        if !proven {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                transfer.target.call,
            ));
            return;
        }
        if self
            .standard
            .string_input_bindings
            .contains(&(transfer, origin))
        {
            return;
        }
        if self.standard.string_input_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .string_input_bindings
            .insert((transfer, origin));
        self.summary_origin_actual(
            transfer.target,
            transfer.from,
            transfer.to,
            origin,
            TransferKind::ActualToFormal,
        );
    }
    /// A caller-proved origin filter records normal binding evidence without
    /// creating an edge which could forward a later incompatible origin.
    fn summary_origin_actual(
        &mut self,
        target: InvocationTarget,
        from: ValueRef,
        to: ValueRef,
        origin: OriginId,
        kind: TransferKind,
    ) {
        let binding = ValueTransfer {
            from: BindingSource::Expression(from),
            to,
            kind,
        };
        if self.observe_summary_transfer(target, binding) {
            if self.output.transfers.len() >= self.limits.max_transfers {
                self.limit();
                return;
            }
            self.output.transfers.push(OriginTransfer {
                from,
                to,
                cause: OriginTransferCause::Invocation {
                    target,
                    kind: binding.kind,
                },
            });
        }
        // Deliberately no adjacency edge: another origin arriving on the same
        // actual may not satisfy the caller's accepted-origin proof.
        self.fact(to, origin);
    }
    fn standard_supplied_callback(&mut self, target: InvocationTarget) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return true;
        };
        if call.kind != InvocationKind::Call
            || !matches!(
                cfg.operands.language,
                OperandLanguage::JavaScript | OperandLanguage::TypeScript
            )
        {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let (constructor, arguments, unknown_tail) =
            if let Some(actuals) = self.invocation.actuals.get(&target) {
                if actuals.constructed {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                    return true;
                }
                (
                    actuals.receiver,
                    actuals
                        .arguments
                        .iter()
                        .map(|&(value, _)| value)
                        .collect::<Vec<_>>(),
                    false,
                )
            } else {
                let raw = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
                let known = raw
                    .iter()
                    .take_while(|argument| argument.kind == ArgumentKind::Positional)
                    .count();
                (
                    call.receiver.map(|expression| ValueRef {
                        function: target.call.caller,
                        expression,
                    }),
                    raw[..known]
                        .iter()
                        .map(|argument| ValueRef {
                            function: target.call.caller,
                            expression: argument.value,
                        })
                        .collect(),
                    known != raw.len(),
                )
            };
        // Callback normal/abrupt outcomes need promise payload storage; this
        // summary binds only invocation actuals, never promise result identity.
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
        let (Some(constructor), Some(&callback)) = (constructor, arguments.first()) else {
            return true;
        };
        let invocation = Arc::new(SuppliedCallback {
            target,
            constructor,
            callback,
            arguments: arguments[1..]
                .iter()
                .copied()
                .map(CallbackActual::Value)
                .collect(),
            unknown_tail,
        });
        if self
            .standard
            .supplied_invocations
            .contains(&(callback, invocation.clone()))
        {
            return true;
        }
        if self.standard.supplied_invocations.len() >= self.limits.max_targets
            || self
                .standard
                .supplied_arguments
                .saturating_add(invocation.arguments.len() + 1)
                > self.limits.max_facts
        {
            self.limit();
            return true;
        }
        self.standard.supplied_arguments += invocation.arguments.len() + 1;
        self.standard
            .supplied_invocations
            .insert((callback, invocation.clone()));
        self.standard
            .supplied_constructors
            .entry(constructor)
            .or_default()
            .push(invocation);
        let mut origins: Vec<_> = self
            .facts
            .get(&constructor)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                break;
            }
            self.queue.push_back((constructor, origin));
        }
        true
    }
    fn canonical_promise_constructor(&self, binding: CallableValue) -> bool {
        let Some(api) = self.icfg.call_graph().standard_callable(binding.callee) else {
            return false;
        };
        static PROMISE: OnceLock<StandardCallable> = OnceLock::new();
        api == *PROMISE.get_or_init(|| {
            StandardCallable::from_qualified_name("Promise")
                .expect("fixed ECMAScript catalog identity")
        }) && matches!(
            self.callback_bound_arguments(binding),
            invocation_origins::CallbackBoundArguments::Unbound
        )
    }
    fn supplied_constructor_value(&mut self, value: ValueRef, binding: CallableValue) {
        if !self.canonical_promise_constructor(binding) {
            return;
        }
        for invocation in self
            .standard
            .supplied_constructors
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            if !self.standard.supplied_ready.insert(invocation.clone()) {
                continue;
            }
            self.standard
                .supplied_callbacks
                .entry(invocation.callback)
                .or_default()
                .push(invocation.clone());
            let mut origins: Vec<_> = self
                .facts
                .get(&invocation.callback)
                .into_iter()
                .flatten()
                .copied()
                .collect();
            origins.sort_by_key(|origin| origin.0);
            for origin in origins {
                if !self.step() {
                    return;
                }
                self.queue.push_back((invocation.callback, origin));
            }
        }
    }
    fn supplied_callback_value(&mut self, value: ValueRef, binding: CallableValue) {
        for invocation in self
            .standard
            .supplied_callbacks
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            let variants = match self.callback_bound_arguments(binding) {
                invocation_origins::CallbackBoundArguments::Unbound => {
                    vec![(None, None, Vec::new())]
                }
                invocation_origins::CallbackBoundArguments::Known(variants) => variants
                    .into_iter()
                    .map(|(index, bound)| (Some(index), bound.receiver, bound.prefix))
                    .collect(),
                invocation_origins::CallbackBoundArguments::Unknown => {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        invocation.target.call,
                    ));
                    continue;
                }
            };
            for (variant, receiver, prefix) in variants {
                if !self.step() {
                    return;
                }
                let key = (invocation.clone(), binding, variant);
                if self.standard.supplied_bindings.contains(&key) {
                    continue;
                }
                if self.standard.supplied_bindings.len() >= self.limits.max_targets {
                    self.limit();
                    return;
                }
                self.standard.supplied_bindings.insert(key);
                self.bind_summary_callback(
                    InvocationTarget {
                        call: invocation.target.call,
                        callee: binding.callee,
                        receiver: receiver
                            .map(ReceiverSupply::BoundValue)
                            .unwrap_or(ReceiverSupply::None),
                    },
                    &prefix,
                    &invocation.arguments,
                    invocation.unknown_tail,
                    None,
                );
            }
        }
    }
    fn bind_summary_callback(
        &mut self,
        target: InvocationTarget,
        prefix: &[ValueRef],
        arguments: &[CallbackActual],
        unknown_tail: bool,
        result: Option<ValueRef>,
    ) {
        let Some(operands) = self.source_callback_operands(target) else {
            return;
        };
        for formal in operands.formals {
            if !self.step() {
                return;
            }
            let (actual, kind) = match formal.kind {
                FormalKind::Receiver => (
                    match target.receiver {
                        ReceiverSupply::BoundValue(value) => CallbackActual::Value(value),
                        _ => CallbackActual::Undefined,
                    },
                    TransferKind::ReceiverToFormal,
                ),
                FormalKind::Positional(position) => {
                    let position = position as usize;
                    let actual = if let Some(&value) = prefix.get(position) {
                        CallbackActual::Value(value)
                    } else {
                        arguments
                            .get(position - prefix.len())
                            .copied()
                            .unwrap_or(if unknown_tail {
                                CallbackActual::Unknown
                            } else {
                                CallbackActual::Undefined
                            })
                    };
                    let kind = if matches!(
                        actual,
                        CallbackActual::Value(_)
                            | CallbackActual::StringInput(_)
                            | CallbackActual::CollectionMember(..)
                            | CallbackActual::Origin(..)
                    ) {
                        TransferKind::ActualToFormal
                    } else {
                        TransferKind::ImplicitToFormal
                    };
                    (actual, kind)
                }
                _ => {
                    self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                        target,
                        kind: TransferKind::PossibleSpreadToFormal,
                    });
                    continue;
                }
            };
            self.bind_summary_actual(target, &formal, actual, kind);
        }
        let Some(result) = result else {
            return;
        };
        if operands.return_partial {
            self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                target,
                kind: TransferKind::ReturnToResult { position: 0 },
            });
            return;
        }
        for returned in operands.returns {
            if !self.step() {
                return;
            }
            self.summary_transfer(
                target,
                ValueTransfer {
                    from: BindingSource::Expression(returned),
                    to: result,
                    kind: TransferKind::ReturnToResult { position: 0 },
                },
            );
        }
    }
    fn bind_summary_actual(
        &mut self,
        target: InvocationTarget,
        formal: &FormalFact,
        actual: CallbackActual,
        kind: TransferKind,
    ) {
        let to = ValueRef {
            function: target.callee,
            expression: formal.value,
        };
        if let CallbackActual::CollectionMember(object, member) = actual {
            let key = (object, member, target, formal.value);
            if self.standard.collection_formal_subscriptions.contains(&key) {
                return;
            }
            if self.standard.collection_formal_subscriptions.len() >= self.limits.max_transfers {
                self.limit();
                return;
            }
            self.standard.collection_formal_subscriptions.insert(key);
            let binding = Arc::new(CollectionFormal {
                target,
                formal: formal.clone(),
            });
            self.standard
                .collection_formals
                .entry((object, member))
                .or_default()
                .push(binding.clone());
            let mut stores: Vec<_> = self
                .field_stores
                .get(&(object, member))
                .into_iter()
                .flatten()
                .copied()
                .collect();
            stores.sort_by_key(|value| (value.function, value.expression.0));
            for value in stores {
                if !self.step() {
                    return;
                }
                self.bind_summary_actual(
                    target,
                    &binding.formal,
                    CallbackActual::Value(value),
                    kind,
                );
            }
            return;
        }
        if let CallbackActual::Origin(from, origin) = actual {
            self.summary_origin_actual(target, from, to, origin, kind);
            return;
        }
        if let CallbackActual::StringInput(input) = actual {
            if let Some(from) = input {
                self.subscribe_string_input(StringInputTransfer { from, to, target });
            } else {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            }
            // A successful ToString produces a defined String, even when
            // its identity has no supported source producer. No default.
            return;
        }
        let default_possible = match actual {
            CallbackActual::Undefined | CallbackActual::Unknown => true,
            CallbackActual::StringInput(_)
            | CallbackActual::CollectionMember(..)
            | CallbackActual::Origin(..) => false,
            CallbackActual::Value(value) => self.icfg.get_cfg(value.function).is_none_or(|cfg| {
                !crate::call_bindings::definitely_defined(&cfg.operands, value.expression, 0)
            }),
        };
        if !(actual == CallbackActual::Undefined && formal.default_value.is_some()) {
            self.summary_transfer(
                target,
                ValueTransfer {
                    from: actual.source(),
                    to,
                    kind,
                },
            );
        }
        if default_possible && let Some(expression) = formal.default_value {
            self.summary_transfer(
                target,
                ValueTransfer {
                    from: BindingSource::Expression(ValueRef {
                        function: target.callee,
                        expression,
                    }),
                    to,
                    kind: TransferKind::DefaultToFormal {
                        evaluation: DefaultEvaluation::Invocation,
                        conditional: actual != CallbackActual::Undefined,
                    },
                },
            );
        }
    }
    pub(super) fn standard_library_call(&mut self, target: InvocationTarget) -> bool {
        static COLLECTIONS: OnceLock<[(Option<StandardCallable>, CollectionOperation); 9]> =
            OnceLock::new();
        static ERROR: OnceLock<StandardCallable> = OnceLock::new();
        static AGGREGATE: OnceLock<StandardCallable> = OnceLock::new();
        let Some(api) = self.icfg.call_graph().standard_callable(target.callee) else {
            return false;
        };
        let collections = COLLECTIONS.get_or_init(|| {
            [
                ("Map", CollectionOperation::Construct(CollectionKind::Map)),
                ("Set", CollectionOperation::Construct(CollectionKind::Set)),
                (
                    "Map.prototype.forEach",
                    CollectionOperation::ForEach(CollectionKind::Map),
                ),
                (
                    "Set.prototype.forEach",
                    CollectionOperation::ForEach(CollectionKind::Set),
                ),
                (
                    "Map.prototype.keys",
                    CollectionOperation::Factory(CollectionIteratorRole::MapKeys),
                ),
                (
                    "Map.prototype.values",
                    CollectionOperation::Factory(CollectionIteratorRole::MapValues),
                ),
                (
                    "Set.prototype.values",
                    CollectionOperation::Factory(CollectionIteratorRole::SetValues),
                ),
                (
                    "%MapIteratorPrototype%.next",
                    CollectionOperation::Next(CollectionKind::Map),
                ),
                (
                    "%SetIteratorPrototype%.next",
                    CollectionOperation::Next(CollectionKind::Set),
                ),
            ]
            .map(|(name, operation)| (StandardCallable::from_qualified_name(name), operation))
        });
        if let Some(&(_, operation)) = collections.iter().find(|(id, _)| *id == Some(api)) {
            return match operation {
                CollectionOperation::Construct(kind) => {
                    self.standard_collection_call(target, kind, true)
                }
                CollectionOperation::ForEach(kind) => {
                    self.standard_collection_call(target, kind, false)
                }
                _ => self.standard_collection_iterator_call(target, operation),
            };
        }
        if api
            == *ERROR.get_or_init(|| {
                StandardCallable::from_qualified_name("Error")
                    .expect("fixed ECMAScript catalog identity")
            })
        {
            return self.standard_error_cause(target, false);
        }
        if api
            == *AGGREGATE.get_or_init(|| {
                StandardCallable::from_qualified_name("AggregateError")
                    .expect("fixed ECMAScript catalog identity")
            })
        {
            return self.standard_error_cause(target, true);
        }
        static REJECT: OnceLock<StandardCallable> = OnceLock::new();
        static THEN: OnceLock<StandardCallable> = OnceLock::new();
        if api
            == *REJECT.get_or_init(|| {
                StandardCallable::from_qualified_name("Promise.reject")
                    .expect("fixed ECMAScript catalog identity")
            })
        {
            return self.standard_promise_rejection(target, false);
        }
        if api
            == *THEN.get_or_init(|| {
                StandardCallable::from_qualified_name("Promise.prototype.then")
                    .expect("fixed ECMAScript catalog identity")
            })
        {
            return self.standard_promise_rejection(target, true);
        }
        static TRY: OnceLock<StandardCallable> = OnceLock::new();
        if api
            == *TRY.get_or_init(|| {
                StandardCallable::from_qualified_name("Promise.try")
                    .expect("fixed ECMAScript catalog identity")
            })
        {
            return self.standard_supplied_callback(target);
        }
        if let Some(member) = receiver_delegate_member(api) {
            return self.standard_receiver_delegate(target, member);
        }
        if let Some(role) = weak_reference_role(api) {
            return self.standard_weak_reference(target, role);
        }
        if let Some(role) = fixed_callback_role(api) {
            return self.standard_fixed_callback(target, role);
        }
        let Some(result_kind) = array_result(api) else {
            return false;
        };
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            self.diagnostic(OriginDiagnostic::InvalidCall(target.call));
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            self.diagnostic(OriginDiagnostic::InvalidCall(target.call));
            return true;
        };
        if (call.kind != InvocationKind::Call
            && !(result_kind == ArrayResult::ConstructedElements
                && call.kind == InvocationKind::Construction))
            || !matches!(
                cfg.operands.language,
                OperandLanguage::JavaScript | OperandLanguage::TypeScript
            )
        {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        let (receiver, args) = if let Some(adapted) = self.invocation.actuals.get(&target) {
            if adapted.constructed && result_kind != ArrayResult::ConstructedElements {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                return true;
            }
            (
                adapted.receiver,
                adapted
                    .arguments
                    .iter()
                    .map(|&(v, _)| v)
                    .collect::<Vec<_>>(),
            )
        } else {
            let args = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
            if args.iter().any(|arg| arg.kind != ArgumentKind::Positional) {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                return true;
            }
            (
                call.receiver.map(|expression| ValueRef {
                    function: target.call.caller,
                    expression,
                }),
                args.iter()
                    .map(|arg| ValueRef {
                        function: target.call.caller,
                        expression: arg.value,
                    })
                    .collect(),
            )
        };
        if matches!(
            result_kind,
            ArrayResult::OfElements | ArrayResult::FromElements
        ) {
            return self.standard_array_factory(Arc::new(ArrayFactoryInvocation {
                target,
                result_kind,
                result,
                receiver,
                args,
            }));
        }
        self.standard_array_policy(target, result_kind, result, receiver, &args)
    }
    fn standard_collection_call(
        &mut self,
        target: InvocationTarget,
        kind: CollectionKind,
        construction: bool,
    ) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return true;
        };
        if !matches!(
            cfg.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        let (constructed, receiver, arguments, unknown_tail) =
            if let Some(actuals) = self.invocation.actuals.get(&target) {
                (
                    actuals.constructed,
                    actuals.receiver,
                    actuals
                        .arguments
                        .iter()
                        .map(|&(value, _)| value)
                        .collect::<Vec<_>>(),
                    false,
                )
            } else {
                let raw = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
                let known = raw
                    .iter()
                    .take_while(|argument| argument.kind == ArgumentKind::Positional)
                    .count();
                (
                    call.kind == InvocationKind::Construction,
                    call.receiver.map(|expression| ValueRef {
                        function: target.call.caller,
                        expression,
                    }),
                    raw[..known]
                        .iter()
                        .map(|argument| ValueRef {
                            function: target.call.caller,
                            expression: argument.value,
                        })
                        .collect(),
                    known != raw.len(),
                )
            };
        // Canonical constructor/receiver identity does not prove untouched
        // iteration, default adder execution, mutation, or normal completion.
        // These summaries retain qualified possible payload/argument paths only.
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
        if constructed != construction {
            return true;
        }
        if construction {
            let seed = OriginSeed {
                value: result,
                type_id: None,
            };
            self.seed(seed);
            let Some(&object) = self.seed_ids.get(&seed) else {
                return true;
            };
            let key = (object, kind);
            if !self.standard.collection_origins.contains(&key) {
                if self.standard.collection_origins.len() >= self.limits.max_facts {
                    self.limit();
                    return true;
                }
                self.standard.collection_origins.insert(key);
                // A preexisting result seed may have reached a receiver before
                // this actual canonical construction established its brand.
                for invocation in self
                    .standard
                    .collection_objects
                    .get(&object)
                    .cloned()
                    .unwrap_or_default()
                {
                    if !self.step() {
                        return true;
                    }
                    self.activate_collection_use(invocation, object);
                }
            }
            if let Some(&input) = arguments.first() {
                self.subscribe_collection_input(
                    input,
                    CollectionInput {
                        call: target.call,
                        object,
                        kind,
                    },
                    false,
                );
            }
        } else {
            let (Some(receiver), Some(&callback)) = (receiver, arguments.first()) else {
                return true;
            };
            // A spread at thisArg does not establish implicit Undefined. Keep
            // that unsupported binding unknown instead of guessing a receiver.
            if arguments.len() < 2 && unknown_tail {
                return true;
            }
            let invocation = CollectionForEach {
                target,
                receiver,
                callback,
                this_arg: arguments.get(1).copied(),
                kind,
            };
            self.register_collection_use(CollectionUse::ForEach(invocation));
        }
        true
    }
    fn subscribe_collection_input(&mut self, value: ValueRef, input: CollectionInput, entry: bool) {
        let subscriptions = if entry {
            &mut self.standard.collection_entry_subscriptions
        } else {
            &mut self.standard.collection_input_subscriptions
        };
        if subscriptions.contains(&(value, input)) {
            return;
        }
        if subscriptions.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        subscriptions.insert((value, input));
        if entry {
            self.standard
                .collection_entries
                .entry(value)
                .or_default()
                .push(input);
        } else {
            self.standard
                .collection_inputs
                .entry(value)
                .or_default()
                .push(input);
        }
        let mut origins: Vec<_> = self
            .facts
            .get(&value)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                return;
            }
            if entry {
                self.collection_entry_origin(input, origin);
            } else {
                self.collection_input_origin(input, origin);
            }
        }
    }
    fn collection_input_origin(&mut self, input: CollectionInput, origin: OriginId) {
        if self
            .standard
            .collection_input_bindings
            .contains(&(input, origin))
        {
            return;
        }
        if self.standard.collection_input_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .collection_input_bindings
            .insert((input, origin));
        let Some(producer) = self.ordinary_origin_value(origin) else {
            return;
        };
        let Some(values) = self.array_actuals(producer) else {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(input.call));
            return;
        };
        // Native literal operands are a qualified may-value recipe, not proof
        // that a custom iterator or replaced Map.set/Set.add stored these values.
        for value in values {
            if !self.step() {
                return;
            }
            match input.kind {
                CollectionKind::Map => self.subscribe_collection_input(value, input, true),
                CollectionKind::Set => self.bind_field(
                    FieldAccess {
                        member: MemoryMember::SetValue,
                        value,
                        store: true,
                    },
                    input.object,
                ),
            }
        }
    }
    fn collection_entry_origin(&mut self, input: CollectionInput, origin: OriginId) {
        if self
            .standard
            .collection_entry_bindings
            .contains(&(input, origin))
        {
            return;
        }
        if self.standard.collection_entry_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .collection_entry_bindings
            .insert((input, origin));
        let Some(producer) = self.ordinary_origin_value(origin) else {
            return;
        };
        let Some(pair) = self.array_actuals(producer) else {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(input.call));
            return;
        };
        let (Some(&key), Some(&value)) = (pair.first(), pair.get(1)) else {
            // Missing/generated entry values have no source expression to
            // invent. This initial recipe leaves their argument roles unknown.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(input.call));
            return;
        };
        self.bind_field(
            FieldAccess {
                member: MemoryMember::MapKey,
                value: key,
                store: true,
            },
            input.object,
        );
        self.bind_field(
            FieldAccess {
                member: MemoryMember::MapValue,
                value,
                store: true,
            },
            input.object,
        );
    }
    fn register_collection_use(&mut self, invocation: CollectionUse) {
        if self.standard.collection_invocations.contains(&invocation) {
            return;
        }
        if self.standard.collection_invocations.len() >= self.limits.max_targets {
            self.limit();
            return;
        }
        self.standard.collection_invocations.insert(invocation);
        let receiver = invocation.receiver();
        self.standard
            .collection_receivers
            .entry(receiver)
            .or_default()
            .push(invocation);
        let mut origins: Vec<_> = self
            .facts
            .get(&receiver)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                return;
            }
            self.collection_receiver_origin(invocation, origin);
        }
    }
    fn collection_receiver_origin(&mut self, invocation: CollectionUse, object: OriginId) {
        let key = (object, invocation);
        if self.standard.collection_object_bindings.contains(&key) {
            return;
        }
        if self.standard.collection_object_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.collection_object_bindings.insert(key);
        self.standard
            .collection_objects
            .entry(object)
            .or_default()
            .push(invocation);
        self.activate_collection_use(invocation, object);
    }
    fn activate_collection_use(&mut self, invocation: CollectionUse, object: OriginId) {
        match invocation {
            CollectionUse::ForEach(invocation) => {
                if self
                    .standard
                    .collection_origins
                    .contains(&(object, invocation.kind))
                {
                    self.subscribe_collection_callback(CollectionCallback { invocation, object });
                }
            }
            CollectionUse::Factory(factory) => {
                if !self
                    .standard
                    .collection_origins
                    .contains(&(object, factory.role.kind()))
                {
                    return;
                }
                let seed = OriginSeed {
                    value: factory.result,
                    type_id: None,
                };
                self.seed(seed);
                let Some(&iterator) = self.seed_ids.get(&seed) else {
                    return;
                };
                if iterator == object {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        factory.target.call,
                    ));
                    return;
                }
                // Store actual collection provenance in the same origin lane as
                // other library-owned cells. No input value is made an iterator.
                self.store_field_origin(iterator, factory.role.slot(), object);
            }
            CollectionUse::Next(next) => {
                for role in [
                    CollectionIteratorRole::MapKeys,
                    CollectionIteratorRole::MapValues,
                    CollectionIteratorRole::SetValues,
                ] {
                    if role.kind() != next.kind {
                        continue;
                    }
                    let mut sources: Vec<_> = self
                        .field_origins
                        .get(&(object, role.slot()))
                        .into_iter()
                        .flatten()
                        .copied()
                        .collect();
                    sources.sort_by_key(|origin| origin.0);
                    for source in sources {
                        if !self.step() {
                            return;
                        }
                        self.collection_iterator_result(next, object, source, role);
                    }
                }
            }
        }
    }
    fn standard_collection_iterator_call(
        &mut self,
        target: InvocationTarget,
        operation: CollectionOperation,
    ) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return true;
        };
        if !matches!(
            cfg.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) {
            return true;
        }
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
        let receiver = if let Some(actuals) = self.invocation.actuals.get(&target) {
            if actuals.constructed {
                return true;
            }
            actuals.receiver
        } else {
            if call.kind != InvocationKind::Call {
                return true;
            }
            call.receiver.map(|expression| ValueRef {
                function: target.call.caller,
                expression,
            })
        };
        let Some(receiver) = receiver else {
            return true;
        };
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        let invocation = match operation {
            CollectionOperation::Factory(role) => {
                CollectionUse::Factory(CollectionIteratorFactory {
                    target,
                    receiver,
                    result,
                    role,
                })
            }
            CollectionOperation::Next(kind) => CollectionUse::Next(CollectionIteratorNext {
                target,
                receiver,
                result,
                kind,
            }),
            _ => return true,
        };
        self.register_collection_use(invocation);
        true
    }
    pub(super) fn standard_member_origin_stored(
        &mut self,
        object: OriginId,
        member: MemoryMember,
        source: OriginId,
    ) {
        let Some(role) = CollectionIteratorRole::from_slot(member) else {
            return;
        };
        for invocation in self
            .standard
            .collection_objects
            .get(&object)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            if let CollectionUse::Next(next) = invocation
                && next.kind == role.kind()
            {
                self.collection_iterator_result(next, object, source, role);
            }
        }
    }
    fn collection_iterator_result(
        &mut self,
        next: CollectionIteratorNext,
        iterator: OriginId,
        source: OriginId,
        role: CollectionIteratorRole,
    ) {
        if !self
            .standard
            .collection_origins
            .contains(&(source, role.kind()))
        {
            return;
        }
        let seed = OriginSeed {
            value: next.result,
            type_id: None,
        };
        self.seed(seed);
        let Some(&object) = self.seed_ids.get(&seed) else {
            return;
        };
        if object == iterator || object == source {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                next.target.call,
            ));
            return;
        }
        let value = if let Some(&value) = self.field_names.get("value") {
            value
        } else {
            if self.field_names.len() >= self.limits.max_transfers {
                self.limit();
                return;
            }
            let value = self.field_names.len() as u32;
            self.field_names.insert("value".into(), value);
            value
        };
        // Only canonical next on a compatible actual iterator publishes payload.
        // Generic spelling-based deferred readers receive no Yielded data here.
        self.bind_array_element_copy(
            source,
            ElementCopy {
                result: next.result,
                call: next.target.call,
                mode: ElementCopyMode::Members {
                    source: role.source(),
                    target: MemoryMember::Field(value),
                    object: object.0,
                },
            },
        );
    }
    fn subscribe_collection_callback(&mut self, binding: CollectionCallback) {
        if self
            .standard
            .collection_callback_subscriptions
            .contains(&binding)
        {
            return;
        }
        if self.standard.collection_callback_subscriptions.len() >= self.limits.max_targets {
            self.limit();
            return;
        }
        self.standard
            .collection_callback_subscriptions
            .insert(binding);
        let callback = binding.invocation.callback;
        self.standard
            .collection_callbacks
            .entry(callback)
            .or_default()
            .push(binding);
        let mut origins: Vec<_> = self
            .facts
            .get(&callback)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                return;
            }
            self.queue.push_back((callback, origin));
        }
    }
    fn collection_callback_value(&mut self, value: ValueRef, binding: CallableValue) {
        for callback in self
            .standard
            .collection_callbacks
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            let invocation = callback.invocation;
            let variants = match self.callback_bound_arguments(binding) {
                invocation_origins::CallbackBoundArguments::Unbound => {
                    vec![(None, invocation.this_arg, Vec::new())]
                }
                invocation_origins::CallbackBoundArguments::Known(variants) => variants
                    .into_iter()
                    .map(|(index, bound)| (Some(index), bound.receiver, bound.prefix))
                    .collect(),
                invocation_origins::CallbackBoundArguments::Unknown => {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        invocation.target.call,
                    ));
                    continue;
                }
            };
            for (variant, receiver, prefix) in variants {
                if !self.step() {
                    return;
                }
                let key = (callback, binding, variant);
                if self.standard.collection_callback_bindings.contains(&key) {
                    continue;
                }
                if self.standard.collection_callback_bindings.len() >= self.limits.max_targets {
                    self.limit();
                    return;
                }
                self.standard.collection_callback_bindings.insert(key);
                let (value, second) = match invocation.kind {
                    CollectionKind::Map => (MemoryMember::MapValue, MemoryMember::MapKey),
                    CollectionKind::Set => (MemoryMember::SetValue, MemoryMember::SetValue),
                };
                self.bind_summary_callback(
                    InvocationTarget {
                        call: invocation.target.call,
                        callee: binding.callee,
                        receiver: receiver
                            .map(ReceiverSupply::BoundValue)
                            .unwrap_or(ReceiverSupply::None),
                    },
                    &prefix,
                    &[
                        CallbackActual::CollectionMember(callback.object, value),
                        CallbackActual::CollectionMember(callback.object, second),
                        CallbackActual::Origin(invocation.receiver, callback.object),
                    ],
                    false,
                    None,
                );
            }
        }
    }
    /// Retain only explicit rejection and the supplied rejection reaction.
    /// Fulfillment, propagation through absent handlers and species/completion
    /// outcomes remain qualified; a callback return never aliases a Promise.
    fn standard_promise_rejection(&mut self, target: InvocationTarget, then: bool) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return true;
        };
        if call.kind != InvocationKind::Call
            || !matches!(
                cfg.operands.language,
                OperandLanguage::JavaScript | OperandLanguage::TypeScript
            )
        {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        let (receiver, arguments, unknown_tail) =
            if let Some(actuals) = self.invocation.actuals.get(&target) {
                if actuals.constructed {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                    return true;
                }
                (
                    actuals.receiver,
                    actuals
                        .arguments
                        .iter()
                        .map(|&(value, _)| value)
                        .collect::<Vec<_>>(),
                    false,
                )
            } else {
                let raw = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
                let known = raw
                    .iter()
                    .take_while(|argument| argument.kind == ArgumentKind::Positional)
                    .count();
                (
                    call.receiver.map(|expression| ValueRef {
                        function: target.call.caller,
                        expression,
                    }),
                    raw[..known]
                        .iter()
                        .map(|argument| ValueRef {
                            function: target.call.caller,
                            expression: argument.value,
                        })
                        .collect(),
                    known != raw.len(),
                )
            };
        // No scheduler, fulfillment, custom constructor capabilities, species,
        // or reaction completion is inferred from this narrow payload model.
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
        let Some(receiver) = receiver else {
            return true;
        };
        if then {
            let Some(&callback) = arguments.get(1) else {
                return true;
            };
            let reaction = RejectionReaction {
                target,
                receiver,
                callback,
            };
            if self.standard.rejection_invocations.contains(&reaction) {
                return true;
            }
            if self.standard.rejection_invocations.len() >= self.limits.max_targets {
                self.limit();
                return true;
            }
            self.standard.rejection_invocations.insert(reaction);
            self.standard
                .rejection_receivers
                .entry(receiver)
                .or_default()
                .push(reaction);
            let mut origins: Vec<_> = self
                .facts
                .get(&receiver)
                .into_iter()
                .flatten()
                .copied()
                .collect();
            origins.sort_by_key(|origin| origin.0);
            for origin in origins {
                if !self.step() {
                    break;
                }
                self.bind_rejection_receiver(origin, reaction);
            }
        } else {
            let reason = arguments
                .first()
                .copied()
                .map(CallbackActual::Value)
                .unwrap_or(if unknown_tail {
                    CallbackActual::Unknown
                } else {
                    CallbackActual::Undefined
                });
            let invocation = PromiseRejection {
                target,
                result,
                reason,
            };
            if self
                .standard
                .reject_invocations
                .contains(&(receiver, invocation))
            {
                return true;
            }
            if self.standard.reject_invocations.len() >= self.limits.max_targets {
                self.limit();
                return true;
            }
            self.standard
                .reject_invocations
                .insert((receiver, invocation));
            self.standard
                .reject_constructors
                .entry(receiver)
                .or_default()
                .push(invocation);
            let mut origins: Vec<_> = self
                .facts
                .get(&receiver)
                .into_iter()
                .flatten()
                .copied()
                .collect();
            origins.sort_by_key(|origin| origin.0);
            for origin in origins {
                if !self.step() {
                    break;
                }
                self.queue.push_back((receiver, origin));
            }
        }
        true
    }
    fn promise_rejection_constructor(&mut self, value: ValueRef, binding: CallableValue) {
        if !self.canonical_promise_constructor(binding) {
            return;
        }
        for invocation in self
            .standard
            .reject_constructors
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            if !self.standard.reject_ready.insert(invocation) {
                continue;
            }
            let allocation = OriginSeed {
                value: invocation.result,
                type_id: None,
            };
            self.seed(allocation);
            let Some(&object) = self.seed_ids.get(&allocation) else {
                continue;
            };
            match invocation.reason {
                CallbackActual::Value(reason) => self.bind_field(
                    FieldAccess {
                        member: MemoryMember::Rejected,
                        value: reason,
                        store: true,
                    },
                    object,
                ),
                CallbackActual::Undefined => {
                    if self.standard.rejected_undefined.len() >= self.limits.max_facts {
                        self.limit();
                        return;
                    }
                    self.standard.rejected_undefined.insert(object);
                    for reaction in self
                        .standard
                        .rejection_objects
                        .get(&object)
                        .cloned()
                        .unwrap_or_default()
                    {
                        if !self.step() {
                            return;
                        }
                        self.subscribe_rejection_callback(RejectionCallback {
                            reaction,
                            reason: CallbackActual::Undefined,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    fn bind_rejection_receiver(&mut self, object: OriginId, reaction: RejectionReaction) {
        if self
            .standard
            .rejection_object_bindings
            .contains(&(object, reaction))
        {
            return;
        }
        if self.standard.rejection_object_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .rejection_object_bindings
            .insert((object, reaction));
        self.standard
            .rejection_objects
            .entry(object)
            .or_default()
            .push(reaction);
        let mut reasons: Vec<_> = self
            .field_stores
            .get(&(object, MemoryMember::Rejected))
            .into_iter()
            .flatten()
            .copied()
            .collect();
        reasons.sort_by_key(|value| (value.function, value.expression.0));
        for reason in reasons {
            if !self.step() {
                return;
            }
            self.subscribe_rejection_callback(RejectionCallback {
                reaction,
                reason: CallbackActual::Value(reason),
            });
        }
        if self.standard.rejected_undefined.contains(&object) {
            self.subscribe_rejection_callback(RejectionCallback {
                reaction,
                reason: CallbackActual::Undefined,
            });
        }
    }
    fn subscribe_rejection_callback(&mut self, invocation: RejectionCallback) {
        if self.standard.rejection_subscriptions.contains(&invocation) {
            return;
        }
        if self.standard.rejection_subscriptions.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.rejection_subscriptions.insert(invocation);
        let callback = invocation.reaction.callback;
        self.standard
            .rejection_callbacks
            .entry(callback)
            .or_default()
            .push(invocation);
        let mut origins: Vec<_> = self
            .facts
            .get(&callback)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                return;
            }
            self.queue.push_back((callback, origin));
        }
    }
    fn rejection_callback_value(&mut self, value: ValueRef, binding: CallableValue) {
        for invocation in self
            .standard
            .rejection_callbacks
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            let variants = match self.callback_bound_arguments(binding) {
                invocation_origins::CallbackBoundArguments::Unbound => {
                    vec![(None, None, Vec::new())]
                }
                invocation_origins::CallbackBoundArguments::Known(variants) => variants
                    .into_iter()
                    .map(|(index, bound)| (Some(index), bound.receiver, bound.prefix))
                    .collect(),
                invocation_origins::CallbackBoundArguments::Unknown => {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        invocation.reaction.target.call,
                    ));
                    continue;
                }
            };
            for (variant, receiver, prefix) in variants {
                if !self.step() {
                    return;
                }
                let key = (invocation, binding, variant);
                if self.standard.rejection_bindings.contains(&key) {
                    continue;
                }
                if self.standard.rejection_bindings.len() >= self.limits.max_targets {
                    self.limit();
                    return;
                }
                self.standard.rejection_bindings.insert(key);
                self.bind_summary_callback(
                    InvocationTarget {
                        call: invocation.reaction.target.call,
                        callee: binding.callee,
                        receiver: receiver
                            .map(ReceiverSupply::BoundValue)
                            .unwrap_or(ReceiverSupply::None),
                    },
                    &prefix,
                    &[invocation.reason],
                    false,
                    None,
                );
            }
        }
    }
    fn standard_error_cause(&mut self, target: InvocationTarget, aggregate: bool) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            self.diagnostic(OriginDiagnostic::InvalidCall(target.call));
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            self.diagnostic(OriginDiagnostic::InvalidCall(target.call));
            return true;
        };
        if !matches!(
            cfg.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) || !matches!(
            call.kind,
            InvocationKind::Call | InvocationKind::Construction
        ) {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        let option_index = if aggregate { 2 } else { 1 };
        let (input, options) = if let Some(actuals) = self.invocation.actuals.get(&target) {
            (
                actuals.arguments.first().map(|&(value, _)| value),
                actuals.arguments.get(option_index).map(|&(value, _)| value),
            )
        } else {
            let arguments = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
            if arguments
                .iter()
                .any(|argument| argument.kind != ArgumentKind::Positional)
            {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                return true;
            }
            (
                arguments.first().map(|argument| ValueRef {
                    function: target.call.caller,
                    expression: argument.value,
                }),
                arguments.get(option_index).map(|argument| ValueRef {
                    function: target.call.caller,
                    expression: argument.value,
                }),
            )
        };
        // Both call and construction create a distinct Error. This summary is
        // conditional on normal message conversion/InstallErrorCause completion;
        // native data cells do not execute inherited properties or accessors.
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
        self.seed(OriginSeed {
            value: result,
            type_id: None,
        });
        if aggregate
            && let Some(&parent) = self.seed_ids.get(&OriginSeed {
                value: result,
                type_id: None,
            })
        {
            if let Some(inner) =
                self.derived_allocation(parent, result, DerivedAllocationRole::AggregateErrorErrors)
            {
                let next = self.field_names.len() as u32;
                let errors = *self.field_names.entry("errors".to_owned()).or_insert(next);
                self.store_field_origin(parent, MemoryMember::Field(errors), inner);
                if let Some(input) = input {
                    let copy = ElementCopy {
                        result,
                        call: target.call,
                        mode: ElementCopyMode::Derived(inner.0),
                    };
                    if !self
                        .standard
                        .element_copies
                        .get(&input)
                        .is_some_and(|copies| copies.contains(&copy))
                    {
                        if self.field_access_count >= self.limits.max_transfers {
                            self.limit();
                            return true;
                        }
                        self.field_access_count += 1;
                        self.subscribe_array_copy(input, copy);
                    }
                }
            }
        }
        if let Some(options) = options {
            let next = self.field_names.len() as u32;
            let cause = *self.field_names.entry("cause".to_owned()).or_insert(next);
            let copy = ElementCopy {
                result,
                call: target.call,
                mode: ElementCopyMode::Field(cause),
            };
            if !self
                .standard
                .element_copies
                .get(&options)
                .is_some_and(|copies| copies.contains(&copy))
            {
                if self.field_access_count >= self.limits.max_transfers {
                    self.limit();
                    return true;
                }
                self.field_access_count += 1;
                self.subscribe_array_copy(options, copy);
            }
        }
        true
    }
    fn standard_array_policy(
        &mut self,
        target: InvocationTarget,
        result_kind: ArrayResult,
        result: ValueRef,
        receiver: Option<ValueRef>,
        args: &[ValueRef],
    ) -> bool {
        if matches!(
            result_kind,
            ArrayResult::ConstructedElements | ArrayResult::OfElements
        ) {
            self.seed(OriginSeed {
                value: result,
                type_id: None,
            });
            if result_kind == ArrayResult::ConstructedElements && args.len() == 1 {
                self.single_array_argument(
                    args[0],
                    ElementCopy {
                        result,
                        call: target.call,
                        mode: ElementCopyMode::Direct,
                    },
                );
            } else {
                for &value in args {
                    if !self.step() {
                        break;
                    }
                    self.memory_access(result, MemoryMember::Element, value, true);
                }
            }
            return true;
        }
        let receiver = if result_kind == ArrayResult::FromElements {
            // Source iteration/Get hooks are not implied by Array brand or
            // merged members. Preserve possible members with this qualification.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            args.first().copied()
        } else if result_kind == ArrayResult::Grouping {
            // Element/index roles are available independently of iteration
            // protocols, key conversion and grouped-result storage.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            args.first().copied()
        } else {
            receiver
        };
        let Some(receiver) = receiver else {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        };
        if matches!(
            result_kind,
            ArrayResult::ElementValue
                | ArrayResult::CopiedElements
                | ArrayResult::MutatedReceiver
                | ArrayResult::FilledReceiver
        ) && self
            .icfg
            .get_cfg(receiver.function)
            .and_then(|cfg| cfg.operands.expressions.get(receiver.expression.0 as usize))
            .is_some_and(|expression| expression.kind == ExpressionKind::Literal)
        {
            // ToObject cannot establish identity with the primitive source
            // value, and nullish receivers fail before any element operation.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        // These intrinsic effects have no callback operand. Element is the
        // existing merged-index may-flow cell, not a length/order/deletion model.
        let mutator = match result_kind {
            ArrayResult::ElementValue => {
                self.memory_access(receiver, MemoryMember::Element, result, false);
                true
            }
            ArrayResult::CopiedElements => {
                self.seed(OriginSeed {
                    value: result,
                    type_id: None,
                });
                self.subscribe_array_copy(
                    receiver,
                    ElementCopy {
                        result,
                        call: target.call,
                        mode: ElementCopyMode::Direct,
                    },
                );
                true
            }
            ArrayResult::MutatedReceiver | ArrayResult::FilledReceiver => {
                if result_kind == ArrayResult::FilledReceiver
                    && let Some(&value) = args.first()
                {
                    self.memory_access(receiver, MemoryMember::Element, value, true);
                }
                self.edge(
                    receiver,
                    result,
                    OriginTransferCause::Invocation {
                        target,
                        kind: TransferKind::ReturnToResult { position: 0 },
                    },
                );
                true
            }
            _ => false,
        };
        if mutator {
            return true;
        }
        let reduction = matches!(result_kind, ArrayResult::Reduce | ArrayResult::ReduceRight);
        let invocation = ArrayCallbackInvocation {
            call: target.call,
            api: target.callee,
            result_kind,
            receiver,
            result,
            this_arg: if result_kind == ArrayResult::FromElements {
                args.get(2).copied()
            } else if reduction
                || matches!(
                    result_kind,
                    ArrayResult::Sort | ArrayResult::Sorted | ArrayResult::Grouping
                )
            {
                None
            } else {
                args.get(1).copied()
            },
            initial: if reduction {
                args.get(1).copied()
            } else {
                None
            },
        };
        if result_kind == ArrayResult::Flat {
            if args.is_empty() {
                self.accept_array_callback(invocation);
            } else {
                // Depth conversion/value semantics are not available as typed
                // facts; do not interpret source literal spelling here.
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            }
            return true;
        }
        if result_kind == ArrayResult::FromElements && args.len() == 1 {
            self.seed(OriginSeed {
                value: result,
                type_id: None,
            });
            self.subscribe_array_copy(
                receiver,
                ElementCopy {
                    result,
                    call: target.call,
                    mode: ElementCopyMode::Direct,
                },
            );
            return true;
        }
        let callback_index = usize::from(matches!(
            result_kind,
            ArrayResult::FromElements | ArrayResult::Grouping
        ));
        let Some(&argument) = args.get(callback_index) else {
            if matches!(result_kind, ArrayResult::Sort | ArrayResult::Sorted) {
                self.accept_array_callback(invocation);
            } else {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            }
            return true;
        };
        if self.standard.callbacks_by_value.len() >= self.limits.max_targets {
            self.limit();
            return true;
        }
        self.standard
            .callbacks_by_value
            .entry(argument)
            .or_default()
            .push(invocation);
        if !matches!(
            invocation.result_kind,
            ArrayResult::OriginalValue
                | ArrayResult::Reduce
                | ArrayResult::ReduceRight
                | ArrayResult::Sort
                | ArrayResult::Sorted
        ) {
            self.seed(OriginSeed {
                value: invocation.result,
                type_id: None,
            });
        }
        let origins: Vec<_> = self
            .facts
            .get(&argument)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for origin in origins {
            self.queue.push_back((argument, origin));
        }
        true
    }
    // Successful input-result flow requires a callable callback, independently of
    // whether its body or any formal parameters are available to this query.
    fn accept_array_callback(&mut self, invocation: ArrayCallbackInvocation) {
        if !self.standard.accepted_calls.insert(invocation.call) {
            return;
        }
        match invocation.result_kind {
            ArrayResult::OriginalValue => self.memory_access(
                invocation.receiver,
                MemoryMember::Element,
                invocation.result,
                false,
            ),
            ArrayResult::OriginalElements | ArrayResult::Sorted | ArrayResult::Flat => {
                self.seed(OriginSeed {
                    value: invocation.result,
                    type_id: None,
                });
                self.subscribe_array_copy(
                    invocation.receiver,
                    ElementCopy {
                        result: invocation.result,
                        call: invocation.call,
                        mode: if invocation.result_kind == ArrayResult::Flat {
                            ElementCopyMode::FlattenOne
                        } else {
                            ElementCopyMode::Direct
                        },
                    },
                );
            }
            ArrayResult::Sort => self.edge(
                invocation.receiver,
                invocation.result,
                OriginTransferCause::Invocation {
                    target: InvocationTarget {
                        call: invocation.call,
                        callee: invocation.api,
                        receiver: ReceiverSupply::None,
                    },
                    kind: TransferKind::ReturnToResult { position: 0 },
                },
            ),
            ArrayResult::MappedElements
            | ArrayResult::FlatMappedElements
            | ArrayResult::ConstructedElements
            | ArrayResult::OfElements
            | ArrayResult::FromElements
            | ArrayResult::Grouping
            | ArrayResult::Scalar
            | ArrayResult::Reduce
            | ArrayResult::ReduceRight
            | ArrayResult::ElementValue
            | ArrayResult::CopiedElements
            | ArrayResult::MutatedReceiver
            | ArrayResult::FilledReceiver => {}
        }
    }
    pub(super) fn finish_array_callbacks(&mut self) {
        let mut calls: Vec<_> = self
            .standard
            .callbacks_by_value
            .values()
            .flatten()
            .map(|invocation| invocation.call)
            .collect();
        calls.sort_by_key(|call| (call.caller, call.site.0));
        calls.dedup();
        for call in calls {
            if !self.step() {
                break;
            }
            if !self.standard.accepted_calls.contains(&call) {
                // Unknown or unrepresented callback capabilities cannot establish
                // successful library result flow. Keep this query qualified.
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
            }
        }
        let mut unsupported: Vec<_> = self
            .standard
            .flatten_values
            .iter()
            .filter(|(value, _)| {
                self.facts
                    .get(value)
                    .is_none_or(|origins| origins.is_empty())
            })
            .flat_map(|(_, copies)| copies.iter().map(|copy| copy.call))
            .chain(
                self.standard
                    .element_copies
                    .iter()
                    .filter(|(value, _)| {
                        self.facts
                            .get(value)
                            .is_none_or(|origins| origins.is_empty())
                    })
                    .flat_map(|(_, copies)| {
                        copies
                            .iter()
                            .filter(|copy| copy.mode == ElementCopyMode::FlattenOne)
                            .map(|copy| copy.call)
                    }),
            )
            .collect();
        unsupported.extend(
            self.standard
                .single_array_arguments
                .iter()
                .filter(|(value, _)| {
                    self.facts
                        .get(value)
                        .is_none_or(|origins| origins.is_empty())
                })
                .flat_map(|(_, copies)| copies.iter().map(|copy| copy.call)),
        );
        unsupported.sort_by_key(|call| (call.caller, call.site.0));
        unsupported.dedup();
        for call in unsupported {
            if !self.step() {
                break;
            }
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(call));
        }
    }
    fn standard_weak_reference(
        &mut self,
        target: InvocationTarget,
        role: WeakReferenceRole,
    ) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            self.diagnostic(OriginDiagnostic::InvalidCall(target.call));
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            self.diagnostic(OriginDiagnostic::InvalidCall(target.call));
            return true;
        };
        if !matches!(
            cfg.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) || !matches!(
            call.kind,
            InvocationKind::Call | InvocationKind::Construction
        ) {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        let (constructed, receiver, argument) =
            if let Some(actuals) = self.invocation.actuals.get(&target) {
                (
                    actuals.constructed,
                    actuals.receiver,
                    actuals.arguments.first().map(|&(value, _)| value),
                )
            } else {
                let args = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
                if args
                    .iter()
                    .any(|argument| argument.kind != ArgumentKind::Positional)
                {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                    return true;
                }
                (
                    call.kind == InvocationKind::Construction,
                    call.receiver.map(|expression| ValueRef {
                        function: target.call.caller,
                        expression,
                    }),
                    args.first().map(|argument| ValueRef {
                        function: target.call.caller,
                        expression: argument.value,
                    }),
                )
            };
        match role {
            WeakReferenceRole::Construct if constructed => {
                let Some(argument) = argument else {
                    return true;
                };
                let construction = WeakConstruction {
                    result,
                    call: target.call,
                };
                if self
                    .standard
                    .weak_constructor_bindings
                    .contains(&(argument, construction))
                {
                    return true;
                }
                if self.standard.weak_constructor_bindings.len() >= self.limits.max_transfers {
                    self.limit();
                    return true;
                }
                self.standard
                    .weak_constructor_bindings
                    .insert((argument, construction));
                self.standard
                    .weak_constructors
                    .entry(argument)
                    .or_default()
                    .push(construction);
                let mut origins: Vec<_> = self
                    .facts
                    .get(&argument)
                    .into_iter()
                    .flatten()
                    .copied()
                    .collect();
                origins.sort_by_key(|origin| origin.0);
                for origin in origins {
                    self.weak_constructor_origin(argument, origin, construction);
                }
            }
            WeakReferenceRole::Dereference if !constructed => {
                let Some(receiver) = receiver else {
                    return true;
                };
                if self.standard.weak_read_bindings.contains(&(result, target)) {
                    return true;
                }
                if self.standard.weak_read_bindings.len() >= self.limits.max_transfers {
                    self.limit();
                    return true;
                }
                self.standard.weak_read_bindings.insert((result, target));
                self.standard
                    .weak_reads
                    .entry(result)
                    .or_default()
                    .push(target);
                // Only a supported constructor writes this internal member. A
                // user field, element or unbranded receiver cannot supply it.
                self.memory_access(receiver, MemoryMember::WeakTarget, result, false);
            }
            _ => {}
        }
        true
    }
    fn array_origin(&self, origin: OriginId) -> bool {
        self.derived_array_origin(origin)
            || self
                .ordinary_origin_value(origin)
                .is_some_and(|value| self.native_array_value(value))
    }
    fn weak_reference_origin(&self, origin: OriginId) -> Option<bool> {
        if self.derived_array_origin(origin) {
            return Some(true);
        }
        let value = self.ordinary_origin_value(origin)?;
        let expression = self
            .icfg
            .get_cfg(value.function)?
            .operands
            .expressions
            .get(value.expression.0 as usize)?;
        if expression.kind == ExpressionKind::Literal {
            return Some(false);
        }
        if self.function_value_origin(origin)
            || matches!(
                expression.kind,
                ExpressionKind::Collection | ExpressionKind::Construction(_)
            )
            || matches!(expression.kind, ExpressionKind::CallResult(site)
                if self.icfg.get_cfg(value.function)
                    .and_then(|cfg| cfg.operands.calls.get(site.0 as usize))
                    .is_some_and(|call| call.kind == InvocationKind::Construction))
        {
            Some(true)
        } else {
            // A nominal annotation alone is not runtime object capability. In
            // particular, opaque/structural type seeds cannot bypass the guard.
            None
        }
    }
    fn weak_constructor_origin(
        &mut self,
        argument: ValueRef,
        origin: OriginId,
        construction: WeakConstruction,
    ) {
        if !self.step() {
            return;
        }
        match self.weak_reference_origin(origin) {
            Some(true) => {}
            Some(false) => return,
            None => {
                // An opaque origin can be weakly holdable on a successful path;
                // retain that possibility without asserting runtime capability.
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                    construction.call,
                ));
            }
        }
        let allocation = OriginSeed {
            value: construction.result,
            type_id: None,
        };
        self.seed(allocation);
        let Some(&object) = self.seed_ids.get(&allocation) else {
            return;
        };
        if self
            .field_stores
            .get(&(object, MemoryMember::WeakTarget))
            .is_some_and(|values| values.contains(&argument))
        {
            // A later accepted origin must reach existing reads, without
            // forwarding primitive/unknown origins from this same expression.
            let mut reads: Vec<_> = self
                .field_loads
                .get(&(object, MemoryMember::WeakTarget))
                .into_iter()
                .flatten()
                .copied()
                .collect();
            reads.sort_by_key(|value| (value.function, value.expression.0));
            for read in reads {
                self.weak_target_return_origin(argument, read, origin);
            }
        } else {
            // Attach storage to the new allocation alone, not every possible
            // origin that a merged caller may also carry at the result value.
            self.bind_field(
                FieldAccess {
                    member: MemoryMember::WeakTarget,
                    value: argument,
                    store: true,
                },
                object,
            );
        }
    }
    pub(super) fn weak_target_return(&mut self, from: ValueRef, to: ValueRef) {
        let mut origins: Vec<_> = self
            .facts
            .get(&from)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if self.weak_reference_origin(origin) != Some(false) {
                self.weak_target_return_origin(from, to, origin);
            }
        }
    }
    fn weak_target_return_origin(&mut self, from: ValueRef, to: ValueRef, origin: OriginId) {
        if !self.step() {
            return;
        }
        let mut targets = self
            .standard
            .weak_reads
            .get(&to)
            .cloned()
            .unwrap_or_default();
        targets.sort_by_key(|target| target_key(*target));
        for target in targets {
            if !self.step() {
                break;
            }
            let transfer = ValueTransfer {
                from: BindingSource::Expression(from),
                to,
                kind: TransferKind::ReturnToResult { position: 0 },
            };
            if self.observe_summary_transfer(target, transfer) {
                if self.output.transfers.len() >= self.limits.max_transfers {
                    self.limit();
                    return;
                }
                self.output.transfers.push(OriginTransfer {
                    from,
                    to,
                    cause: OriginTransferCause::Invocation {
                        target,
                        kind: transfer.kind,
                    },
                });
            }
            // This witness is conditional on successful weak retention; opaque
            // origins remain qualified rather than proven holdable. Do not
            // install an unconditional adjacency edge: its producer may later
            // acquire primitive origins that make construction abrupt. A weak
            // target remains possible here; GC liveness is not established.
            self.fact(to, origin);
        }
    }
    fn observe_summary_transfer(
        &mut self,
        target: InvocationTarget,
        transfer: ValueTransfer,
    ) -> bool {
        if self.limited {
            return false;
        }
        let key = (target_key(target), value_transfer_key(transfer));
        if self.standard.observations.contains(&key) {
            return false;
        }
        if self.output.invocation_transfers.len() >= self.limits.max_transfers {
            self.limit();
            return false;
        }
        self.standard.observations.insert(key);
        self.output
            .invocation_transfers
            .push(InvocationValueTransfer { target, transfer });
        true
    }
    fn summary_transfer(&mut self, target: InvocationTarget, transfer: ValueTransfer) {
        if !self.observe_summary_transfer(target, transfer) {
            return;
        }
        match transfer.from {
            BindingSource::Expression(from) => self.edge(
                from,
                transfer.to,
                OriginTransferCause::Invocation {
                    target,
                    kind: transfer.kind,
                },
            ),
            BindingSource::Implicit(_) => self.diagnostic(OriginDiagnostic::ImplicitValue {
                target,
                kind: transfer.kind,
            }),
        }
    }
    fn standard_fixed_callback(
        &mut self,
        target: InvocationTarget,
        role: FixedCallbackRole,
    ) -> bool {
        let Some(cfg) = self.icfg.get_cfg(target.call.caller) else {
            return true;
        };
        let Some(call) = cfg.operands.calls.get(target.call.site.0 as usize) else {
            return true;
        };
        if call.kind != InvocationKind::Call
            || !matches!(
                cfg.operands.language,
                OperandLanguage::JavaScript | OperandLanguage::TypeScript
            )
        {
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
            return true;
        }
        let result = ValueRef {
            function: target.call.caller,
            expression: call.result,
        };
        let callback = if let Some(actuals) = self.invocation.actuals.get(&target) {
            if actuals.constructed {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                return true;
            }
            actuals.arguments.get(1).map(|&(value, _)| value)
        } else {
            let arguments = call.arguments.slice(&cfg.operands.arguments).unwrap_or(&[]);
            if arguments
                .iter()
                .any(|argument| argument.kind != ArgumentKind::Positional)
            {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
                return true;
            }
            arguments.get(1).map(|argument| ValueRef {
                function: target.call.caller,
                expression: argument.value,
            })
        };
        // Native operands do not decode JSON text or simulate the parsed walk,
        // key set, input validity, or holder allocation. Keep those Unknown.
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(target.call));
        let Some(callback) = callback else {
            return true;
        };
        let invocation = FixedCallbackInvocation {
            call: target.call,
            result,
            role,
        };
        if self
            .standard
            .fixed_invocations
            .contains(&(callback, invocation))
        {
            return true;
        }
        if self.standard.fixed_invocations.len() >= self.limits.max_targets {
            self.limit();
            return true;
        }
        self.standard
            .fixed_invocations
            .insert((callback, invocation));
        self.standard
            .fixed_callbacks
            .entry(callback)
            .or_default()
            .push(invocation);
        let mut origins: Vec<_> = self
            .facts
            .get(&callback)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                break;
            }
            self.queue.push_back((callback, origin));
        }
        true
    }
    fn source_callback_operands(&mut self, target: InvocationTarget) -> Option<CallbackOperands> {
        if !self
            .icfg
            .call_graph()
            .id_to_index
            .contains_key(&target.callee)
        {
            return None;
        }
        self.load(target.callee);
        if self.limited {
            return None;
        }
        let cfg = self.icfg.get_cfg(target.callee)?;
        if !matches!(
            cfg.operands.language,
            OperandLanguage::JavaScript | OperandLanguage::TypeScript
        ) {
            self.diagnostic(OriginDiagnostic::Binding {
                target,
                diagnostic: BindingDiagnostic::LanguageBoundary,
            });
            return None;
        }
        if cfg.operands.formals.len() > self.limits.max_facts
            || cfg.operands.returns.len() > self.limits.max_transfers
        {
            self.limit();
            return None;
        }
        let formals = cfg.operands.formals.clone();
        let mut returns = Vec::new();
        for returned in &cfg.operands.returns {
            for &expression in returned.values.slice(&cfg.operands.inputs).unwrap_or(&[]) {
                if returns.len() >= self.limits.max_transfers {
                    self.limit();
                    return None;
                }
                returns.push(ValueRef {
                    function: target.callee,
                    expression,
                });
            }
        }
        let return_partial = cfg.operands.generator
            || cfg.operands.diagnostics.iter().any(|diagnostic| {
                matches!(
                    diagnostic.kind,
                    OperandDiagnosticKind::ReturnConvention
                        | OperandDiagnosticKind::MalformedSyntax
                        | OperandDiagnosticKind::DepthLimit
                )
            });
        Some(CallbackOperands {
            formals,
            returns,
            return_partial,
        })
    }
    fn fixed_callback_value(&mut self, value: ValueRef, binding: CallableValue) {
        let invocations = self
            .standard
            .fixed_callbacks
            .get(&value)
            .cloned()
            .unwrap_or_default();
        for invocation in invocations {
            if !self.step() {
                break;
            }
            let variants = match self.callback_bound_arguments(binding) {
                invocation_origins::CallbackBoundArguments::Unbound => {
                    vec![(None, None, Vec::new())]
                }
                invocation_origins::CallbackBoundArguments::Known(variants) => variants
                    .into_iter()
                    .map(|(index, bound)| (Some(index), bound.receiver, bound.prefix))
                    .collect(),
                invocation_origins::CallbackBoundArguments::Unknown => {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        invocation.call,
                    ));
                    continue;
                }
            };
            for (variant, receiver, prefix) in variants {
                if !self.step() {
                    break;
                }
                let target = InvocationTarget {
                    call: invocation.call,
                    callee: binding.callee,
                    receiver: receiver
                        .map(ReceiverSupply::BoundValue)
                        .unwrap_or(ReceiverSupply::None),
                };
                let key = (binding.origin, target, invocation.role, variant);
                if self.standard.fixed_bindings.contains(&key) {
                    continue;
                }
                if self.standard.fixed_bindings.len() >= self.limits.max_targets {
                    self.limit();
                    return;
                }
                let Some(operands) = self.source_callback_operands(target) else {
                    continue;
                };
                self.standard.fixed_bindings.insert(key);
                for formal in operands.formals {
                    if !self.step() {
                        break;
                    }
                    let to = ValueRef {
                        function: binding.callee,
                        expression: formal.value,
                    };
                    let (from, kind, default_possible) = match formal.kind {
                        FormalKind::Receiver => (
                            receiver.map(BindingSource::Expression).unwrap_or(
                                BindingSource::Implicit(if variant.is_some() {
                                    ImplicitValue::Undefined
                                } else {
                                    ImplicitValue::Unknown
                                }),
                            ),
                            TransferKind::ReceiverToFormal,
                            false,
                        ),
                        FormalKind::Positional(position) if (position as usize) < prefix.len() => {
                            let actual = prefix[position as usize];
                            let default_possible =
                                self.icfg.get_cfg(actual.function).is_none_or(|cfg| {
                                    !crate::call_bindings::definitely_defined(
                                        &cfg.operands,
                                        actual.expression,
                                        0,
                                    )
                                });
                            (
                                BindingSource::Expression(actual),
                                TransferKind::ActualToFormal,
                                default_possible,
                            )
                        }
                        FormalKind::Positional(position)
                            if (position as usize) - prefix.len() < 2 =>
                        {
                            (
                                BindingSource::Implicit(ImplicitValue::Unknown),
                                TransferKind::ImplicitToFormal,
                                (position as usize) - prefix.len() == 1,
                            )
                        }
                        FormalKind::Positional(_) => {
                            if let Some(expression) = formal.default_value {
                                (
                                    BindingSource::Expression(ValueRef {
                                        function: binding.callee,
                                        expression,
                                    }),
                                    TransferKind::DefaultToFormal {
                                        evaluation: DefaultEvaluation::Invocation,
                                        conditional: false,
                                    },
                                    false,
                                )
                            } else {
                                (
                                    BindingSource::Implicit(ImplicitValue::Undefined),
                                    TransferKind::ImplicitToFormal,
                                    false,
                                )
                            }
                        }
                        _ => {
                            self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                                target,
                                kind: TransferKind::PossibleSpreadToFormal,
                            });
                            continue;
                        }
                    };
                    self.summary_transfer(target, ValueTransfer { from, to, kind });
                    if default_possible && let Some(expression) = formal.default_value {
                        self.summary_transfer(
                            target,
                            ValueTransfer {
                                from: BindingSource::Expression(ValueRef {
                                    function: binding.callee,
                                    expression,
                                }),
                                to,
                                kind: TransferKind::DefaultToFormal {
                                    evaluation: DefaultEvaluation::Invocation,
                                    conditional: true,
                                },
                            },
                        );
                    }
                }
                if operands.return_partial {
                    self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                        target,
                        kind: TransferKind::ReturnToResult { position: 0 },
                    });
                    continue;
                }
                // A root reviver is called even for a primitive parsed result;
                // its ordinary return is JSON.parse's actual result. Unknown
                // walk/key roles above qualify this possible-root projection.
                for returned in operands.returns {
                    if !self.step() {
                        break;
                    }
                    self.summary_transfer(
                        target,
                        ValueTransfer {
                            from: BindingSource::Expression(returned),
                            to: invocation.result,
                            kind: TransferKind::ReturnToResult { position: 0 },
                        },
                    );
                }
            }
        }
    }
    pub(super) fn standard_callback_value(&mut self, value: ValueRef, binding: CallableValue) {
        self.collection_callback_value(value, binding);
        self.promise_rejection_constructor(value, binding);
        self.rejection_callback_value(value, binding);
        self.supplied_constructor_value(value, binding);
        self.supplied_callback_value(value, binding);
        self.receiver_delegate_value(value, binding);
        self.array_factory_value(value, binding);
        self.fixed_callback_value(value, binding);

        let invocations = self
            .standard
            .callbacks_by_value
            .get(&value)
            .cloned()
            .unwrap_or_default();
        for invocation in invocations {
            if !self.step() {
                break;
            }
            let callback_this = match binding.receiver {
                ReceiverSupply::BoundValue(value) => Some(value),
                ReceiverSupply::None => invocation.this_arg,
                _ => {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                        invocation.call,
                    ));
                    continue;
                }
            };
            let target = InvocationTarget {
                call: invocation.call,
                callee: binding.callee,
                receiver: callback_this
                    .map(ReceiverSupply::BoundValue)
                    .unwrap_or(ReceiverSupply::None),
            };
            if self.standard.callbacks.contains(&target) {
                continue;
            }
            if self.standard.callbacks.len() >= self.limits.max_targets {
                self.limit();
                break;
            }
            self.standard.callbacks.insert(target);
            if !self
                .icfg
                .call_graph()
                .id_to_index
                .contains_key(&binding.callee)
            {
                continue;
            }
            self.accept_array_callback(invocation);
            let Some(CallbackOperands {
                formals,
                returns,
                return_partial,
            }) = self.source_callback_operands(target)
            else {
                continue;
            };
            if matches!(
                invocation.result_kind,
                ArrayResult::Reduce | ArrayResult::ReduceRight
            ) {
                let mut reduction = ReductionBinding {
                    invocation,
                    target,
                    accumulator: None,
                    element: None,
                    returns: if return_partial { Vec::new() } else { returns },
                };
                for formal in formals {
                    if !self.step() {
                        break;
                    }
                    let to = ValueRef {
                        function: binding.callee,
                        expression: formal.value,
                    };
                    if formal.default_value.is_some() {
                        self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                            target,
                            kind: TransferKind::ActualToFormal,
                        });
                    }
                    let from = match formal.kind {
                        FormalKind::Positional(0) => {
                            reduction.accumulator = Some(to);
                            continue;
                        }
                        FormalKind::Positional(1) => {
                            reduction.element = Some(to);
                            continue;
                        }
                        FormalKind::Positional(2) => {
                            BindingSource::Implicit(ImplicitValue::Unknown)
                        }
                        FormalKind::Positional(3) => BindingSource::Expression(invocation.receiver),
                        FormalKind::Receiver => callback_this
                            .map(BindingSource::Expression)
                            .unwrap_or(BindingSource::Implicit(ImplicitValue::Undefined)),
                        FormalKind::Positional(_) => {
                            BindingSource::Implicit(ImplicitValue::Undefined)
                        }
                        _ => {
                            self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                                target,
                                kind: TransferKind::PossibleSpreadToFormal,
                            });
                            continue;
                        }
                    };
                    let kind = if formal.kind == FormalKind::Receiver {
                        TransferKind::ReceiverToFormal
                    } else if matches!(from, BindingSource::Expression(_)) {
                        TransferKind::ActualToFormal
                    } else {
                        TransferKind::ImplicitToFormal
                    };
                    self.summary_transfer(target, ValueTransfer { from, to, kind });
                }
                if return_partial {
                    self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                        target,
                        kind: TransferKind::ReturnToResult { position: 0 },
                    });
                }
                self.standard
                    .reductions
                    .entry(invocation.receiver)
                    .or_default()
                    .push(reduction.clone());
                let mut origins: Vec<_> = self
                    .facts
                    .get(&invocation.receiver)
                    .into_iter()
                    .flatten()
                    .copied()
                    .collect();
                origins.sort_by_key(|origin| origin.0);
                for origin in origins {
                    self.reduction_receiver(origin, &reduction);
                }
                continue;
            }
            for formal in formals {
                if !self.step() {
                    break;
                }
                let to = ValueRef {
                    function: binding.callee,
                    expression: formal.value,
                };
                let (from, kind) = match formal.kind {
                    FormalKind::Receiver => (
                        callback_this
                            .map(BindingSource::Expression)
                            .unwrap_or(BindingSource::Implicit(ImplicitValue::Undefined)),
                        TransferKind::ReceiverToFormal,
                    ),
                    FormalKind::Positional(position)
                        if position == 0
                            || (position == 1
                                && matches!(
                                    invocation.result_kind,
                                    ArrayResult::Sort | ArrayResult::Sorted
                                )) =>
                    {
                        self.array_element_formal(invocation.receiver, to, target);
                        if formal.default_value.is_some() {
                            self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                                target,
                                kind: TransferKind::ActualToFormal,
                            });
                        }
                        continue;
                    }
                    FormalKind::Positional(1)
                        if !matches!(
                            invocation.result_kind,
                            ArrayResult::Sort | ArrayResult::Sorted
                        ) =>
                    {
                        (
                            BindingSource::Implicit(ImplicitValue::Unknown),
                            TransferKind::ImplicitToFormal,
                        )
                    }
                    FormalKind::Positional(2)
                        if !matches!(
                            invocation.result_kind,
                            ArrayResult::Sort
                                | ArrayResult::Sorted
                                | ArrayResult::FromElements
                                | ArrayResult::Grouping
                        ) =>
                    {
                        (
                            BindingSource::Expression(invocation.receiver),
                            TransferKind::ActualToFormal,
                        )
                    }
                    FormalKind::Positional(_) => {
                        if let Some(expression) = formal.default_value {
                            (
                                BindingSource::Expression(ValueRef {
                                    function: binding.callee,
                                    expression,
                                }),
                                TransferKind::DefaultToFormal {
                                    evaluation: DefaultEvaluation::Invocation,
                                    conditional: false,
                                },
                            )
                        } else {
                            (
                                BindingSource::Implicit(ImplicitValue::Undefined),
                                TransferKind::ImplicitToFormal,
                            )
                        }
                    }
                    _ => {
                        self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                            target,
                            kind: TransferKind::PossibleSpreadToFormal,
                        });
                        continue;
                    }
                };
                self.summary_transfer(target, ValueTransfer { from, to, kind });
            }
            if !matches!(
                invocation.result_kind,
                ArrayResult::MappedElements
                    | ArrayResult::FlatMappedElements
                    | ArrayResult::FromElements
            ) {
                continue;
            }
            if return_partial {
                self.diagnostic(OriginDiagnostic::UnsupportedTransfer {
                    target,
                    kind: TransferKind::ReturnToResult { position: 0 },
                });
                continue;
            }
            for returned in returns {
                if invocation.result_kind == ArrayResult::FlatMappedElements {
                    self.flatten_array_value(
                        returned,
                        ElementCopy {
                            result: invocation.result,
                            call: invocation.call,
                            mode: ElementCopyMode::FlattenOne,
                        },
                    );
                } else {
                    self.memory_access(invocation.result, MemoryMember::Element, returned, true);
                }
            }
        }
    }
    fn reduction_receiver(&mut self, origin: OriginId, binding: &ReductionBinding) {
        if !self.step()
            || self
                .standard
                .reduction_evidence
                .contains(&(origin, binding.target))
        {
            return;
        }
        if self.standard.reduction_evidence.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .reduction_evidence
            .insert((origin, binding.target));
        let invocation = binding.invocation;
        let source = self.ordinary_origin_value(origin);
        // A literal carried through an alias supplies its original syntax,
        // not current length or indexed contents after intervening effects.
        // Only a receiver evaluated as this literal retains the initial shape
        // at entry to the intrinsic; aggregate aliases use qualified may-flow.
        let elements = source
            .filter(|&source| source == invocation.receiver)
            .and_then(|source| self.array_actuals(source));
        let Some(mut elements) = elements else {
            // Merged unknown collections expose possible members, not cardinality
            // or first/last slots. Retain may-flow and qualify this approximation.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                invocation.call,
            ));
            if let Some(acc) = binding.accumulator {
                if let Some(initial) = invocation.initial {
                    self.summary_transfer(
                        binding.target,
                        ValueTransfer {
                            from: BindingSource::Expression(initial),
                            to: acc,
                            kind: TransferKind::ActualToFormal,
                        },
                    );
                } else {
                    self.memory_access(invocation.receiver, MemoryMember::Element, acc, false);
                }
            }
            if let Some(element) = binding.element {
                self.array_element_formal(invocation.receiver, element, binding.target);
            }
            if let Some(initial) = invocation.initial {
                self.edge(
                    initial,
                    invocation.result,
                    OriginTransferCause::Invocation {
                        target: InvocationTarget {
                            call: invocation.call,
                            callee: invocation.api,
                            receiver: ReceiverSupply::None,
                        },
                        kind: TransferKind::ReturnToResult { position: 0 },
                    },
                );
            } else {
                self.memory_access(
                    invocation.receiver,
                    MemoryMember::Element,
                    invocation.result,
                    false,
                );
            }
            self.reduction_returns(binding);
            return;
        };
        if invocation.result_kind == ArrayResult::ReduceRight {
            elements.reverse();
        }
        let initial = invocation.initial.or_else(|| {
            if elements.is_empty() {
                None
            } else {
                Some(elements.remove(0))
            }
        });
        if elements.is_empty() {
            if let Some(initial) = initial {
                self.edge(
                    initial,
                    invocation.result,
                    OriginTransferCause::Invocation {
                        target: InvocationTarget {
                            call: invocation.call,
                            callee: invocation.api,
                            receiver: ReceiverSupply::None,
                        },
                        kind: TransferKind::ReturnToResult { position: 0 },
                    },
                );
            } else {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                    invocation.call,
                ));
            }
            return;
        }
        if let (Some(from), Some(to)) = (initial, binding.accumulator) {
            self.summary_transfer(
                binding.target,
                ValueTransfer {
                    from: BindingSource::Expression(from),
                    to,
                    kind: TransferKind::ActualToFormal,
                },
            );
        }
        if let Some(to) = binding.element {
            // Entry cardinality does not prove later element contents: a reducer
            // may write to its source. Reuse the merged store/read subscription.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                invocation.call,
            ));
            self.array_element_formal(invocation.receiver, to, binding.target);
            for from in elements {
                if !self.step() {
                    break;
                }
                self.summary_transfer(
                    binding.target,
                    ValueTransfer {
                        from: BindingSource::Expression(from),
                        to,
                        kind: TransferKind::ActualToFormal,
                    },
                );
            }
        }
        self.reduction_returns(binding);
    }
    fn reduction_returns(&mut self, binding: &ReductionBinding) {
        for &returned in &binding.returns {
            if !self.step() {
                break;
            }
            self.summary_transfer(
                binding.target,
                ValueTransfer {
                    from: BindingSource::Expression(returned),
                    to: binding.invocation.result,
                    kind: TransferKind::ReturnToResult { position: 0 },
                },
            );
            if let Some(to) = binding.accumulator {
                self.summary_transfer(
                    binding.target,
                    ValueTransfer {
                        from: BindingSource::Expression(returned),
                        to,
                        kind: TransferKind::ActualToFormal,
                    },
                );
            }
        }
    }
    fn array_element_formal(
        &mut self,
        receiver: ValueRef,
        formal: ValueRef,
        target: InvocationTarget,
    ) {
        if !self.step()
            || self
                .standard
                .element_formals
                .contains(&(receiver, formal, target))
        {
            return;
        }
        if self.standard.element_formals.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .element_formals
            .insert((receiver, formal, target));
        self.standard
            .element_receivers
            .entry(receiver)
            .or_default()
            .push((formal, target));
        let mut origins: Vec<_> = self
            .facts
            .get(&receiver)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            self.array_element_receiver(origin, formal, target);
        }
        self.memory_access(receiver, MemoryMember::Element, formal, false);
    }
    fn array_element_receiver(
        &mut self,
        origin: OriginId,
        formal: ValueRef,
        target: InvocationTarget,
    ) {
        if !self.step() {
            return;
        }
        let key = (origin, formal, target);
        if self.standard.element_evidence.contains(&key) {
            return;
        }
        if self.standard.element_evidence.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.element_evidence.insert(key);
        self.standard
            .elements
            .entry((origin, formal))
            .or_default()
            .push(target);
    }
    pub(super) fn standard_fact(&mut self, value: ValueRef, origin: OriginId) {
        for input in self
            .standard
            .collection_inputs
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.collection_input_origin(input, origin);
        }
        for input in self
            .standard
            .collection_entries
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.collection_entry_origin(input, origin);
        }
        for invocation in self
            .standard
            .collection_receivers
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.collection_receiver_origin(invocation, origin);
        }
        for reaction in self
            .standard
            .rejection_receivers
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.bind_rejection_receiver(origin, reaction);
        }

        for transfer in self
            .standard
            .string_inputs
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.string_input_origin(transfer, origin);
        }

        for invocation in self
            .standard
            .delegate_receivers
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.bind_receiver_delegate(origin, invocation);
        }
        if self.derived_array_origin(origin) {
            for invocation in self
                .standard
                .factories
                .get(&value)
                .cloned()
                .unwrap_or_default()
            {
                if !self.step() {
                    break;
                }
                // An array is an Object but never a constructor. Use the same
                // fallback storage as native literal nonconstructor receivers.
                self.install_array_factory_storage(invocation);
            }
        }
        for (invocation, binding) in self
            .standard
            .factory_sources
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                break;
            }
            self.array_factory_binding(invocation, binding);
        }
        for construction in self
            .standard
            .weak_constructors
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            self.weak_constructor_origin(value, origin, construction);
        }
        for copy in self
            .standard
            .single_array_arguments
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            self.single_array_argument_origin(value, origin, copy);
        }
        for copy in self
            .standard
            .flatten_values
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            self.flatten_array_origin(value, origin, copy);
        }
        for reduction in self
            .standard
            .reductions
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            self.reduction_receiver(origin, &reduction);
        }
        for result in self
            .standard
            .element_copies
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            self.bind_array_element_copy(origin, result);
        }
        for (formal, target) in self
            .standard
            .element_receivers
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            self.array_element_receiver(origin, formal, target);
        }
    }
    fn standard_array_factory(&mut self, invocation: Arc<ArrayFactoryInvocation>) -> bool {
        if let Some(known) = self.standard.factory_invocations.get(&invocation).cloned() {
            return self.replay_array_factory(known);
        }
        if self.standard.factory_invocations.len() >= self.limits.max_targets
            || self
                .standard
                .factory_arguments
                .saturating_add(invocation.args.len() + 1)
                >= self.limits.max_facts
        {
            self.limit();
            return true;
        }
        self.standard.factory_arguments += invocation.args.len() + 1;
        self.standard
            .factory_invocations
            .insert(Arc::clone(&invocation));
        if let Some(receiver) = invocation.receiver {
            self.standard
                .factories
                .entry(receiver)
                .or_default()
                .push(Arc::clone(&invocation));
        }
        self.replay_array_factory(invocation)
    }
    fn install_array_factory_storage(&mut self, invocation: Arc<ArrayFactoryInvocation>) {
        if self.standard.factory_storage.contains(&invocation) {
            return;
        }
        if self.standard.factory_storage.len() >= self.limits.max_targets {
            self.limit();
            return;
        }
        self.standard
            .factory_storage
            .insert(Arc::clone(&invocation));
        self.standard_array_policy(
            invocation.target,
            invocation.result_kind,
            invocation.result,
            invocation.receiver,
            &invocation.args,
        );
    }
    fn replay_array_factory(&mut self, invocation: Arc<ArrayFactoryInvocation>) -> bool {
        let Some(receiver) = invocation.receiver else {
            self.install_array_factory_storage(invocation);
            return true;
        };
        let known_nonconstructor = self
            .icfg
            .get_cfg(receiver.function)
            .and_then(|cfg| cfg.operands.expressions.get(receiver.expression.0 as usize))
            .is_some_and(|expression| {
                matches!(
                    expression.kind,
                    ExpressionKind::Literal | ExpressionKind::Collection
                )
            });
        if known_nonconstructor {
            self.install_array_factory_storage(invocation);
            return true;
        }
        let mut origins: Vec<_> = self
            .facts
            .get(&receiver)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            if !self.step() {
                break;
            }
            // Resolve through the existing callable-origin notification, rather
            // than a second receiver-to-function selector in this summary.
            self.queue.push_back((receiver, origin));
        }
        self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
            invocation.target.call,
        ));
        true
    }
    fn array_factory_value(&mut self, value: ValueRef, binding: CallableValue) {
        for invocation in self
            .standard
            .factories
            .get(&value)
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                break;
            }
            self.array_factory_binding(invocation, binding);
        }
    }
    fn array_factory_binding(
        &mut self,
        invocation: Arc<ArrayFactoryInvocation>,
        binding: CallableValue,
    ) {
        if let Some(api) = self.icfg.call_graph().standard_callable(binding.callee) {
            if array_result(api) == Some(ArrayResult::ConstructedElements)
                || !rgctl_plugin_helpers::ecmascript_builtin_calls::intrinsic_constructible(api)
            {
                self.install_array_factory_storage(invocation);
            } else {
                // Intrinsic capability is canonical catalog knowledge, not a
                // missing source CFG interpreted as source_constructible=None.
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                    invocation.target.call,
                ));
            }
            return;
        }
        self.load(binding.callee);
        let capability = self
            .icfg
            .get_cfg(binding.callee)
            .and_then(|cfg| cfg.operands.source_constructible);
        match capability {
            Some(false) => self.install_array_factory_storage(invocation),
            Some(true) if invocation.result_kind == ArrayResult::FromElements => {
                // Array brand permits a possible iterable path, not proof of
                // iteration, arraylike length or normal completion. Do not
                // invent the generated length argument of the arraylike path.
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                    invocation.target.call,
                ));
                if let Some(&source) = invocation.args.first() {
                    let key = (Arc::clone(&invocation), binding);
                    if !self.standard.factory_source_bindings.contains(&key) {
                        if self.standard.factory_source_bindings.len() >= self.limits.max_transfers
                        {
                            self.limit();
                            return;
                        }
                        self.standard.factory_source_bindings.insert(key);
                        self.standard
                            .factory_sources
                            .entry(source)
                            .or_default()
                            .push((Arc::clone(&invocation), binding));
                    }
                }
                let input_array = invocation.args.first().is_some_and(|source| {
                    self.native_array_value(*source)
                        || self.facts.get(source).is_some_and(|origins| {
                            origins.iter().any(|origin| self.array_origin(*origin))
                        })
                });
                if input_array
                    && self.construct_array_factory(
                        invocation.target.call,
                        binding,
                        invocation.result,
                    )
                {
                    self.install_array_factory_storage(invocation);
                }
            }
            Some(true) | None => {
                // Array.of always needs an unsupported generated length.
                // Unavailable source capability never establishes construction.
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(
                    invocation.target.call,
                ));
            }
        }
    }
    fn single_array_argument(&mut self, value: ValueRef, copy: ElementCopy) {
        if !self.step() || self.standard.single_array_bindings.contains(&(value, copy)) {
            return;
        }
        if self.standard.single_array_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.single_array_bindings.insert((value, copy));
        self.standard
            .single_array_arguments
            .entry(value)
            .or_default()
            .push(copy);
        let mut origins: Vec<_> = self
            .facts
            .get(&value)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            self.single_array_argument_origin(value, origin, copy);
        }
    }
    fn single_array_argument_origin(
        &mut self,
        value: ValueRef,
        origin: OriginId,
        copy: ElementCopy,
    ) {
        if !self.step()
            || self
                .standard
                .single_array_evidence
                .contains(&(origin, value, copy))
        {
            return;
        }
        if self.standard.single_array_evidence.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .single_array_evidence
            .insert((origin, value, copy));
        if self.function_value_origin(origin) {
            if self
                .facts
                .get(&value)
                .is_some_and(|origins| origins.len() > 1)
            {
                self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(copy.call));
            }
            self.memory_access(copy.result, MemoryMember::Element, value, true);
        } else {
            // A single Number argument is length, not an element. No typed
            // Number value model is available here to resolve other cases.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(copy.call));
        }
    }
    fn subscribe_array_copy(&mut self, receiver: ValueRef, copy: ElementCopy) {
        if !self.step() {
            return;
        }
        self.standard
            .element_copies
            .entry(receiver)
            .or_default()
            .push(copy);
        let mut origins: Vec<_> = self
            .facts
            .get(&receiver)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            self.bind_array_element_copy(origin, copy);
        }
    }
    fn flatten_array_value(&mut self, value: ValueRef, copy: ElementCopy) {
        if !self.step() || self.standard.flatten_bindings.contains(&(value, copy)) {
            return;
        }
        if self.standard.flatten_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.flatten_bindings.insert((value, copy));
        self.standard
            .flatten_values
            .entry(value)
            .or_default()
            .push(copy);
        let mut origins: Vec<_> = self
            .facts
            .get(&value)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        origins.sort_by_key(|origin| origin.0);
        for origin in origins {
            self.flatten_array_origin(value, origin, copy);
        }
    }
    fn flatten_array_origin(&mut self, value: ValueRef, origin: OriginId, copy: ElementCopy) {
        if !self.step()
            || self
                .standard
                .flatten_evidence
                .contains(&(origin, value, copy))
        {
            return;
        }
        if self.standard.flatten_evidence.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard.flatten_evidence.insert((origin, value, copy));
        let source = self.ordinary_origin_value(origin);
        let array = self.array_origin(origin);
        let non_array = self.function_value_origin(origin)
            || source.is_some_and(|source| {
                self.icfg
                    .get_cfg(source.function)
                    .and_then(|cfg| cfg.operands.expressions.get(source.expression.0 as usize))
                    .is_some_and(|expression| expression.kind == ExpressionKind::Literal)
            });
        if (!array && !non_array)
            || self
                .facts
                .get(&value)
                .is_some_and(|origins| origins.len() > 1)
        {
            // The heap stores source ValueRefs, whose possible origins may be
            // mixed. Unknown IsArray and mixed routing remain qualified.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(copy.call));
        }
        if !non_array {
            self.bind_array_element_copy(
                origin,
                ElementCopy {
                    mode: ElementCopyMode::Direct,
                    ..copy
                },
            );
        }
        if !array {
            self.memory_access(copy.result, MemoryMember::Element, value, true);
        }
    }
    fn bind_array_element_copy(&mut self, object: OriginId, result: ElementCopy) {
        if !self.step() || self.standard.copy_bindings.contains(&(object, result)) {
            return;
        }
        if self.standard.copy_bindings.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        if matches!(result.mode, ElementCopyMode::Field(_)) {
            match self.weak_reference_origin(object) {
                Some(false) => return,
                Some(true) => {}
                None => {
                    self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(result.call))
                }
            }
        }
        if result.mode == ElementCopyMode::FlattenOne && !self.array_origin(object) {
            // flat accepts array-like receivers. Missing array/property-source
            // evidence qualifies the summary but never rejects their may-flow.
            self.diagnostic(OriginDiagnostic::UnsupportedCallableArguments(result.call));
        }
        self.standard.copy_bindings.insert((object, result));
        self.standard
            .copies_by_origin
            .entry(object)
            .or_default()
            .push(result);
        let mut writes: Vec<_> = self
            .field_stores
            .get(&(
                object,
                match result.mode {
                    ElementCopyMode::Field(member) => MemoryMember::Field(member),
                    ElementCopyMode::Members { source, .. } => source,
                    _ => MemoryMember::Element,
                },
            ))
            .into_iter()
            .flatten()
            .copied()
            .collect();
        writes.sort_by_key(|v| (v.function, v.expression.0));
        for write in writes {
            self.queue_array_element_copy(object, result, write);
        }
    }
    fn queue_array_element_copy(
        &mut self,
        object: OriginId,
        result: ElementCopy,
        source: ValueRef,
    ) {
        if !self.step()
            || self
                .standard
                .copied_members
                .contains(&(object, result, source))
        {
            return;
        }
        if self.standard.copied_members.len() >= self.limits.max_transfers {
            self.limit();
            return;
        }
        self.standard
            .copied_members
            .insert((object, result, source));
        self.standard.pending_copies.push_back((result, source));
    }
    pub(super) fn standard_member_stored(
        &mut self,
        object: OriginId,
        member: MemoryMember,
        source: ValueRef,
    ) {
        for binding in self
            .standard
            .collection_formals
            .get(&(object, member))
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.bind_summary_actual(
                binding.target,
                &binding.formal,
                CallbackActual::Value(source),
                TransferKind::ActualToFormal,
            );
        }
        if member == MemoryMember::Rejected {
            for reaction in self
                .standard
                .rejection_objects
                .get(&object)
                .cloned()
                .unwrap_or_default()
            {
                if !self.step() {
                    return;
                }
                self.subscribe_rejection_callback(RejectionCallback {
                    reaction,
                    reason: CallbackActual::Value(source),
                });
            }
        }
        for invocation in self
            .standard
            .delegate_objects
            .get(&(object, member))
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            self.subscribe_receiver_delegate(source, invocation);
        }
        let mut results = self
            .standard
            .copies_by_origin
            .get(&object)
            .cloned()
            .unwrap_or_default();
        results.sort_by_key(|copy| copy.key());
        for result in results {
            let source_member = match result.mode {
                ElementCopyMode::Field(field) => MemoryMember::Field(field),
                ElementCopyMode::Members { source, .. } => source,
                _ => MemoryMember::Element,
            };
            if source_member != member {
                continue;
            }
            self.queue_array_element_copy(object, result, source);
        }
    }
    pub(super) fn drain_array_element_copies(&mut self) {
        while let Some((result, source)) = self.standard.pending_copies.pop_front() {
            if !self.step() {
                break;
            }
            // Stores may enqueue later copies, but never recursively drain them.
            match result.mode {
                ElementCopyMode::Direct => {
                    self.memory_access(result.result, MemoryMember::Element, source, true)
                }
                ElementCopyMode::Derived(origin) => self.bind_field(
                    FieldAccess {
                        member: MemoryMember::Element,
                        value: source,
                        store: true,
                    },
                    OriginId(origin),
                ),
                ElementCopyMode::Members { target, object, .. } => self.bind_field(
                    FieldAccess {
                        member: target,
                        value: source,
                        store: true,
                    },
                    OriginId(object),
                ),
                ElementCopyMode::FlattenOne => self.flatten_array_value(source, result),
                ElementCopyMode::Field(member) => {
                    self.memory_access(result.result, MemoryMember::Field(member), source, true)
                }
            }
        }
    }
    pub(super) fn observe_array_element(&mut self, from: ValueRef, to: ValueRef, object: OriginId) {
        for target in self
            .standard
            .elements
            .get(&(object, to))
            .cloned()
            .unwrap_or_default()
        {
            if !self.step() {
                return;
            }
            let transfer = ValueTransfer {
                from: BindingSource::Expression(from),
                to,
                kind: TransferKind::ActualToFormal,
            };
            let key = (target_key(target), value_transfer_key(transfer));
            if self.standard.observations.contains(&key) {
                continue;
            }
            if self.output.invocation_transfers.len() >= self.limits.max_transfers {
                self.limit();
                return;
            }
            self.standard.observations.insert(key);
            self.output
                .invocation_transfers
                .push(InvocationValueTransfer { target, transfer });
        }
    }
}
