//! Fixed-edition member selection with actual native operands and source decoys.
//! Strategy witnesses in the adjacent data exercise effects/results separately;
//! selecting an API alone never certifies its complete behavior.
use super::{flow_support::Native, support::Graph};
use rgctl_analysis::{
    cfg_builder::ParsedSourceFile,
    operands::{ArgumentKind, ExpressionId, ExpressionKind, FunctionOperands, InvocationKind},
};
use rgctl_graph::schema::{EdgeType, NodeType};
use serde::Deserialize;
use std::sync::OnceLock;
#[derive(Deserialize)]
struct Case {
    clause: String,
    kind: String,
    api: Option<String>,
    property: Option<String>,
    source: String,
    expression: String,
    start: usize,
    end: usize,
    decoy: String,
    strategies: Vec<String>,
    behavioral_witnesses: Vec<serde_json::Value>,
}
fn span(facts: &FunctionOperands, value: ExpressionId) -> (usize, usize) {
    let span = facts.expressions[value.0 as usize]
        .span
        .expect("source operand span");
    (span.start as usize, span.end as usize)
}
macro_rules! syntax_span {
    ($node:expr) => {{
        let node = $node;
        (node.start_byte(), node.end_byte())
    }};
}
fn member_roles(
    facts: &FunctionOperands,
    value: ExpressionId,
    expected: (usize, usize),
    base: (usize, usize),
    property: Option<&str>,
    index: Option<(usize, usize)>,
) {
    let expression = &facts.expressions[value.0 as usize];
    assert_eq!(span(facts, value), expected);
    let inputs = expression.inputs.slice(&facts.inputs).unwrap();
    assert!(!inputs.is_empty());
    assert_eq!(span(facts, inputs[0]), base, "actual member receiver");
    if let Some(property) = property {
        let ExpressionKind::Member(name) = expression.kind else {
            panic!("named member role")
        };
        assert_eq!(facts.operand_name(name), Some(property));
    } else {
        assert_eq!(expression.kind, ExpressionKind::Element);
        assert!(
            inputs
                .iter()
                .skip(1)
                .any(|&input| Some(span(facts, input)) == index),
            "computed property dependency"
        );
    }
}
fn selected(ext: &str, index: usize) {
    static CASES: OnceLock<Vec<Case>> = OnceLock::new();
    let case = &CASES
        .get_or_init(|| serde_json::from_str(include_str!("standard_member_cases.json")).unwrap())
        [index];
    assert!(
        !case.strategies.is_empty() && !case.behavioral_witnesses.is_empty(),
        "{} needs linked behavioral assertions",
        case.clause
    );
    assert_eq!(&case.source[case.start..case.end], case.expression);
    let file = format!("case.{ext}");
    let graph = Graph::build(&[(&file, &case.source)]);
    let run = graph.declaration(&file, "function run").id;
    let decoy = graph.declaration(&file, &case.decoy).id;
    let plugin = Graph::registry()
        .get_plugin_for_file(&graph.root.join(&file))
        .unwrap();
    let parsed = ParsedSourceFile::parse_with_semantics(
        if ext == "ts" {
            "typescript"
        } else {
            "javascript"
        },
        case.source.as_bytes(),
        plugin.semantics().unwrap(),
    )
    .unwrap();
    let syntax = parsed
        .tree()
        .root_node()
        .named_descendant_for_byte_range(case.start, case.end)
        .unwrap();
    assert_eq!(syntax_span!(syntax), (case.start, case.end));
    let native = Native::from_graph(graph);
    let facts = &native.icfg.function_cfgs[&run].operands;
    assert!(
        !native
            .graph
            .at_site(&file, case.start, case.end)
            .edges
            .iter()
            .any(|edge| edge.edge_type == EdgeType::Calls && edge.to == decoy),
        "unrelated source namesake must not resolve"
    );
    if case.kind != "source_invocation" {
        // These finite recipes use a distinct source initializer for receiver.
        // Prove that initializer reaches the actual member base; a mere parsed
        // property token is insufficient evidence for an intrinsic receiver.
        let mut pending = vec![parsed.tree().root_node()];
        let mut creators = Vec::new();
        while let Some(node) = pending.pop() {
            if node.kind() == "variable_declarator"
                && node.child_by_field_name("name").is_some_and(|name| {
                    &case.source[name.start_byte()..name.end_byte()] == "receiver"
                })
            {
                creators.push(node.child_by_field_name("value").unwrap());
            }
            let mut cursor = node.walk();
            pending.extend(node.named_children(&mut cursor));
        }
        assert_eq!(creators.len(), 1, "one independent receiver initializer");
        let creator = creators[0];
        let module = native
            .graph
            .nodes
            .iter()
            .find(|node| {
                node.node_type == NodeType::File
                    && node.file_path.as_deref() == native.graph.root.join(&file).to_str()
            })
            .unwrap()
            .id;
        let seed = native.expression(
            module,
            &case.source[creator.start_byte()..creator.end_byte()],
        );
        let member = if case.kind == "property_setter" {
            syntax.child_by_field_name("left").unwrap()
        } else {
            syntax
        };
        let object = member.child_by_field_name("object").unwrap();
        assert_eq!(
            &case.source[object.start_byte()..object.end_byte()],
            "receiver"
        );
        let receiver = native.expression(run, "receiver");
        let origins = native.origins(&[seed]);
        Native::assert_origins(&origins, receiver, &[seed]);
        let identity = case
            .property
            .as_deref()
            .expect("canonical intrinsic property");
        if let Some(property) = member.child_by_field_name("property") {
            assert_eq!(
                identity.rsplit('.').next().unwrap(),
                &case.source[property.start_byte()..property.end_byte()],
                "canonical property agrees with native member name"
            );
        } else {
            let key = member.child_by_field_name("index").unwrap();
            assert!(
                identity.ends_with(&format!(
                    "[{}]",
                    &case.source[key.start_byte()..key.end_byte()]
                )),
                "canonical symbolic property agrees with actual computed key"
            );
        }
    }
    if case.kind == "source_invocation" {
        let calls: Vec<_> = facts
            .calls
            .iter()
            .enumerate()
            .filter(|(_, call)| {
                (call.span.start as usize, call.span.end as usize) == (case.start, case.end)
            })
            .collect();
        assert_eq!(calls.len(), 1, "exact native API invocation");
        let (site, call) = calls[0];
        let construct = syntax.kind() == "new_expression";
        assert_eq!(
            call.kind,
            if construct {
                InvocationKind::Construction
            } else {
                InvocationKind::Call
            }
        );
        let callee = syntax
            .child_by_field_name(if construct { "constructor" } else { "function" })
            .unwrap();
        assert_eq!(span(facts, call.callee), syntax_span!(callee));
        let mut lookup = callee;
        while lookup.kind() == "parenthesized_expression" {
            lookup = lookup.named_child(0).unwrap();
        }
        if matches!(lookup.kind(), "member_expression" | "subscript_expression") {
            let base = lookup.child_by_field_name("object").unwrap();
            if let Some(receiver) = call.receiver {
                assert_eq!(span(facts, receiver), syntax_span!(base));
            } else {
                assert!(construct, "member calls retain their actual receiver");
            }
        } else {
            assert!(call.receiver.is_none());
        }
        let arguments = syntax.child_by_field_name("arguments").unwrap();
        let mut cursor = arguments.walk();
        let written: Vec<_> = arguments
            .named_children(&mut cursor)
            .filter(|n| n.kind() != "comment")
            .collect();
        let actuals = call.arguments.slice(&facts.arguments).unwrap();
        assert_eq!(actuals.len(), written.len());
        for (actual, node) in actuals.iter().zip(written) {
            let spread = node.kind() == "spread_element";
            assert_eq!(
                actual.kind,
                if spread {
                    ArgumentKind::SpreadPositional
                } else {
                    ArgumentKind::Positional
                }
            );
            assert_eq!(
                span(facts, actual.value),
                syntax_span!(if spread {
                    node.named_child(0).unwrap()
                } else {
                    node
                })
            );
        }
        assert_eq!(
            facts.expressions[call.result.0 as usize].kind,
            ExpressionKind::CallResult(rgctl_analysis::operands::CallSiteId(site as u32))
        );
        assert!(
            facts.returns.iter().any(|ret| ret
                .values
                .slice(&facts.inputs)
                .unwrap()
                .contains(&call.result)),
            "actual API result returned by source"
        );
        let scoped = native.graph.at_site(&file, case.start, case.end);
        let api = native
            .graph
            .standard(case.api.as_deref().expect("canonical callable"));
        scoped.calls(native.graph.declaration(&file, "function run"), &[api]);
    } else if case.kind == "property_getter" {
        assert!(case.api.is_none() && case.property.is_some());
        let value = native.expression(run, &case.expression);
        member_roles(
            facts,
            value.expression,
            syntax_span!(syntax),
            syntax_span!(syntax.child_by_field_name("object").unwrap()),
            syntax
                .child_by_field_name("property")
                .map(|property| &case.source[property.start_byte()..property.end_byte()]),
            syntax
                .child_by_field_name("index")
                .map(|index| syntax_span!(index)),
        );
        assert!(
            facts.returns.iter().any(|ret| ret
                .values
                .slice(&facts.inputs)
                .unwrap()
                .contains(&value.expression)),
            "source returns the selected property value"
        );
    } else {
        assert_eq!(case.kind, "property_setter");
        let left = syntax.child_by_field_name("left").unwrap();
        let right = syntax.child_by_field_name("right").unwrap();
        let object = left.child_by_field_name("object").unwrap();
        if left.kind() == "member_expression" {
            let property = left.child_by_field_name("property").unwrap();
            assert!(
                facts
                    .field_writes
                    .iter()
                    .any(|write| span(facts, write.receiver) == syntax_span!(object)
                        && span(facts, write.value) == syntax_span!(right)
                        && facts.operand_name(write.member)
                            == Some(&case.source[property.start_byte()..property.end_byte()])),
                "actual attempted setter receiver/value/name"
            );
        } else {
            let left_value =
                native.expression(run, &case.source[left.start_byte()..left.end_byte()]);
            member_roles(
                facts,
                left_value.expression,
                syntax_span!(left),
                syntax_span!(object),
                None,
                Some(syntax_span!(left.child_by_field_name("index").unwrap())),
            );
            assert!(
                facts
                    .element_writes
                    .iter()
                    .any(|write| span(facts, write.container) == syntax_span!(object)
                        && span(facts, write.value) == syntax_span!(right)),
                "actual attempted indexed setter"
            );
        }
    }
}
macro_rules! selector_case {
    ($name:ident,$ext:literal,$index:literal) => {
        #[test]
        fn $name() {
            selected($ext, $index);
        }
    };
}

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [C21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c21)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
// Contract: [I6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i6)
selector_case!(i3_js_sec_eval_x, "js", 0);
selector_case!(i3_ts_sec_eval_x, "ts", 0);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
// Contract: [I6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i6)
selector_case!(i3_js_sec_isnan_number, "js", 1);
selector_case!(i3_ts_sec_isnan_number, "ts", 1);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
// Contract: [I6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i6)
selector_case!(i3_js_sec_decodeuri_encodeduri, "js", 2);
selector_case!(i3_ts_sec_decodeuri_encodeduri, "ts", 2);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
// Contract: [I6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i6)
selector_case!(i3_js_sec_decodeuricomponent_encodeduricomponent, "js", 3);
selector_case!(i3_ts_sec_decodeuricomponent_encodeduricomponent, "ts", 3);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
// Contract: [I6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i6)
selector_case!(i3_js_sec_encodeuricomponent_uricomponent, "js", 4);
selector_case!(i3_ts_sec_encodeuricomponent_uricomponent, "ts", 4);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_object_value, "js", 5);
selector_case!(i3_ts_sec_object_value, "ts", 5);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
// Contract: [O14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o14)
selector_case!(i3_js_sec_object_create, "js", 6);
selector_case!(i3_ts_sec_object_create, "ts", 6);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_defineproperties, "js", 7);
selector_case!(i3_ts_sec_object_defineproperties, "ts", 7);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_getownpropertydescriptors, "js", 8);
selector_case!(i3_ts_sec_object_getownpropertydescriptors, "ts", 8);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_getownpropertynames, "js", 9);
selector_case!(i3_ts_sec_object_getownpropertynames, "ts", 9);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_getownpropertysymbols, "js", 10);
selector_case!(i3_ts_sec_object_getownpropertysymbols, "ts", 10);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_getprototypeof, "js", 11);
selector_case!(i3_ts_sec_object_getprototypeof, "ts", 11);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_hasown, "js", 12);
selector_case!(i3_ts_sec_object_hasown, "ts", 12);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_is, "js", 13);
selector_case!(i3_ts_sec_object_is, "ts", 13);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_isextensible, "js", 14);
selector_case!(i3_ts_sec_object_isextensible, "ts", 14);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_issealed, "js", 15);
selector_case!(i3_ts_sec_object_issealed, "ts", 15);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_preventextensions, "js", 16);
selector_case!(i3_ts_sec_object_preventextensions, "ts", 16);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_seal, "js", 17);
selector_case!(i3_ts_sec_object_seal, "ts", 17);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
selector_case!(i3_js_sec_object_setprototypeof, "js", 18);
selector_case!(i3_ts_sec_object_setprototypeof, "ts", 18);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_object_prototype_hasownproperty, "js", 19);
selector_case!(i3_ts_sec_object_prototype_hasownproperty, "ts", 19);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_object_prototype_isprototypeof, "js", 20);
selector_case!(i3_ts_sec_object_prototype_isprototypeof, "ts", 20);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_object_prototype_propertyisenumerable, "js", 21);
selector_case!(i3_ts_sec_object_prototype_propertyisenumerable, "ts", 21);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_object_prototype_valueof, "js", 22);
selector_case!(i3_ts_sec_object_prototype_valueof, "ts", 22);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_get_object_prototype_proto, "js", 23);
selector_case!(i3_ts_sec_get_object_prototype_proto, "ts", 23);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_set_object_prototype_proto, "js", 24);
selector_case!(i3_ts_sec_set_object_prototype_proto, "ts", 24);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_object_prototype_definegetter, "js", 25);
selector_case!(i3_ts_sec_object_prototype_definegetter, "ts", 25);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_object_prototype_definesetter, "js", 26);
selector_case!(i3_ts_sec_object_prototype_definesetter, "ts", 26);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i13)
selector_case!(i3_js_sec_object_prototype_lookupsetter, "js", 27);
selector_case!(i3_ts_sec_object_prototype_lookupsetter, "ts", 27);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i14)
selector_case!(i3_js_sec_function_p1_p2_pn_body, "js", 28);
selector_case!(i3_ts_sec_function_p1_p2_pn_body, "ts", 28);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I14](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i14)
selector_case!(i3_js_sec_function_prototype_symbol_hasinstance, "js", 29);
selector_case!(i3_ts_sec_function_prototype_symbol_hasinstance, "ts", 29);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i15)
selector_case!(i3_js_sec_boolean_constructor_boolean_value, "js", 30);
selector_case!(i3_ts_sec_boolean_constructor_boolean_value, "ts", 30);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i15)
selector_case!(i3_js_sec_boolean_prototype_tostring, "js", 31);
selector_case!(i3_ts_sec_boolean_prototype_tostring, "ts", 31);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i15)
selector_case!(i3_js_sec_boolean_prototype_valueof, "js", 32);
selector_case!(i3_ts_sec_boolean_prototype_valueof, "ts", 32);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [O21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o21)
selector_case!(i3_js_sec_symbol_for, "js", 33);
selector_case!(i3_ts_sec_symbol_for, "ts", 33);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_symbol_keyfor, "js", 34);
selector_case!(i3_ts_sec_symbol_keyfor, "ts", 34);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_symbol_prototype_description, "js", 35);
selector_case!(i3_ts_sec_symbol_prototype_description, "ts", 35);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_symbol_prototype_tostring, "js", 36);
selector_case!(i3_ts_sec_symbol_prototype_tostring, "ts", 36);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_symbol_prototype_valueof, "js", 37);
selector_case!(i3_ts_sec_symbol_prototype_valueof, "ts", 37);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_symbol_prototype_symbol_toprimitive, "js", 38);
selector_case!(i3_ts_sec_symbol_prototype_symbol_toprimitive, "ts", 38);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i16)
selector_case!(i3_js_sec_error_prototype_tostring, "js", 39);
selector_case!(i3_ts_sec_error_prototype_tostring, "ts", 39);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_isfinite, "js", 40);
selector_case!(i3_ts_sec_number_isfinite, "ts", 40);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_isinteger, "js", 41);
selector_case!(i3_ts_sec_number_isinteger, "ts", 41);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_isnan, "js", 42);
selector_case!(i3_ts_sec_number_isnan, "ts", 42);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_issafeinteger, "js", 43);
selector_case!(i3_ts_sec_number_issafeinteger, "ts", 43);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_prototype_toexponential, "js", 44);
selector_case!(i3_ts_sec_number_prototype_toexponential, "ts", 44);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_prototype_tofixed, "js", 45);
selector_case!(i3_ts_sec_number_prototype_tofixed, "ts", 45);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_prototype_tolocalestring, "js", 46);
selector_case!(i3_ts_sec_number_prototype_tolocalestring, "ts", 46);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_prototype_toprecision, "js", 47);
selector_case!(i3_ts_sec_number_prototype_toprecision, "ts", 47);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_prototype_tostring, "js", 48);
selector_case!(i3_ts_sec_number_prototype_tostring, "ts", 48);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_prototype_valueof, "js", 49);
selector_case!(i3_ts_sec_number_prototype_valueof, "ts", 49);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_bigint_constructor_number_value, "js", 50);
selector_case!(i3_ts_sec_bigint_constructor_number_value, "ts", 50);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_bigint_asintn, "js", 51);
selector_case!(i3_ts_sec_bigint_asintn, "ts", 51);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_bigint_asuintn, "js", 52);
selector_case!(i3_ts_sec_bigint_asuintn, "ts", 52);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_bigint_prototype_tolocalestring, "js", 53);
selector_case!(i3_ts_sec_bigint_prototype_tolocalestring, "ts", 53);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_bigint_prototype_tostring, "js", 54);
selector_case!(i3_ts_sec_bigint_prototype_tostring, "ts", 54);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_bigint_prototype_valueof, "js", 55);
selector_case!(i3_ts_sec_bigint_prototype_valueof, "ts", 55);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_acos, "js", 56);
selector_case!(i3_ts_sec_math_acos, "ts", 56);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_acosh, "js", 57);
selector_case!(i3_ts_sec_math_acosh, "ts", 57);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_asin, "js", 58);
selector_case!(i3_ts_sec_math_asin, "ts", 58);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_asinh, "js", 59);
selector_case!(i3_ts_sec_math_asinh, "ts", 59);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_atan, "js", 60);
selector_case!(i3_ts_sec_math_atan, "ts", 60);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_atanh, "js", 61);
selector_case!(i3_ts_sec_math_atanh, "ts", 61);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_atan2, "js", 62);
selector_case!(i3_ts_sec_math_atan2, "ts", 62);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_cbrt, "js", 63);
selector_case!(i3_ts_sec_math_cbrt, "ts", 63);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_ceil, "js", 64);
selector_case!(i3_ts_sec_math_ceil, "ts", 64);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_clz32, "js", 65);
selector_case!(i3_ts_sec_math_clz32, "ts", 65);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_cos, "js", 66);
selector_case!(i3_ts_sec_math_cos, "ts", 66);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_cosh, "js", 67);
selector_case!(i3_ts_sec_math_cosh, "ts", 67);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_exp, "js", 68);
selector_case!(i3_ts_sec_math_exp, "ts", 68);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_expm1, "js", 69);
selector_case!(i3_ts_sec_math_expm1, "ts", 69);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_floor, "js", 70);
selector_case!(i3_ts_sec_math_floor, "ts", 70);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_fround, "js", 71);
selector_case!(i3_ts_sec_math_fround, "ts", 71);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_f16round, "js", 72);
selector_case!(i3_ts_sec_math_f16round, "ts", 72);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_hypot, "js", 73);
selector_case!(i3_ts_sec_math_hypot, "ts", 73);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_imul, "js", 74);
selector_case!(i3_ts_sec_math_imul, "ts", 74);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_log, "js", 75);
selector_case!(i3_ts_sec_math_log, "ts", 75);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_log1p, "js", 76);
selector_case!(i3_ts_sec_math_log1p, "ts", 76);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_log10, "js", 77);
selector_case!(i3_ts_sec_math_log10, "ts", 77);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_log2, "js", 78);
selector_case!(i3_ts_sec_math_log2, "ts", 78);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_max, "js", 79);
selector_case!(i3_ts_sec_math_max, "ts", 79);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_min, "js", 80);
selector_case!(i3_ts_sec_math_min, "ts", 80);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_pow, "js", 81);
selector_case!(i3_ts_sec_math_pow, "ts", 81);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_random, "js", 82);
selector_case!(i3_ts_sec_math_random, "ts", 82);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_round, "js", 83);
selector_case!(i3_ts_sec_math_round, "ts", 83);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_sign, "js", 84);
selector_case!(i3_ts_sec_math_sign, "ts", 84);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_sin, "js", 85);
selector_case!(i3_ts_sec_math_sin, "ts", 85);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_sinh, "js", 86);
selector_case!(i3_ts_sec_math_sinh, "ts", 86);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_sqrt, "js", 87);
selector_case!(i3_ts_sec_math_sqrt, "ts", 87);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_tan, "js", 88);
selector_case!(i3_ts_sec_math_tan, "ts", 88);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_tanh, "js", 89);
selector_case!(i3_ts_sec_math_tanh, "ts", 89);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_math_trunc, "js", 90);
selector_case!(i3_ts_sec_math_trunc, "ts", 90);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_now, "js", 91);
selector_case!(i3_ts_sec_date_now, "ts", 91);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_parse, "js", 92);
selector_case!(i3_ts_sec_date_parse, "ts", 92);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_utc, "js", 93);
selector_case!(i3_ts_sec_date_utc, "ts", 93);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getdate, "js", 94);
selector_case!(i3_ts_sec_date_prototype_getdate, "ts", 94);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getday, "js", 95);
selector_case!(i3_ts_sec_date_prototype_getday, "ts", 95);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getfullyear, "js", 96);
selector_case!(i3_ts_sec_date_prototype_getfullyear, "ts", 96);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_gethours, "js", 97);
selector_case!(i3_ts_sec_date_prototype_gethours, "ts", 97);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getmilliseconds, "js", 98);
selector_case!(i3_ts_sec_date_prototype_getmilliseconds, "ts", 98);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getminutes, "js", 99);
selector_case!(i3_ts_sec_date_prototype_getminutes, "ts", 99);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getmonth, "js", 100);
selector_case!(i3_ts_sec_date_prototype_getmonth, "ts", 100);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getseconds, "js", 101);
selector_case!(i3_ts_sec_date_prototype_getseconds, "ts", 101);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_gettime, "js", 102);
selector_case!(i3_ts_sec_date_prototype_gettime, "ts", 102);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_gettimezoneoffset, "js", 103);
selector_case!(i3_ts_sec_date_prototype_gettimezoneoffset, "ts", 103);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutcdate, "js", 104);
selector_case!(i3_ts_sec_date_prototype_getutcdate, "ts", 104);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutcday, "js", 105);
selector_case!(i3_ts_sec_date_prototype_getutcday, "ts", 105);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutcfullyear, "js", 106);
selector_case!(i3_ts_sec_date_prototype_getutcfullyear, "ts", 106);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutchours, "js", 107);
selector_case!(i3_ts_sec_date_prototype_getutchours, "ts", 107);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutcmilliseconds, "js", 108);
selector_case!(i3_ts_sec_date_prototype_getutcmilliseconds, "ts", 108);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutcminutes, "js", 109);
selector_case!(i3_ts_sec_date_prototype_getutcminutes, "ts", 109);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutcmonth, "js", 110);
selector_case!(i3_ts_sec_date_prototype_getutcmonth, "ts", 110);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_getutcseconds, "js", 111);
selector_case!(i3_ts_sec_date_prototype_getutcseconds, "ts", 111);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setdate, "js", 112);
selector_case!(i3_ts_sec_date_prototype_setdate, "ts", 112);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setfullyear, "js", 113);
selector_case!(i3_ts_sec_date_prototype_setfullyear, "ts", 113);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_sethours, "js", 114);
selector_case!(i3_ts_sec_date_prototype_sethours, "ts", 114);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setmilliseconds, "js", 115);
selector_case!(i3_ts_sec_date_prototype_setmilliseconds, "ts", 115);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setminutes, "js", 116);
selector_case!(i3_ts_sec_date_prototype_setminutes, "ts", 116);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setmonth, "js", 117);
selector_case!(i3_ts_sec_date_prototype_setmonth, "ts", 117);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setseconds, "js", 118);
selector_case!(i3_ts_sec_date_prototype_setseconds, "ts", 118);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_settime, "js", 119);
selector_case!(i3_ts_sec_date_prototype_settime, "ts", 119);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setutcdate, "js", 120);
selector_case!(i3_ts_sec_date_prototype_setutcdate, "ts", 120);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setutcfullyear, "js", 121);
selector_case!(i3_ts_sec_date_prototype_setutcfullyear, "ts", 121);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setutchours, "js", 122);
selector_case!(i3_ts_sec_date_prototype_setutchours, "ts", 122);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setutcmilliseconds, "js", 123);
selector_case!(i3_ts_sec_date_prototype_setutcmilliseconds, "ts", 123);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setutcminutes, "js", 124);
selector_case!(i3_ts_sec_date_prototype_setutcminutes, "ts", 124);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setutcmonth, "js", 125);
selector_case!(i3_ts_sec_date_prototype_setutcmonth, "ts", 125);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_setutcseconds, "js", 126);
selector_case!(i3_ts_sec_date_prototype_setutcseconds, "ts", 126);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_todatestring, "js", 127);
selector_case!(i3_ts_sec_date_prototype_todatestring, "ts", 127);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_toisostring, "js", 128);
selector_case!(i3_ts_sec_date_prototype_toisostring, "ts", 128);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_tolocaledatestring, "js", 129);
selector_case!(i3_ts_sec_date_prototype_tolocaledatestring, "ts", 129);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_tolocalestring, "js", 130);
selector_case!(i3_ts_sec_date_prototype_tolocalestring, "ts", 130);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_tolocaletimestring, "js", 131);
selector_case!(i3_ts_sec_date_prototype_tolocaletimestring, "ts", 131);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_tostring, "js", 132);
selector_case!(i3_ts_sec_date_prototype_tostring, "ts", 132);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_totimestring, "js", 133);
selector_case!(i3_ts_sec_date_prototype_totimestring, "ts", 133);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_toutcstring, "js", 134);
selector_case!(i3_ts_sec_date_prototype_toutcstring, "ts", 134);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_valueof, "js", 135);
selector_case!(i3_ts_sec_date_prototype_valueof, "ts", 135);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_date_prototype_symbol_toprimitive, "js", 136);
selector_case!(i3_ts_sec_date_prototype_symbol_toprimitive, "ts", 136);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
selector_case!(i3_js_sec_string_fromcharcode, "js", 137);
selector_case!(i3_ts_sec_string_fromcharcode, "ts", 137);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
selector_case!(i3_js_sec_string_fromcodepoint, "js", 138);
selector_case!(i3_ts_sec_string_fromcodepoint, "ts", 138);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_at, "js", 139);
selector_case!(i3_ts_sec_string_prototype_at, "ts", 139);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_charat, "js", 140);
selector_case!(i3_ts_sec_string_prototype_charat, "ts", 140);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_charcodeat, "js", 141);
selector_case!(i3_ts_sec_string_prototype_charcodeat, "ts", 141);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_codepointat, "js", 142);
selector_case!(i3_ts_sec_string_prototype_codepointat, "ts", 142);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_concat, "js", 143);
selector_case!(i3_ts_sec_string_prototype_concat, "ts", 143);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_endswith, "js", 144);
selector_case!(i3_ts_sec_string_prototype_endswith, "ts", 144);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_includes, "js", 145);
selector_case!(i3_ts_sec_string_prototype_includes, "ts", 145);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_indexof, "js", 146);
selector_case!(i3_ts_sec_string_prototype_indexof, "ts", 146);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_iswellformed, "js", 147);
selector_case!(i3_ts_sec_string_prototype_iswellformed, "ts", 147);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_lastindexof, "js", 148);
selector_case!(i3_ts_sec_string_prototype_lastindexof, "ts", 148);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_localecompare, "js", 149);
selector_case!(i3_ts_sec_string_prototype_localecompare, "ts", 149);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_matchall, "js", 150);
selector_case!(i3_ts_sec_string_prototype_matchall, "ts", 150);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_normalize, "js", 151);
selector_case!(i3_ts_sec_string_prototype_normalize, "ts", 151);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_padend, "js", 152);
selector_case!(i3_ts_sec_string_prototype_padend, "ts", 152);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_padstart, "js", 153);
selector_case!(i3_ts_sec_string_prototype_padstart, "ts", 153);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_repeat, "js", 154);
selector_case!(i3_ts_sec_string_prototype_repeat, "ts", 154);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_slice, "js", 155);
selector_case!(i3_ts_sec_string_prototype_slice, "ts", 155);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_startswith, "js", 156);
selector_case!(i3_ts_sec_string_prototype_startswith, "ts", 156);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_substring, "js", 157);
selector_case!(i3_ts_sec_string_prototype_substring, "ts", 157);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_tolocalelowercase, "js", 158);
selector_case!(i3_ts_sec_string_prototype_tolocalelowercase, "ts", 158);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_tolocaleuppercase, "js", 159);
selector_case!(i3_ts_sec_string_prototype_tolocaleuppercase, "ts", 159);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_tolowercase, "js", 160);
selector_case!(i3_ts_sec_string_prototype_tolowercase, "ts", 160);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_tostring, "js", 161);
selector_case!(i3_ts_sec_string_prototype_tostring, "ts", 161);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_touppercase, "js", 162);
selector_case!(i3_ts_sec_string_prototype_touppercase, "ts", 162);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_towellformed, "js", 163);
selector_case!(i3_ts_sec_string_prototype_towellformed, "ts", 163);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_trim, "js", 164);
selector_case!(i3_ts_sec_string_prototype_trim, "ts", 164);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_trimend, "js", 165);
selector_case!(i3_ts_sec_string_prototype_trimend, "ts", 165);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_trimstart, "js", 166);
selector_case!(i3_ts_sec_string_prototype_trimstart, "ts", 166);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_valueof, "js", 167);
selector_case!(i3_ts_sec_string_prototype_valueof, "ts", 167);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
// Contract: [I23](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i23)
selector_case!(i3_js_sec_string_prototype_symbol_iterator, "js", 168);
selector_case!(i3_ts_sec_string_prototype_symbol_iterator, "ts", 168);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I21](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i21)
selector_case!(i3_js_sec_stringiteratorprototype_next, "js", 169);
selector_case!(i3_ts_sec_stringiteratorprototype_next, "ts", 169);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_symbol_species, "js", 170);
selector_case!(i3_ts_sec_get_regexp_symbol_species, "ts", 170);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexp_prototype_exec, "js", 171);
selector_case!(i3_ts_sec_regexp_prototype_exec, "ts", 171);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_dotall, "js", 172);
selector_case!(i3_ts_sec_get_regexp_prototype_dotall, "ts", 172);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_flags, "js", 173);
selector_case!(i3_ts_sec_get_regexp_prototype_flags, "ts", 173);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_global, "js", 174);
selector_case!(i3_ts_sec_get_regexp_prototype_global, "ts", 174);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_hasindices, "js", 175);
selector_case!(i3_ts_sec_get_regexp_prototype_hasindices, "ts", 175);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_ignorecase, "js", 176);
selector_case!(i3_ts_sec_get_regexp_prototype_ignorecase, "ts", 176);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexp_prototype_symbol_match, "js", 177);
selector_case!(i3_ts_sec_regexp_prototype_symbol_match, "ts", 177);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexp_prototype_symbol_matchall, "js", 178);
selector_case!(i3_ts_sec_regexp_prototype_symbol_matchall, "ts", 178);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_multiline, "js", 179);
selector_case!(i3_ts_sec_get_regexp_prototype_multiline, "ts", 179);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexp_prototype_symbol_replace, "js", 180);
selector_case!(i3_ts_sec_regexp_prototype_symbol_replace, "ts", 180);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexp_prototype_symbol_search, "js", 181);
selector_case!(i3_ts_sec_regexp_prototype_symbol_search, "ts", 181);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_source, "js", 182);
selector_case!(i3_ts_sec_get_regexp_prototype_source, "ts", 182);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexp_prototype_symbol_split, "js", 183);
selector_case!(i3_ts_sec_regexp_prototype_symbol_split, "ts", 183);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_sticky, "js", 184);
selector_case!(i3_ts_sec_get_regexp_prototype_sticky, "ts", 184);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexp_prototype_tostring, "js", 185);
selector_case!(i3_ts_sec_regexp_prototype_tostring, "ts", 185);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_unicode, "js", 186);
selector_case!(i3_ts_sec_get_regexp_prototype_unicode, "ts", 186);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_get_regexp_prototype_unicodesets, "js", 187);
selector_case!(i3_ts_sec_get_regexp_prototype_unicodesets, "ts", 187);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i25)
selector_case!(i3_js_sec_regexpstringiteratorprototype_next, "js", 188);
selector_case!(i3_ts_sec_regexpstringiteratorprototype_next, "ts", 188);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_array, "js", 189);
selector_case!(i3_ts_sec_array, "ts", 189);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_array_isarray, "js", 190);
selector_case!(i3_ts_sec_array_isarray, "ts", 190);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_array_of, "js", 191);
selector_case!(i3_ts_sec_array_of, "ts", 191);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_get_array_symbol_species, "js", 192);
selector_case!(i3_ts_sec_get_array_symbol_species, "ts", 192);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_entries, "js", 193);
selector_case!(i3_ts_sec_array_prototype_entries, "ts", 193);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_includes, "js", 194);
selector_case!(i3_ts_sec_array_prototype_includes, "ts", 194);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_indexof, "js", 195);
selector_case!(i3_ts_sec_array_prototype_indexof, "ts", 195);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_keys, "js", 196);
selector_case!(i3_ts_sec_array_prototype_keys, "ts", 196);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_lastindexof, "js", 197);
selector_case!(i3_ts_sec_array_prototype_lastindexof, "ts", 197);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_pop, "js", 198);
selector_case!(i3_ts_sec_array_prototype_pop, "ts", 198);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_tospliced, "js", 199);
selector_case!(i3_ts_sec_array_prototype_tospliced, "ts", 199);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_unshift, "js", 200);
selector_case!(i3_ts_sec_array_prototype_unshift, "ts", 200);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_values, "js", 201);
selector_case!(i3_ts_sec_array_prototype_values, "ts", 201);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I39](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i39)
selector_case!(i3_js_sec_arrayiteratorprototype_next, "js", 202);
selector_case!(i3_ts_sec_arrayiteratorprototype_next, "ts", 202);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray, "js", 203);
selector_case!(i3_ts_sec_typedarray, "ts", 203);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_of, "js", 204);
selector_case!(i3_ts_sec_typedarray_of, "ts", 204);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_get_typedarray_symbol_species, "js", 205);
selector_case!(i3_ts_sec_get_typedarray_symbol_species, "ts", 205);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_at, "js", 206);
selector_case!(i3_ts_sec_typedarray_prototype_at, "ts", 206);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_get_typedarray_prototype_buffer, "js", 207);
selector_case!(i3_ts_sec_get_typedarray_prototype_buffer, "ts", 207);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_get_typedarray_prototype_bytelength, "js", 208);
selector_case!(i3_ts_sec_get_typedarray_prototype_bytelength, "ts", 208);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_get_typedarray_prototype_byteoffset, "js", 209);
selector_case!(i3_ts_sec_get_typedarray_prototype_byteoffset, "ts", 209);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_copywithin, "js", 210);
selector_case!(i3_ts_sec_typedarray_prototype_copywithin, "ts", 210);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_entries, "js", 211);
selector_case!(i3_ts_sec_typedarray_prototype_entries, "ts", 211);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_every, "js", 212);
selector_case!(i3_ts_sec_typedarray_prototype_every, "ts", 212);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_fill, "js", 213);
selector_case!(i3_ts_sec_typedarray_prototype_fill, "ts", 213);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_filter, "js", 214);
selector_case!(i3_ts_sec_typedarray_prototype_filter, "ts", 214);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_find, "js", 215);
selector_case!(i3_ts_sec_typedarray_prototype_find, "ts", 215);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_findindex, "js", 216);
selector_case!(i3_ts_sec_typedarray_prototype_findindex, "ts", 216);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_findlast, "js", 217);
selector_case!(i3_ts_sec_typedarray_prototype_findlast, "ts", 217);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_findlastindex, "js", 218);
selector_case!(i3_ts_sec_typedarray_prototype_findlastindex, "ts", 218);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_foreach, "js", 219);
selector_case!(i3_ts_sec_typedarray_prototype_foreach, "ts", 219);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_includes, "js", 220);
selector_case!(i3_ts_sec_typedarray_prototype_includes, "ts", 220);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_indexof, "js", 221);
selector_case!(i3_ts_sec_typedarray_prototype_indexof, "ts", 221);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_join, "js", 222);
selector_case!(i3_ts_sec_typedarray_prototype_join, "ts", 222);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_keys, "js", 223);
selector_case!(i3_ts_sec_typedarray_prototype_keys, "ts", 223);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_lastindexof, "js", 224);
selector_case!(i3_ts_sec_typedarray_prototype_lastindexof, "ts", 224);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_get_typedarray_prototype_length, "js", 225);
selector_case!(i3_ts_sec_get_typedarray_prototype_length, "ts", 225);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_map, "js", 226);
selector_case!(i3_ts_sec_typedarray_prototype_map, "ts", 226);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_reduce, "js", 227);
selector_case!(i3_ts_sec_typedarray_prototype_reduce, "ts", 227);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_reduceright, "js", 228);
selector_case!(i3_ts_sec_typedarray_prototype_reduceright, "ts", 228);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_reverse, "js", 229);
selector_case!(i3_ts_sec_typedarray_prototype_reverse, "ts", 229);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_slice, "js", 230);
selector_case!(i3_ts_sec_typedarray_prototype_slice, "ts", 230);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_some, "js", 231);
selector_case!(i3_ts_sec_typedarray_prototype_some, "ts", 231);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_sort, "js", 232);
selector_case!(i3_ts_sec_typedarray_prototype_sort, "ts", 232);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_subarray, "js", 233);
selector_case!(i3_ts_sec_typedarray_prototype_subarray, "ts", 233);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_tolocalestring, "js", 234);
selector_case!(i3_ts_sec_typedarray_prototype_tolocalestring, "ts", 234);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_toreversed, "js", 235);
selector_case!(i3_ts_sec_typedarray_prototype_toreversed, "ts", 235);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_tosorted, "js", 236);
selector_case!(i3_ts_sec_typedarray_prototype_tosorted, "ts", 236);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_values, "js", 237);
selector_case!(i3_ts_sec_typedarray_prototype_values, "ts", 237);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_with, "js", 238);
selector_case!(i3_ts_sec_typedarray_prototype_with, "ts", 238);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(
    i3_js_sec_get_typedarray_prototype_symbol_tostringtag,
    "js",
    239
);
selector_case!(
    i3_ts_sec_get_typedarray_prototype_symbol_tostringtag,
    "ts",
    239
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_get_map_symbol_species, "js", 240);
selector_case!(i3_ts_sec_get_map_symbol_species, "ts", 240);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_clear, "js", 241);
selector_case!(i3_ts_sec_map_prototype_clear, "ts", 241);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_delete, "js", 242);
selector_case!(i3_ts_sec_map_prototype_delete, "ts", 242);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_entries, "js", 243);
selector_case!(i3_ts_sec_map_prototype_entries, "ts", 243);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_get, "js", 244);
selector_case!(i3_ts_sec_map_prototype_get, "ts", 244);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_has, "js", 245);
selector_case!(i3_ts_sec_map_prototype_has, "ts", 245);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_keys, "js", 246);
selector_case!(i3_ts_sec_map_prototype_keys, "ts", 246);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_set, "js", 247);
selector_case!(i3_ts_sec_map_prototype_set, "ts", 247);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_get_map_prototype_size, "js", 248);
selector_case!(i3_ts_sec_get_map_prototype_size, "ts", 248);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_values, "js", 249);
selector_case!(i3_ts_sec_map_prototype_values, "ts", 249);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_mapiteratorprototype_next, "js", 250);
selector_case!(i3_ts_sec_mapiteratorprototype_next, "ts", 250);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_get_set_symbol_species, "js", 251);
selector_case!(i3_ts_sec_get_set_symbol_species, "ts", 251);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_add, "js", 252);
selector_case!(i3_ts_sec_set_prototype_add, "ts", 252);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_clear, "js", 253);
selector_case!(i3_ts_sec_set_prototype_clear, "ts", 253);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_delete, "js", 254);
selector_case!(i3_ts_sec_set_prototype_delete, "ts", 254);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_difference, "js", 255);
selector_case!(i3_ts_sec_set_prototype_difference, "ts", 255);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_entries, "js", 256);
selector_case!(i3_ts_sec_set_prototype_entries, "ts", 256);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_has, "js", 257);
selector_case!(i3_ts_sec_set_prototype_has, "ts", 257);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_intersection, "js", 258);
selector_case!(i3_ts_sec_set_prototype_intersection, "ts", 258);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_isdisjointfrom, "js", 259);
selector_case!(i3_ts_sec_set_prototype_isdisjointfrom, "ts", 259);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_issubsetof, "js", 260);
selector_case!(i3_ts_sec_set_prototype_issubsetof, "ts", 260);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_issupersetof, "js", 261);
selector_case!(i3_ts_sec_set_prototype_issupersetof, "ts", 261);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_get_set_prototype_size, "js", 262);
selector_case!(i3_ts_sec_get_set_prototype_size, "ts", 262);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_symmetricdifference, "js", 263);
selector_case!(i3_ts_sec_set_prototype_symmetricdifference, "ts", 263);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_values, "js", 264);
selector_case!(i3_ts_sec_set_prototype_values, "ts", 264);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_setiteratorprototype_next, "js", 265);
selector_case!(i3_ts_sec_setiteratorprototype_next, "ts", 265);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakmap_iterable, "js", 266);
selector_case!(i3_ts_sec_weakmap_iterable, "ts", 266);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakmap_prototype_delete, "js", 267);
selector_case!(i3_ts_sec_weakmap_prototype_delete, "ts", 267);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakmap_prototype_get, "js", 268);
selector_case!(i3_ts_sec_weakmap_prototype_get, "ts", 268);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakmap_prototype_has, "js", 269);
selector_case!(i3_ts_sec_weakmap_prototype_has, "ts", 269);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakmap_prototype_set, "js", 270);
selector_case!(i3_ts_sec_weakmap_prototype_set, "ts", 270);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakset_iterable, "js", 271);
selector_case!(i3_ts_sec_weakset_iterable, "ts", 271);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakset_prototype_add, "js", 272);
selector_case!(i3_ts_sec_weakset_prototype_add, "ts", 272);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakset_prototype_delete, "js", 273);
selector_case!(i3_ts_sec_weakset_prototype_delete, "ts", 273);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_weakset_prototype_has, "js", 274);
selector_case!(i3_ts_sec_weakset_prototype_has, "ts", 274);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_arraybuffer_isview, "js", 275);
selector_case!(i3_ts_sec_arraybuffer_isview, "ts", 275);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_get_arraybuffer_symbol_species, "js", 276);
selector_case!(i3_ts_sec_get_arraybuffer_symbol_species, "ts", 276);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_get_arraybuffer_prototype_bytelength, "js", 277);
selector_case!(i3_ts_sec_get_arraybuffer_prototype_bytelength, "ts", 277);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_get_arraybuffer_prototype_detached, "js", 278);
selector_case!(i3_ts_sec_get_arraybuffer_prototype_detached, "ts", 278);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_get_arraybuffer_prototype_maxbytelength, "js", 279);
selector_case!(i3_ts_sec_get_arraybuffer_prototype_maxbytelength, "ts", 279);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_get_arraybuffer_prototype_resizable, "js", 280);
selector_case!(i3_ts_sec_get_arraybuffer_prototype_resizable, "ts", 280);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_arraybuffer_prototype_resize, "js", 281);
selector_case!(i3_ts_sec_arraybuffer_prototype_resize, "ts", 281);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_arraybuffer_prototype_slice, "js", 282);
selector_case!(i3_ts_sec_arraybuffer_prototype_slice, "ts", 282);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(i3_js_sec_arraybuffer_prototype_transfer, "js", 283);
selector_case!(i3_ts_sec_arraybuffer_prototype_transfer, "ts", 283);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I46](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i46)
selector_case!(
    i3_js_sec_arraybuffer_prototype_transfertofixedlength,
    "js",
    284
);
selector_case!(
    i3_ts_sec_arraybuffer_prototype_transfertofixedlength,
    "ts",
    284
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
selector_case!(i3_js_sec_sharedarraybuffer_symbol_species, "js", 285);
selector_case!(i3_ts_sec_sharedarraybuffer_symbol_species, "ts", 285);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
selector_case!(
    i3_js_sec_get_sharedarraybuffer_prototype_bytelength,
    "js",
    286
);
selector_case!(
    i3_ts_sec_get_sharedarraybuffer_prototype_bytelength,
    "ts",
    286
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
selector_case!(i3_js_sec_sharedarraybuffer_prototype_grow, "js", 287);
selector_case!(i3_ts_sec_sharedarraybuffer_prototype_grow, "ts", 287);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
selector_case!(
    i3_js_sec_get_sharedarraybuffer_prototype_growable,
    "js",
    288
);
selector_case!(
    i3_ts_sec_get_sharedarraybuffer_prototype_growable,
    "ts",
    288
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
selector_case!(
    i3_js_sec_get_sharedarraybuffer_prototype_maxbytelength,
    "js",
    289
);
selector_case!(
    i3_ts_sec_get_sharedarraybuffer_prototype_maxbytelength,
    "ts",
    289
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I47](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i47)
selector_case!(i3_js_sec_sharedarraybuffer_prototype_slice, "js", 290);
selector_case!(i3_ts_sec_sharedarraybuffer_prototype_slice, "ts", 290);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_buffer_byteoffset_bytelength, "js", 291);
selector_case!(i3_ts_sec_dataview_buffer_byteoffset_bytelength, "ts", 291);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_get_dataview_prototype_buffer, "js", 292);
selector_case!(i3_ts_sec_get_dataview_prototype_buffer, "ts", 292);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_get_dataview_prototype_bytelength, "js", 293);
selector_case!(i3_ts_sec_get_dataview_prototype_bytelength, "ts", 293);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_get_dataview_prototype_byteoffset, "js", 294);
selector_case!(i3_ts_sec_get_dataview_prototype_byteoffset, "ts", 294);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getbigint64, "js", 295);
selector_case!(i3_ts_sec_dataview_prototype_getbigint64, "ts", 295);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getbiguint64, "js", 296);
selector_case!(i3_ts_sec_dataview_prototype_getbiguint64, "ts", 296);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getfloat16, "js", 297);
selector_case!(i3_ts_sec_dataview_prototype_getfloat16, "ts", 297);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getfloat32, "js", 298);
selector_case!(i3_ts_sec_dataview_prototype_getfloat32, "ts", 298);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getfloat64, "js", 299);
selector_case!(i3_ts_sec_dataview_prototype_getfloat64, "ts", 299);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getint32, "js", 300);
selector_case!(i3_ts_sec_dataview_prototype_getint32, "ts", 300);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getuint8, "js", 301);
selector_case!(i3_ts_sec_dataview_prototype_getuint8, "ts", 301);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getuint16, "js", 302);
selector_case!(i3_ts_sec_dataview_prototype_getuint16, "ts", 302);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_getuint32, "js", 303);
selector_case!(i3_ts_sec_dataview_prototype_getuint32, "ts", 303);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setbigint64, "js", 304);
selector_case!(i3_ts_sec_dataview_prototype_setbigint64, "ts", 304);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setbiguint64, "js", 305);
selector_case!(i3_ts_sec_dataview_prototype_setbiguint64, "ts", 305);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setfloat16, "js", 306);
selector_case!(i3_ts_sec_dataview_prototype_setfloat16, "ts", 306);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setfloat32, "js", 307);
selector_case!(i3_ts_sec_dataview_prototype_setfloat32, "ts", 307);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setfloat64, "js", 308);
selector_case!(i3_ts_sec_dataview_prototype_setfloat64, "ts", 308);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setint8, "js", 309);
selector_case!(i3_ts_sec_dataview_prototype_setint8, "ts", 309);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setint16, "js", 310);
selector_case!(i3_ts_sec_dataview_prototype_setint16, "ts", 310);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setint32, "js", 311);
selector_case!(i3_ts_sec_dataview_prototype_setint32, "ts", 311);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setuint8, "js", 312);
selector_case!(i3_ts_sec_dataview_prototype_setuint8, "ts", 312);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setuint16, "js", 313);
selector_case!(i3_ts_sec_dataview_prototype_setuint16, "ts", 313);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I48](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i48)
selector_case!(i3_js_sec_dataview_prototype_setuint32, "js", 314);
selector_case!(i3_ts_sec_dataview_prototype_setuint32, "ts", 314);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_and, "js", 315);
selector_case!(i3_ts_sec_atomics_and, "ts", 315);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_compareexchange, "js", 316);
selector_case!(i3_ts_sec_atomics_compareexchange, "ts", 316);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_exchange, "js", 317);
selector_case!(i3_ts_sec_atomics_exchange, "ts", 317);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_islockfree, "js", 318);
selector_case!(i3_ts_sec_atomics_islockfree, "ts", 318);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_load, "js", 319);
selector_case!(i3_ts_sec_atomics_load, "ts", 319);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_or, "js", 320);
selector_case!(i3_ts_sec_atomics_or, "ts", 320);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_store, "js", 321);
selector_case!(i3_ts_sec_atomics_store, "ts", 321);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_sub, "js", 322);
selector_case!(i3_ts_sec_atomics_sub, "ts", 322);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_wait, "js", 323);
selector_case!(i3_ts_sec_atomics_wait, "ts", 323);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_waitasync, "js", 324);
selector_case!(i3_ts_sec_atomics_waitasync, "ts", 324);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_notify, "js", 325);
selector_case!(i3_ts_sec_atomics_notify, "ts", 325);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I49](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i49)
selector_case!(i3_js_sec_atomics_xor, "js", 326);
selector_case!(i3_ts_sec_atomics_xor, "ts", 326);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I52](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i52)
selector_case!(i3_js_sec_weak_ref_target, "js", 327);
selector_case!(i3_ts_sec_weak_ref_target, "ts", 327);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I52](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i52)
selector_case!(i3_js_sec_weak_ref_prototype_deref, "js", 328);
selector_case!(i3_ts_sec_weak_ref_prototype_deref, "ts", 328);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I53](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i53)
selector_case!(i3_js_sec_finalization_registry_cleanup_callback, "js", 329);
selector_case!(i3_ts_sec_finalization_registry_cleanup_callback, "ts", 329);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I53](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i53)
selector_case!(
    i3_js_sec_finalization_registry_prototype_register,
    "js",
    330
);
selector_case!(
    i3_ts_sec_finalization_registry_prototype_register,
    "ts",
    330
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I53](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i53)
selector_case!(
    i3_js_sec_finalization_registry_prototype_unregister,
    "js",
    331
);
selector_case!(
    i3_ts_sec_finalization_registry_prototype_unregister,
    "ts",
    331
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iteratorhelperprototype_return, "js", 332);
selector_case!(i3_ts_sec_iteratorhelperprototype_return, "ts", 332);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator, "js", 333);
selector_case!(i3_ts_sec_iterator, "ts", 333);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I55](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i55)
selector_case!(i3_js_sec_wrapforvaliditeratorprototype_next, "js", 334);
selector_case!(i3_ts_sec_wrapforvaliditeratorprototype_next, "ts", 334);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I55](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i55)
selector_case!(i3_js_sec_wrapforvaliditeratorprototype_return, "js", 335);
selector_case!(i3_ts_sec_wrapforvaliditeratorprototype_return, "ts", 335);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_get_iterator_prototype_constructor, "js", 336);
selector_case!(i3_ts_sec_get_iterator_prototype_constructor, "ts", 336);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_iterator_prototype_constructor, "js", 337);
selector_case!(i3_ts_sec_set_iterator_prototype_constructor, "ts", 337);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_drop, "js", 338);
selector_case!(i3_ts_sec_iterator_prototype_drop, "ts", 338);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_every, "js", 339);
selector_case!(i3_ts_sec_iterator_prototype_every, "ts", 339);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_filter, "js", 340);
selector_case!(i3_ts_sec_iterator_prototype_filter, "ts", 340);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_find, "js", 341);
selector_case!(i3_ts_sec_iterator_prototype_find, "ts", 341);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_flatmap, "js", 342);
selector_case!(i3_ts_sec_iterator_prototype_flatmap, "ts", 342);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_foreach, "js", 343);
selector_case!(i3_ts_sec_iterator_prototype_foreach, "ts", 343);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I56](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i56)
selector_case!(i3_js_sec_iterator_prototype_map, "js", 344);
selector_case!(i3_ts_sec_iterator_prototype_map, "ts", 344);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I58](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i58)
selector_case!(i3_js_sec_iterator_prototype_reduce, "js", 345);
selector_case!(i3_ts_sec_iterator_prototype_reduce, "ts", 345);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_toarray, "js", 346);
selector_case!(i3_ts_sec_iterator_prototype_toarray, "ts", 346);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_iterator_prototype_symbol_iterator, "js", 347);
selector_case!(i3_ts_sec_iterator_prototype_symbol_iterator, "ts", 347);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(
    i3_js_sec_get_iterator_prototype_symbol_tostringtag,
    "js",
    348
);
selector_case!(
    i3_ts_sec_get_iterator_prototype_symbol_tostringtag,
    "ts",
    348
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(
    i3_js_sec_set_iterator_prototype_symbol_tostringtag,
    "js",
    349
);
selector_case!(
    i3_ts_sec_set_iterator_prototype_symbol_tostringtag,
    "ts",
    349
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(
    i3_js_sec_asynciteratorprototype_symbol_asynciterator,
    "js",
    350
);
selector_case!(
    i3_ts_sec_asynciteratorprototype_symbol_asynciterator,
    "ts",
    350
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I63](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i63)
selector_case!(i3_js_sec_get_promise_symbol_species, "js", 351);
selector_case!(i3_ts_sec_get_promise_symbol_species, "ts", 351);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_generatorfunction, "js", 352);
selector_case!(i3_ts_sec_generatorfunction, "ts", 352);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_asyncgeneratorfunction, "js", 353);
selector_case!(i3_ts_sec_asyncgeneratorfunction, "ts", 353);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I67](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i67)
selector_case!(i3_js_sec_generator_prototype_next, "js", 354);
selector_case!(i3_ts_sec_generator_prototype_next, "ts", 354);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I67](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i67)
selector_case!(i3_js_sec_generator_prototype_return, "js", 355);
selector_case!(i3_ts_sec_generator_prototype_return, "ts", 355);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I67](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i67)
selector_case!(i3_js_sec_generator_prototype_throw, "js", 356);
selector_case!(i3_ts_sec_generator_prototype_throw, "ts", 356);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_asyncgenerator_prototype_next, "js", 357);
selector_case!(i3_ts_sec_asyncgenerator_prototype_next, "ts", 357);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_asyncgenerator_prototype_return, "js", 358);
selector_case!(i3_ts_sec_asyncgenerator_prototype_return, "ts", 358);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_asyncgenerator_prototype_throw, "js", 359);
selector_case!(i3_ts_sec_asyncgenerator_prototype_throw, "ts", 359);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_async_function_constructor_arguments, "js", 360);
selector_case!(i3_ts_sec_async_function_constructor_arguments, "ts", 360);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
selector_case!(i3_js_sec_reflect_deleteproperty, "js", 361);
selector_case!(i3_ts_sec_reflect_deleteproperty, "ts", 361);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
selector_case!(i3_js_sec_reflect_has, "js", 362);
selector_case!(i3_ts_sec_reflect_has, "ts", 362);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
selector_case!(i3_js_sec_reflect_set, "js", 363);
selector_case!(i3_ts_sec_reflect_set, "ts", 363);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
selector_case!(i3_js_sec_proxy_target_handler, "js", 364);
selector_case!(i3_ts_sec_proxy_target_handler, "ts", 364);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I69](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i69)
selector_case!(i3_js_sec_proxy_revocable, "js", 365);
selector_case!(i3_ts_sec_proxy_revocable, "ts", 365);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_bigint64array,
    "js",
    366
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_bigint64array,
    "ts",
    366
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_biguint64array,
    "js",
    367
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_biguint64array,
    "ts",
    367
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_evalerror,
    "js",
    368
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_evalerror,
    "ts",
    368
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_float16array, "js", 369);
selector_case!(i3_ts_sec_float16array, "ts", 369);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_float32array, "js", 370);
selector_case!(i3_ts_sec_float32array, "ts", 370);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_float64array, "js", 371);
selector_case!(i3_ts_sec_float64array, "ts", 371);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_int8array, "js", 372);
selector_case!(i3_ts_sec_int8array, "ts", 372);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_int16array, "js", 373);
selector_case!(i3_ts_sec_int16array, "ts", 373);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_int32array, "js", 374);
selector_case!(i3_ts_sec_int32array, "ts", 374);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_rangeerror,
    "js",
    375
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_rangeerror,
    "ts",
    375
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_referenceerror,
    "js",
    376
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_referenceerror,
    "ts",
    376
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_syntaxerror,
    "js",
    377
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_syntaxerror,
    "ts",
    377
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_typeerror,
    "js",
    378
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_typeerror,
    "ts",
    378
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_uint8array, "js", 379);
selector_case!(i3_ts_sec_uint8array, "ts", 379);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_uint8clampedarray, "js", 380);
selector_case!(i3_ts_sec_uint8clampedarray, "ts", 380);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_uint16array, "js", 381);
selector_case!(i3_ts_sec_uint16array, "ts", 381);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(i3_js_sec_uint32array, "js", 382);
selector_case!(i3_ts_sec_uint32array, "ts", 382);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i5)
selector_case!(
    i3_js_sec_constructor_properties_of_the_global_object_urierror,
    "js",
    383
);
selector_case!(
    i3_ts_sec_constructor_properties_of_the_global_object_urierror,
    "ts",
    383
);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_parsefloat, "js", 384);
selector_case!(i3_ts_sec_number_parsefloat, "ts", 384);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i18)
selector_case!(i3_js_sec_number_parseint, "js", 385);
selector_case!(i3_ts_sec_number_parseint, "ts", 385);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I36](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i36)
// Contract: [I37](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i37)
selector_case!(i3_js_sec_array_prototype_symbol_iterator, "js", 386);
selector_case!(i3_ts_sec_array_prototype_symbol_iterator, "ts", 386);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_tostring, "js", 387);
selector_case!(i3_ts_sec_typedarray_prototype_tostring, "ts", 387);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I40](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i40)
selector_case!(i3_js_sec_typedarray_prototype_symbol_iterator, "js", 388);
selector_case!(i3_ts_sec_typedarray_prototype_symbol_iterator, "ts", 388);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
// Contract: [I43](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i43)
selector_case!(i3_js_sec_map_prototype_symbol_iterator, "js", 389);
selector_case!(i3_ts_sec_map_prototype_symbol_iterator, "ts", 389);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_keys, "js", 390);
selector_case!(i3_ts_sec_set_prototype_keys, "ts", 390);

// Contract: [I3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i3)
selector_case!(i3_js_sec_set_prototype_symbol_iterator, "js", 391);
selector_case!(i3_ts_sec_set_prototype_symbol_iterator, "ts", 391);
