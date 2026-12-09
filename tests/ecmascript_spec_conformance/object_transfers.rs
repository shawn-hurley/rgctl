//! Implicit object operations need source value and receiver transfers.
use super::flow_support::Native;
fn setter_input(ext: &str) {
    let source = "class Item{set value(input){}}const item=new Item();function run(){const actual={actual:1};item.value=actual;}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let setter = native.function(&file, "set value");
    let value = native.expression(run, "{actual:1}");
    let query = native.origins(&[value]);
    Native::assert_origins(&query, native.formal(setter, "input"), &[value]);
}
fn super_receiver(ext: &str) {
    let source = "class Base{step(){return this;}}class Item extends Base{step(){return super.step();}}function run(){const item=new Item();return item.step();}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let base = native.function(&file, "step(){return this");
    let derived = native.function(&file, "step(){return super");
    let instance = native.expression(run, "new Item()");
    let query = native.origins(&[instance]);
    Native::assert_origins(&query, native.formal(derived, "this"), &[instance]);
    Native::assert_origins(&query, native.formal(base, "this"), &[instance]);
    Native::assert_origins(&query, native.expression(run, "item.step()"), &[instance]);
}
fn delete_operands(ext: &str) {
    let source = "function run(object,key){return delete object[key];}";
    let file = format!("case.{ext}");
    let native = Native::build(ext, source);
    let run = native.function(&file, "function run");
    let facts = &native.icfg.function_cfgs[&run].operands;
    let value = native.expression(run, "delete object[key]");
    let inputs = facts.expressions[value.expression.0 as usize]
        .inputs
        .slice(&facts.inputs)
        .unwrap();
    let selected = native.expression(run, "object[key]");
    assert!(
        inputs.contains(&selected.expression),
        "delete retains the actual reference operand"
    );
    let reference = &facts.expressions[selected.expression.0 as usize];
    assert_eq!(
        reference.kind,
        rgctl_analysis::operands::ExpressionKind::Element
    );
    let children = reference.inputs.slice(&facts.inputs).unwrap();
    // Read occurrences are distinct from their parameter-entry expressions.
    let body_read = |text| {
        let reads: Vec<_> = facts
            .expressions
            .iter()
            .enumerate()
            .filter(|(_, operand)| {
                matches!(operand.kind,
                    rgctl_analysis::operands::ExpressionKind::Name(name)
                    if facts.operand_name(name) == Some(text))
            })
            .map(|(index, _)| rgctl_analysis::operands::ExpressionId(index as u32))
            .collect();
        assert_eq!(reads.len(), 1, "one body read of {text}");
        reads[0]
    };
    assert_eq!(children, &[body_read("object"), body_read("key")]);
    assert!(
        facts.field_writes.is_empty() && facts.element_writes.is_empty(),
        "deletion is not a successful assigned callable store"
    );
}

// Contract: [O11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11)
#[test]
fn o11_js_setter_actual_value_transfer() {
    setter_input("js");
}

// Contract: [O6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o6)
#[test]
fn o6_js_super_preserves_current_receiver() {
    super_receiver("js");
}

// Contract: [O13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o13)
#[test]
fn o13_js_delete_reference_dependencies() {
    delete_operands("js");
}

// Contract: [O11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o11)
#[test]
fn o11_ts_setter_actual_value_transfer() {
    setter_input("ts");
}

// Contract: [O6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o6)
#[test]
fn o6_ts_super_preserves_current_receiver() {
    super_receiver("ts");
}

// Contract: [O13](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o13)
#[test]
fn o13_ts_delete_reference_dependencies() {
    delete_operands("ts");
}
