//! ECMA-262 edition 16 conformance across structural graph, CFG, and PDG layers.
//! Shared fixtures use the Module parse goal (strict); .js and .ts run separately.
//! Structural assertions cover declarations/dependencies/static call evidence;
//! CFG assertions cover execution paths; PDG/interprocedural assertions cover
//! data/control dependencies, captures, and refined invocation values.
//! These tests supplement existing contract witnesses; they do not certify whole rows.
mod ecmascript_spec_conformance {
    mod annex_node;
    mod bindings_calls;
    mod builtin_hooks;
    mod callback_transfers;
    mod capture_flow;
    mod class_sources;
    mod construction_transfers;
    mod control_flow;
    mod decorator_sources;
    mod deferred_uses;
    mod entry_paths;
    mod environments;
    mod flow_support;
    mod host;
    mod host_partitions;
    mod host_resolution;
    mod identity_stability;
    mod implicit_operation_transfers;
    mod invocation_transfers;
    mod iteration_flow;
    mod iterator_abrupt;
    mod iterator_library;
    mod language_goals;
    mod lexical;
    mod lexical_boundaries;
    mod library_composed_strategies;
    mod library_final_strategies;
    mod library_formal_dependencies;
    mod library_iterator_buffer_roles;
    mod library_remaining_dependencies;
    mod library_storage_strategies;
    mod library_value_strategies;
    mod module_execution;
    mod module_host_contracts;
    mod module_resolution_partitions;
    mod modules;
    mod native_flow;
    mod object_partitions;
    mod object_transfers;
    mod objects;
    mod pdg_flow;
    mod persistence;
    mod protocol_provenance;
    mod protocols;
    mod proxy_operations;
    mod remaining_bindings;
    mod residual_source_partitions;
    mod semantic_value_paths;
    mod site_provenance;
    mod standard_callbacks;
    mod standard_member_selectors;
    mod standard_persistence;
    mod storage_flow;
    mod support;
    mod syntax_profiles;
    mod transform_value_partitions;
    mod typescript;
    mod typescript_declarations;
    mod typescript_value_partitions;
    mod value_flow;
}
