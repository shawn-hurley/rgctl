//! Procedural witnesses use actual extraction-selected targets and native CFGs.
//! Expected callee IDs are never supplied to the resolver or origin solver.
//! Current receiver conventions below are native syntax evidence only; these
//! helpers do not certify bind/call/apply/arrow or strict/sloppy receiver flow.
use super::support::Graph;
use rgctl_analysis::{
    call_bindings::{CallRef, InvocationTarget, ReceiverSupply, ValueRef},
    cfg_builder::{ParsedSourceFile, seek_function_node},
    environment::{
        EnvironmentFacts, EnvironmentLimits, EnvironmentModule, EnvironmentProcedure,
        link_environment_modules,
    },
    interprocedural_cfg::InterproceduralCFG,
    operands::{CallSiteId, ExpressionId, InvocationKind},
    value_origins::{OriginAnalysis, OriginInputs, OriginLimits, OriginSeed},
};
use rgctl_graph::{
    backend::MemoryBackend,
    schema::{EdgeType, NodeType},
};
use std::collections::{BTreeSet, HashMap};

fn invocation_census(
    parsed: &ParsedSourceFile,
    range: (usize, usize),
    kinds: &[&str],
) -> (BTreeSet<(u32, u32)>, bool) {
    let root = parsed
        .tree()
        .root_node()
        .named_descendant_for_byte_range(range.0, range.1)
        .expect("exact source context");
    assert_eq!(
        (root.start_byte(), root.end_byte()),
        range,
        "census source context bounds"
    );
    let mut sites = BTreeSet::new();
    let mut partial = false;
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if kinds.contains(&node.kind()) {
            if node.kind() == "method_definition"
                && let Some(name) = node
                    .child_by_field_name("name")
                    .filter(|n| n.kind() == "computed_property_name")
            {
                pending.push(name);
            }
            continue;
        }
        if matches!(
            node.kind(),
            "class_declaration"
                | "class"
                | "class_expression"
                | "abstract_class_declaration"
                | "enum_declaration"
                | "internal_module"
        ) {
            partial = true;
            continue;
        }
        if matches!(node.kind(), "call_expression" | "new_expression") {
            sites.insert((node.start_byte() as u32, node.end_byte() as u32));
        }
        let mut cursor = node.walk();
        pending.extend(node.named_children(&mut cursor));
    }
    (sites, partial)
}

