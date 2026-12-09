//! Parameter/arguments environments in explicit CommonJS sloppy versus strict
//! profiles. Functions are invoked with known actuals; no opaque external caller.
use super::flow_support::{analyzed_site_bounds, analyzed_sites};

fn arguments_alias(prefix: &str, parameters: &str, expected: &str) {
    let source = format!(
        "function original(){{return 1;}} function replacement(){{return 2;}} function run({parameters}){{{prefix} arguments[0]=replacement;return item();}} function entry(){{return run(original);}}"
    );
    if expected == "function replacement" {
        analyzed_site_bounds(
            "cjs",
            &source,
            "function run",
            "item()",
            &[expected],
            &["function original", "function replacement"],
        );
    } else {
        analyzed_sites("cjs", &source, &[("function run", "item()", &[expected])]);
    }
}
// Contract: [B15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b15)
// Node 22.9 CommonJS/sloppy, simple parameters: the arguments write must
// reach item. Merged possible-origin analysis may retain the old actual too;
// this does not require an exact temporal/heap strong-update proof.
#[test]
fn b15_sloppy_mapped_arguments() {
    arguments_alias("", "item", "function replacement");
}
// Contract: [B16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b16)
// Contract: [O29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o29)
// Arguments-exotic subset only; no typed-array/namespace claim.
// Explicit strict directive: arguments element writes do not change the parameter.
#[test]
fn b16_strict_unmapped_arguments() {
    arguments_alias("'use strict';", "item", "function original");
}
// Contract: [B16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b16)
// Contract: [O29](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o29)
// Arguments-exotic subset only; no typed-array/namespace claim.
// Sloppy function with a default parameter is nevertheless unmapped; no strict
// directive is placed in the non-simple parameter function (that would be invalid).
#[test]
fn b16_default_parameter_unmapped_arguments() {
    arguments_alias("", "item=original", "function original");
}
// Contract: [L8](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#l8)
// The string after an executable expression is not a Directive Prologue. Its
// strictness-sensitive mapped-arguments outcome differs from the strict control.
#[test]
fn l8_non_prologue_string_does_not_enable_strict() {
    arguments_alias("0;'use strict';", "item", "function replacement");
}
// Contract: [B17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b17)
// Arrow arguments comes from its enclosing invocation; ordinary nested functions
// below use their own arguments instead. This covers callable origins only.
#[test]
fn b17_arrow_captures_outer_arguments() {
    analyzed_sites(
        "cjs",
        "function original(){} function replacement(){} function run(item){const held=()=>arguments[0]();return held();} function entry(){return run(original);}",
        &[
            (
                "()=>arguments[0]()",
                "arguments[0]()",
                &["function original"],
            ),
            ("function run", "held()", &["()=>arguments[0]()"]),
        ],
    );
}
// Contract: [B17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b17)
// An ordinary nested function creates a fresh arguments binding.
#[test]
fn b17_ordinary_function_has_own_arguments() {
    let native = analyzed_sites(
        "cjs",
        "function original(){} function replacement(){} function run(item){function held(){return arguments[0]();}return held(replacement);} function entry(){return run(original);}",
        &[("function held", "arguments[0]()", &["function replacement"])],
    );
    native.graph.source_calls(
        native.graph.declaration("case.cjs", "function run"),
        &[native.graph.declaration("case.cjs", "function held")],
    );
}

// Contract: [B15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b15)
#[test]
fn b15_parameter_write_reaches_mapped_arguments_index() {
    analyzed_site_bounds(
        "cjs",
        "function original(){}function replacement(){}function run(item){item=replacement;return arguments[0]();}function entry(){return run(original);}",
        "function run",
        "arguments[0]()",
        &["function replacement"],
        &["function original", "function replacement"],
    );
}
// Contract: [B15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b15)
// Aggregate index origins may merge; this checks required contributions, not
// exact mapped-index separation or a temporal strong update.
#[test]
fn b15_duplicate_formals_first_index_preserves_original_contribution() {
    analyzed_site_bounds(
        "cjs",
        "function first(){}function last(){}function replacement(){}function run(item,item){item=replacement;return arguments[0]();}function entry(){return run(first,last);}",
        "function run",
        "arguments[0]()",
        &["function first"],
        &["function first", "function last", "function replacement"],
    );
}
// Contract: [B15](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b15)
// Aggregate index origins may merge; this checks required contributions, not
// exact mapped-index separation or a temporal strong update.
#[test]
fn b15_duplicate_formals_last_index_retains_mapping() {
    analyzed_site_bounds(
        "cjs",
        "function first(){}function last(){}function replacement(){}function run(item,item){item=replacement;return arguments[1]();}function entry(){return run(first,last);}",
        "function run",
        "arguments[1]()",
        &["function replacement"],
        &["function first", "function last", "function replacement"],
    );
}
// Contract: [B16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b16)
#[test]
fn b16_arguments_write_does_not_replace_non_simple_rest_array_element() {
    analyzed_sites(
        "cjs",
        "function original(){}function replacement(){}function run(...rest){arguments[0]=replacement;return rest[0]();}function entry(){return run(original);}",
        &[("function run", "rest[0]()", &["function original"])],
    );
}
// Contract: [B16](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b16)
#[test]
fn b16_rest_array_write_does_not_replace_arguments_object_element() {
    analyzed_sites(
        "cjs",
        "function original(){}function replacement(){}function run(...rest){rest[0]=replacement;return arguments[0]();}function entry(){return run(original);}",
        &[("function run", "arguments[0]()", &["function original"])],
    );
}
