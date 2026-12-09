//! Standard callable nodes are registered in Pass 1; Pass 2 remains read-only
//! during endpoint selection and preserves the written source caller on facts.
use super::*;
use rgctl_plugin_api::{StandardCallRole, StandardCallable};

impl GraphBuilder {
    pub(crate) fn register_standard_callable(&mut self, callable: StandardCallable) -> Uuid {
        if let Some(id) = self.standard_callables.get(&callable) {
            return *id;
        }
        let file = self.ensure_file_node(Path::new(callable.profile()));
        let node = Node::new(NodeType::Function, callable.qualified_name())
            .with_qualified_name(callable.qualified_name())
            .with_file_path(callable.profile())
            .with_label("standard_library".to_owned());
        let id = node.id;
        self.hot_functions.push(HotFunctionSummary {
            id,
            cyclomatic: 1,
            cognitive: 1,
            loc: 0,
            token_bloom: None,
        });
        self.commit_node(node);
        self.add_edge(id, file, EdgeType::DefinedIn);
        self.add_edge(file, id, EdgeType::Contains);
        self.standard_callables.insert(callable, id);
        id
    }

    pub(super) fn apply_standard_call(&mut self, relation: &Relation, plan: NonInheritancePlan) {
        let Some(call) = relation.standard_call.as_deref() else {
            return;
        };
        let (from, binding, target) = match plan {
            NonInheritancePlan::Standard { from_id, to_id, .. } => (from_id, None, to_id),
            NonInheritancePlan::Imported {
                from_id,
                binding_id,
                to_id,
            } => (from_id, binding_id, to_id),
            _ => return,
        };
        let Some(from) = from else {
            return;
        };
        let standard = self.register_standard_callable(call.callable);
        match call.role {
            StandardCallRole::Invocation => self.add_edge(from, standard, EdgeType::Calls),
            StandardCallRole::Reference => self.add_edge(from, standard, EdgeType::Uses),
            StandardCallRole::Construction => self.add_edge(from, standard, EdgeType::Instantiates),
            StandardCallRole::BuiltinCallback { target } => {
                if relation.relation_type != RelationType::Calls {
                    return;
                }
                // Both endpoints are enum identities registered during Pass 1.
                // Keep the caller's separate written invocation on the wrapper;
                // this edge is shared may-call topology, not a native binding.
                let target = self.register_standard_callable(target);
                self.add_edge(standard, target, EdgeType::Calls);
            }
            StandardCallRole::Callback => {
                if relation.indirect_call
                    || relation.import_call.as_ref().is_some_and(|c| c.unresolved)
                {
                    return;
                }
                // Referencing the imported callback belongs to the written caller,
                // while its implicit invocation belongs to the standard API.
                if let Some(binding) = binding {
                    self.add_edge(from, binding, EdgeType::Uses);
                }
                if let Some(target) =
                    target.filter(|to| self.call_base_candidate_eligible(to, relation))
                {
                    self.add_edge(standard, target, EdgeType::Calls);
                }
            }
        }
    }
}