pub struct Native {
    pub graph: Graph,
    pub icfg: InterproceduralCFG,
    pub targets: Vec<InvocationTarget>,
    pub environment: EnvironmentFacts,
    pub pdgs: HashMap<uuid::Uuid, rgctl_analysis::pdg::ProgramDependenceGraph>,
    non_callable_producers: BTreeSet<(uuid::Uuid, u32)>,
    owned_written_calls: HashMap<uuid::Uuid, BTreeSet<(u32, u32)>>,
    unsupported_call_ownership: BTreeSet<uuid::Uuid>,
}
impl Native {
    pub fn build(ext: &str, source: &str) -> Self {
        Self::from_graph(Graph::build(&[(&format!("case.{ext}"), source)]))
    }
    pub fn from_graph(graph: Graph) -> Self {
        let mut function_cfgs = HashMap::new();
        let mut owners = HashMap::new();
        let mut parsed_files = Vec::new();
        let mut owned_written_calls = HashMap::new();
        let mut unsupported_call_ownership = BTreeSet::new();
        for (file, source) in &graph.sources {
            let language = if file.ends_with(".ts") || file.ends_with(".tsx") {
                "typescript"
            } else {
                "javascript"
            };
            let plugin = Graph::registry()
                .get_plugin_for_file(&graph.root.join(file))
                .unwrap();
            let semantics = plugin
                .semantics()
                .expect("the same adapter used by extraction");
            let parsed =
                ParsedSourceFile::parse_with_semantics(language, source.as_bytes(), semantics)
                    .unwrap();
            let path = graph.root.join(file);
            let path = path.to_str().unwrap();
            let module = graph
                .nodes
                .iter()
                .find(|n| n.node_type == NodeType::File && n.file_path.as_deref() == Some(path))
                .expect("source file identity")
                .id;
            let (module_sites, module_partial) = invocation_census(
                &parsed,
                (
                    parsed.tree().root_node().start_byte(),
                    parsed.tree().root_node().end_byte(),
                ),
                rgctl_analysis::language_profile::function_kinds_for(language).unwrap(),
            );
            owned_written_calls.insert(module, module_sites);
            if module_partial {
                unsupported_call_ownership.insert(module);
            }
            function_cfgs.insert(
                module,
                parsed
                    .build_module_cfg(language, source.as_bytes())
                    .unwrap(),
            );
            owners.insert(module, file.clone());
            for node in graph.nodes.iter().filter(|n| {
                n.node_type == NodeType::Function && n.file_path.as_deref() == Some(path)
            }) {
                let (Some(start), Some(end)) = (node.start_byte, node.end_byte) else {
                    continue;
                };
                let function =
                    seek_function_node(parsed.tree(), language, start as usize, end as usize)
                        .unwrap();
                // A declaration without a body must not become a fabricated CFG.
                if function.is_none_or(|n| n.child_by_field_name("body").is_none()) {
                    continue;
                }
                let kinds = rgctl_analysis::language_profile::function_kinds_for(language).unwrap();
                let function = function.unwrap();
                let mut sites = BTreeSet::new();
                let mut unsupported = false;
                for node in [
                    function.child_by_field_name("parameters"),
                    function.child_by_field_name("body"),
                ]
                .into_iter()
                .flatten()
                {
                    let (written, partial) =
                        invocation_census(&parsed, (node.start_byte(), node.end_byte()), kinds);
                    sites.extend(written);
                    unsupported |= partial;
                }
                owned_written_calls.insert(node.id, sites);
                if unsupported {
                    unsupported_call_ownership.insert(node.id);
                }
                let cfg = parsed
                    .build_cfg_for_byte_range(
                        language,
                        source.as_bytes(),
                        node.name.as_str(),
                        start as usize,
                        end as usize,
                    )
                    .unwrap();
                function_cfgs.insert(node.id, cfg);
                owners.insert(node.id, file.clone());
            }
            parsed_files.push((file.clone(), language, module, parsed));
        }
        let mut non_callable_producers = BTreeSet::new();
        for (file, _, _, parsed) in &parsed_files {
            for (&owner, cfg) in function_cfgs
                .iter()
                .filter(|(id, _)| owners.get(id) == Some(file))
            {
                for (i, expression) in cfg.operands.expressions.iter().enumerate() {
                    if let Some(span) = expression.span
                        && let Some(node) = parsed
                            .tree()
                            .root_node()
                            .named_descendant_for_byte_range(span.start as usize, span.end as usize)
                        && node.start_byte() == span.start as usize
                        && node.end_byte() == span.end as usize
                        && matches!(
                            node.kind(),
                            "number"
                                | "string"
                                | "true"
                                | "false"
                                | "null"
                                | "regex"
                                | "array"
                                | "object"
                        )
                    {
                        non_callable_producers.insert((owner, i as u32));
                    }
                }
            }
        }
        let mut modules = Vec::new();
        for (file, language, module, parsed) in &parsed_files {
            let procedures: Vec<_> = function_cfgs
                .iter()
                .filter(|(id, _)| owners.get(id) == Some(file))
                .map(|(&id, cfg)| EnvironmentProcedure {
                    id,
                    operands: &cfg.operands,
                })
                .collect();
            let facts = parsed
                .environment_facts(
                    language,
                    graph.source(file).as_bytes(),
                    *module,
                    &procedures,
                    EnvironmentLimits::default(),
                )
                .unwrap();
            modules.push(EnvironmentModule {
                path: file.clone(),
                language: language.to_string(),
                facts,
            });
        }
        let environment = link_environment_modules(modules, 1_000_000);
        let mut pdgs = HashMap::new();
        for (&function, cfg) in &function_cfgs {
            pdgs.insert(
                function,
                rgctl_analysis::pdg::ProgramDependenceGraph::build(
                    cfg,
                    graph.source(&owners[&function]).as_bytes(),
                )
                .unwrap(),
            );
        }

        let mut targets = Vec::new();
        for (&caller, cfg) in &function_cfgs {
            for (i, call) in cfg.operands.calls.iter().enumerate() {
                let file = &owners[&caller];
                let selected =
                    graph.at_site(file, call.span.start as usize, call.span.end as usize);
                for edge in selected
                    .edges
                    .iter()
                    .filter(|e| e.from == caller && e.edge_type == EdgeType::Calls)
                {
                    let receiver = if call.kind == InvocationKind::Construction {
                        ReceiverSupply::Constructed
                    } else if call.receiver.is_some() {
                        ReceiverSupply::Member
                    } else {
                        ReceiverSupply::None
                    };
                    targets.push(InvocationTarget {
                        call: CallRef {
                            caller,
                            site: CallSiteId(i as u32),
                        },
                        callee: edge.to,
                        receiver,
                    });
                }
            }
        }
        targets.sort_by_key(|t| (t.call.caller, t.call.site.0, t.callee));
        targets.dedup();
        let mut backend = MemoryBackend::new();
        backend.insert_nodes_batch(graph.nodes.clone()).unwrap();
        backend.insert_edges_batch(graph.edges.clone()).unwrap();
        let icfg = InterproceduralCFG::from_cfg_archive(&backend, function_cfgs).unwrap();
        Self {
            graph,
            icfg,
            targets,
            environment,
            pdgs,
            non_callable_producers,
            owned_written_calls,
            unsupported_call_ownership,
        }
    }
    pub fn function(&self, file: &str, marker: &str) -> uuid::Uuid {
        self.graph.declaration(file, marker).id
    }
    pub fn expression(&self, function: uuid::Uuid, text: &str) -> ValueRef {
        let node = self.graph.nodes.iter().find(|n| n.id == function).unwrap();
        let file = self
            .graph
            .sources
            .iter()
            .find(|(f, _)| node.file_path.as_deref() == self.graph.root.join(f).to_str())
            .unwrap();
        let cfg = self
            .icfg
            .function_cfgs
            .get(&function)
            .expect("source callable CFG");
        let values: Vec<_> = cfg
            .operands
            .expressions
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.span.is_some_and(|span| {
                    file.1.get(span.start as usize..span.end as usize) == Some(text)
                })
            })
            .map(|(i, _)| ValueRef {
                function,
                expression: ExpressionId(i as u32),
            })
            .collect();
        assert_eq!(values.len(), 1, "unique native expression {text}");
        values[0]
    }
    pub fn formal(&self, function: uuid::Uuid, name: &str) -> ValueRef {
        let operands = &self
            .icfg
            .function_cfgs
            .get(&function)
            .expect("source callable CFG")
            .operands;
        let values: Vec<_> = operands
            .formals
            .iter()
            .filter(|f| operands.operand_name(f.name) == Some(name))
            .collect();
        assert_eq!(values.len(), 1, "exact formal {name}");
        ValueRef {
            function,
            expression: values[0].value,
        }
    }
    pub fn origins(&self, seeds: &[ValueRef]) -> ObservedOrigins {
        let seeds: Vec<_> = seeds
            .iter()
            .map(|&value| OriginSeed {
                value,
                type_id: None,
            })
            .collect();
        let analysis = OriginAnalysis::build_with_environment(
            &self.icfg,
            OriginInputs {
                seeds: &seeds,
                targets: &self.targets,
                members: &[],
                callables: &[],
                constructors: &[],
            },
            &self.environment,
            OriginLimits::default(),
        );
        ObservedOrigins {
            analysis,
            labels: seeds
                .iter()
                .map(|seed| (seed.value.function, seed.value.expression.0))
                .collect(),
        }
    }
    /// Refined calls activated by source-derived callable value flow. Base
    /// graph candidates are not treated as the result of temporal analysis.
    pub fn refined_calls(
        &self,
        result: &OriginAnalysis,
        caller: uuid::Uuid,
        site: Option<&str>,
    ) -> BTreeSet<uuid::Uuid> {
        let selected_site = site.map(|text| {
            let cfg = self.icfg.function_cfgs.get(&caller).unwrap();
            let node = self.graph.nodes.iter().find(|n| n.id == caller).unwrap();
            let (file, _) = self
                .graph
                .sources
                .iter()
                .find(|(f, _)| node.file_path.as_deref() == self.graph.root.join(f).to_str())
                .unwrap();
            let source = self.graph.source(file);
            let ids: Vec<_> = cfg
                .operands
                .calls
                .iter()
                .enumerate()
                .filter(|(_, call)| {
                    source.get(call.span.start as usize..call.span.end as usize) == Some(text)
                })
                .map(|(i, _)| CallSiteId(i as u32))
                .collect();
            assert_eq!(ids.len(), 1, "one native invocation {text}");
            ids[0]
        });
        result
            .callable_targets
            .iter()
            .chain(&result.receiver_targets)
            .filter(|e| {
                e.target.call.caller == caller
                    && selected_site.is_none_or(|site| e.target.call.site == site)
            })
            .map(|e| e.target.callee)
            .collect()
    }
    fn assert_invocation_census(&self, function: uuid::Uuid) {
        assert!(
            !self.unsupported_call_ownership.contains(&function),
            "negative certification needs a dedicated class/initializer ownership observer for {function}"
        );
        let written = self
            .owned_written_calls
            .get(&function)
            .expect("source ownership census");
        let recorded: BTreeSet<_> = self.icfg.function_cfgs[&function]
            .operands
            .calls
            .iter()
            .map(|call| (call.span.start, call.span.end))
            .collect();
        assert!(
            written.is_subset(&recorded),
            "native lowering dropped a source invocation in {function}: written={written:?}, recorded={recorded:?}"
        );
    }
    pub(super) fn prove_no_callable(&self, result: &ObservedOrigins, caller: uuid::Uuid) {
        use rgctl_analysis::{
            environment::EnvironmentDiagnostic as E, value_origins::OriginDiagnostic as D,
        };
        let operands = &self.icfg.function_cfgs[&caller].operands;
        for call in &operands.calls {
            let origins = result.origins(ValueRef {
                function: caller,
                expression: call.callee,
            });
            assert!(
                !origins.is_empty(),
                "no-target assertion needs positive noncallable/absence evidence, not an empty query result"
            );
            assert!(
                origins.iter().all(|id| {
                    let seed = result.seeds[id.0 as usize].value;
                    self.non_callable_producers
                        .contains(&(seed.function, seed.expression.0))
                }),
                "all arriving origins must be proven noncallable from native source facts"
            );
        }
        let callable_origins: BTreeSet<_> = result
            .callable_values
            .iter()
            .map(|value| value.origin.0)
            .collect();
        for (&function, cfg) in &self.icfg.function_cfgs {
            self.assert_invocation_census(function);
            for (index, call) in cfg.operands.calls.iter().enumerate() {
                let arriving = result.origins(ValueRef {
                    function,
                    expression: call.callee,
                });
                assert!(
                    !arriving.is_empty(),
                    "negative proof cannot ignore an unknown producer call in {function} at site {index}"
                );
                assert!(
                    arriving.iter().all(|origin| {
                        let root = result.seeds[origin.0 as usize].value;
                        self.non_callable_producers
                            .contains(&(root.function, root.expression.0))
                            || call.kind == InvocationKind::Call
                                && callable_origins.contains(&origin.0)
                    }),
                    "negative proof cannot ignore an opaque callable alternative in upstream procedure {function}"
                );
            }
        }
        let incomplete: Vec<_> = result
            .diagnostics
            .iter()
            .filter(|diagnostic| match diagnostic {
                // Target lookup may have no target only after the independent
                // positive native-value proof above. Unknown values cannot pass it.
                D::UnresolvedCall(call) => call.caller != caller,
                D::MissingFunction(_)
                | D::InvalidValue(_)
                | D::InvalidCall(_)
                | D::LimitReached => true,
                D::Local {function,diagnostic}=>{
                    let intentional_separate_bodies=matches!(diagnostic,rgctl_analysis::local_value_flow::LocalFlowDiagnostic::PartialOperands)
                        && self.icfg.function_cfgs.get(function).is_some_and(|cfg| !cfg.operands.diagnostics.is_empty() && cfg.operands.diagnostics.iter().all(|d| d.kind==rgctl_analysis::operands::OperandDiagnosticKind::NestedCallable));
                    !intentional_separate_bodies
                },
                D::Binding{..}|D::BindingError(_)|D::UnsupportedTransfer{..}|D::ImplicitValue{..}=>true,
                D::UnknownMemberSelector(_)|D::UnsupportedCallableArguments(_)|D::UnresolvedReceiver{..}=>true,
                D::Environment(diagnostic)=>match diagnostic{
                    E::UnresolvedRead{..}|E::UnresolvedImport{..}|E::MissingMemberReceiver(_)
                    |E::LimitReached|E::MissingCallableDefinition(_)|E::MissingProducer(_)|E::IncompleteStorage(_)=>true,
                },
            })
            .collect();
        assert!(
            incomplete.is_empty(),
            "incomplete analysis is not proof of no callable: {incomplete:?}"
        );
    }
    /// Bounds on explicit labels accept a sound refinement of a conservative API.
    /// This does not certify absence of unlabelled/unknown origin alternatives.
    pub fn assert_origin_bounds(
        result: &ObservedOrigins,
        value: ValueRef,
        required: &[ValueRef],
        permitted: &[ValueRef],
    ) {
        let keys = |values: &[ValueRef]| {
            values
                .iter()
                .map(|v| (v.function, v.expression.0))
                .collect::<BTreeSet<_>>()
        };
        let required = keys(required);
        let permitted = keys(permitted);
        assert!(
            !required.is_empty(),
            "bounded origin assertion needs positive evidence"
        );
        assert!(required.is_subset(&permitted));
        assert!(
            permitted.is_subset(&result.labels),
            "permitted producers must be explicit labels"
        );
        let observed = result.labeled_origins(value);
        assert!(
            required.is_subset(&observed),
            "required origin is missing: {required:?} vs {observed:?}"
        );
        assert!(
            observed.is_subset(&permitted),
            "unsupported explicit origin: {observed:?} vs {permitted:?}"
        );
    }
    pub fn assert_origins(result: &ObservedOrigins, value: ValueRef, expected: &[ValueRef]) {
        let actual = result.labeled_origins(value);
        let wanted: BTreeSet<_> = expected
            .iter()
            .map(|value| (value.function, value.expression.0))
            .collect();
        assert!(
            wanted.is_subset(&result.labels),
            "expected producers must be explicit labels"
        );
        assert_eq!(
            actual, wanted,
            "exact labeled origins for {value:?}; diagnostics={:?}",
            result.diagnostics
        );
    }
}

pub struct ObservedOrigins {
    analysis: OriginAnalysis,
    labels: BTreeSet<(uuid::Uuid, u32)>,
}
impl std::ops::Deref for ObservedOrigins {
    type Target = OriginAnalysis;
    fn deref(&self) -> &Self::Target {
        &self.analysis
    }
}
impl ObservedOrigins {
    pub fn labeled_origins(&self, value: ValueRef) -> BTreeSet<(uuid::Uuid, u32)> {
        self.analysis
            .origins(value)
            .iter()
            .map(|id| {
                let seed = self.analysis.seeds[id.0 as usize].value;
                (seed.function, seed.expression.0)
            })
            .filter(|key| self.labels.contains(key))
            .collect()
    }
}

/// Dynamic sites are refined by analysis; separately selected static calls are
/// asserted on the structural graph by their own fixture expectations.
fn analyzed_program(ext: &str, source: &str) -> (Native, ObservedOrigins) {
    let native = Native::build(ext, source);
    let mut labels: Vec<_> = native
        .non_callable_producers
        .iter()
        .map(|&(function, index)| ValueRef {
            function,
            expression: ExpressionId(index),
        })
        .collect();
    labels.extend(
        native
            .icfg
            .function_cfgs
            .iter()
            .flat_map(|(&function, cfg)| {
                cfg.operands.formals.iter().map(move |formal| ValueRef {
                    function,
                    expression: formal.value,
                })
            }),
    );
    labels.sort_by_key(|value| (value.function, value.expression.0));
    labels.dedup();
    let result = native.origins(&labels);
    (native, result)
}
pub fn analyzed_sites(ext: &str, source: &str, expectations: &[(&str, &str, &[&str])]) -> Native {
    let (native, result) = analyzed_program(ext, source);
    let file = format!("case.{ext}");
    for (caller, site, expected) in expectations {
        let caller = native.function(&file, caller);
        native.assert_invocation_census(caller);
        let wanted: BTreeSet<_> = expected
            .iter()
            .map(|marker| native.function(&file, marker))
            .collect();
        let actual = native.refined_calls(&result, caller, Some(site));
        if wanted.is_empty() {
            native.prove_no_callable(&result, caller);
        }
        assert_eq!(
            actual, wanted,
            "site-specific PDG/interprocedural refinement at {site}; diagnostics={:?}",
            result.diagnostics
        );
    }
    native
}
/// Positive known-target bounds for the documented merged analysis policy.
/// Unknown alternatives remain qualified; this is not an absence proof.
pub fn analyzed_site_bounds(
    ext: &str,
    source: &str,
    caller: &str,
    site: &str,
    required: &[&str],
    permitted: &[&str],
) -> Native {
    let (native, result) = analyzed_program(ext, source);
    let file = format!("case.{ext}");
    let caller = native.function(&file, caller);
    native.assert_invocation_census(caller);
    let wanted: BTreeSet<_> = required.iter().map(|m| native.function(&file, m)).collect();
    let allowed: BTreeSet<_> = permitted
        .iter()
        .map(|m| native.function(&file, m))
        .collect();
    assert!(!wanted.is_empty() && wanted.is_subset(&allowed));
    let observed = native.refined_calls(&result, caller, Some(site));
    assert!(
        wanted.is_subset(&observed),
        "required source target missing at {site}: wanted={wanted:?}, observed={observed:?}; diagnostics={:?}",
        result.diagnostics
    );
    assert!(
        observed.is_subset(&allowed),
        "unsupported known source target at {site}"
    );
    native
}
pub fn selected_base_calls(native: &Native, ext: &str, expected: &[(&str, &str)]) {
    let file = format!("case.{ext}");
    for (caller, target) in expected {
        let caller = native.function(&file, caller);
        let target = native.function(&file, target);
        assert!(
            native.graph.edges.iter().any(|edge| edge.from == caller
                && edge.to == target
                && edge.edge_type == EdgeType::Calls),
            "separately selected static source call"
        );
    }
}
macro_rules! flow_case {
    ($js:ident,$ts:ident,$source:expr,$expected:expr) => {
        #[test]
        fn $js() {
            super::flow_support::analyzed_sites("js", $source, $expected);
        }
        #[test]
        fn $ts() {
            super::flow_support::analyzed_sites("ts", $source, $expected);
        }
    };
    ($js:ident,$ts:ident,$source:expr,$expected:expr,$base:expr) => {
        #[test]
        fn $js() {
            let native = super::flow_support::analyzed_sites("js", $source, $expected);
            super::flow_support::selected_base_calls(&native, "js", $base);
        }
        #[test]
        fn $ts() {
            let native = super::flow_support::analyzed_sites("ts", $source, $expected);
            super::flow_support::selected_base_calls(&native, "ts", $base);
        }
    };
}
pub(super) use flow_case;
