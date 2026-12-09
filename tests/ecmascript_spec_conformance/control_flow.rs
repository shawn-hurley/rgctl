//! Execution-path witnesses use the real native CFG, independently of base Calls.
//! Points include statement indices so statements sharing a block retain order.
use super::flow_support::Native;
use rgctl_analysis::cfg::{BlockId, ControlFlowGraph};
use std::collections::BTreeSet;

type Point = (BlockId, usize);
struct Flow {
    native: Native,
    run: uuid::Uuid,
}
impl Flow {
    fn new(ext: &str, source: &str) -> Self {
        let native = Native::build(ext, source);
        let run = native.function(&format!("case.{ext}"), "function run");
        Self { native, run }
    }
    fn cfg(&self) -> &ControlFlowGraph {
        &self.native.icfg.function_cfgs[&self.run]
    }
    fn entry(&self) -> Point {
        (self.cfg().entry, 0)
    }
    fn line_points(&self, source: &str, marker: &str) -> Vec<Point> {
        let lines: Vec<_> = source
            .lines()
            .enumerate()
            .filter(|(_, line)| line.trim() == marker)
            .map(|(index, _)| index + 1)
            .collect();
        assert_eq!(lines.len(), 1, "unique source line {marker}");
        self.cfg()
            .blocks
            .values()
            .flat_map(|block| {
                block
                    .statements
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| (s.line == lines[0]).then_some((block.id, i)))
            })
            .collect()
    }
    fn statement(&self, source: &str, marker: &str) -> Point {
        let points = self.line_points(source, marker);
        assert_eq!(points.len(), 1, "one native statement for {marker}");
        points[0]
    }
    fn call(&self, source: &str, marker: &str) -> Point {
        let calls: Vec<_> = self
            .cfg()
            .operands
            .calls
            .iter()
            .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some(marker))
            .collect();
        assert_eq!(calls.len(), 1, "one native invocation for {marker}");
        let positions: BTreeSet<_> = self
            .cfg()
            .operands
            .local_uses
            .iter()
            .filter(|u| u.value == calls[0].callee)
            .map(|u| (u.statement.block, u.statement.index as usize))
            .collect();
        assert_eq!(positions.len(), 1, "one callee-read position for {marker}");
        *positions.first().unwrap()
    }
    fn reaches(&self, from: Point, to: Point, without: Option<Point>) -> bool {
        self.reaches_avoiding(from, to, &without.into_iter().collect::<Vec<_>>())
    }
    fn reaches_avoiding(&self, from: Point, to: Point, without: &[Point]) -> bool {
        let mut seen = BTreeSet::new();
        let mut pending = vec![from];
        while let Some(point) = pending.pop() {
            if without.contains(&point) || !seen.insert(point) {
                continue;
            }
            if point == to {
                return true;
            }
            let block = &self.cfg().blocks[&point.0];
            assert!(point.1 <= block.statements.len(), "native statement index");
            if point.1 < block.statements.len() {
                pending.push((point.0, point.1 + 1));
            } else {
                pending.extend(
                    self.cfg()
                        .edges
                        .iter()
                        .filter(|e| e.from == point.0)
                        .map(|e| (e.to, 0)),
                );
            }
        }
        false
    }
    fn before(&self, from: Point, required: Point, to: Point) {
        assert_ne!(
            required, to,
            "ordering needs distinct operation positions; one statement position cannot prove nested microstep order"
        );
        assert!(
            self.reaches(from, required, None),
            "required operation is reachable"
        );
        assert!(
            self.reaches(required, to, None),
            "following operation is reachable"
        );
        assert!(
            !self.reaches(from, to, Some(required)),
            "path bypasses required operation"
        );
    }
    fn unreachable(&self, source: &str, marker: &str) {
        for point in self.line_points(source, marker) {
            assert!(
                !self.reaches(self.entry(), point, None),
                "unreachable source executed: {marker}"
            );
        }
    }
}

fn for_continue(ext: &str) {
    let source = "function run(initialize,condition,update,body,after){\n for (\n initialize();\n condition();\n update()\n ) {\n body();\n continue;\n dead();\n }\n after();\n}";
    let f = Flow::new(ext, source);
    let initialize = f.call(source, "initialize()");
    let condition = f.call(source, "condition()");
    let update = f.call(source, "update()");
    let body = f.call(source, "body()");
    let continued = f.statement(source, "continue;");
    let after = f.call(source, "after()");
    f.before(f.entry(), initialize, condition);
    f.before(continued, update, condition);
    assert!(f.reaches(body, continued, None));
    assert!(
        f.reaches(initialize, after, Some(body)),
        "for permits zero body iterations"
    );
    assert!(
        !f.reaches(condition, initialize, None),
        "initializer does not repeat"
    );
    f.unreachable(source, "dead();");
}
// Contract: [F4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f4)
// Contract: [F5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f5)
// Layer: CFG. Continue executes the update before retesting; initialization runs
// once, zero iterations are feasible, and source after continue cannot execute.
#[test]
fn f4_js_for_continue_update() {
    for_continue("js");
}
// Contract: [F4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f4)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f4_ts_for_continue_update() {
    for_continue("ts");
}

fn labelled_break(ext: &str) {
    let source = "function run(outerFlag,innerFlag,tail,after){\n outer: while(outerFlag){\n while(innerFlag){\n break outer;\n }\n tail();\n }\n after();\n}";
    let f = Flow::new(ext, source);
    let jump = f.statement(source, "break outer;");
    let tail = f.call(source, "tail()");
    let after = f.call(source, "after()");
    assert!(
        f.reaches(f.entry(), jump, None),
        "labelled jump is feasible"
    );
    assert!(f.reaches(jump, after, None));
    assert!(
        !f.reaches(jump, tail, None),
        "outer break cannot enter outer tail"
    );
}
// Contract: [F5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f5)
// Layer: CFG. A labelled break exits both loops rather than only the inner loop.
#[test]
fn f5_js_labelled_break_exits_outer() {
    labelled_break("js");
}
// Contract: [F5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f5)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f5_ts_labelled_break_exits_outer() {
    labelled_break("ts");
}

fn labelled_continue(ext: &str) {
    let source = "function run(condition,update,innerFlag,tail,after){\n outer: for (;condition();update()){\n while(innerFlag){\n continue outer;\n }\n tail();\n }\n after();\n}";
    let f = Flow::new(ext, source);
    let jump = f.statement(source, "continue outer;");
    let update = f.call(source, "update()");
    let condition = f.call(source, "condition()");
    let tail = f.call(source, "tail()");
    assert!(f.reaches(f.entry(), jump, None));
    f.before(jump, update, condition);
    assert!(
        !f.reaches(jump, tail, Some(update)),
        "current outer tail is skipped; later iterations remain feasible"
    );
}
// Contract: [F5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f5)
// Layer: CFG. A labelled continue reaches the outer for update, not the inner test.
#[test]
fn f5_js_labelled_continue_outer_update() {
    labelled_continue("js");
}
// Contract: [F5](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f5)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f5_ts_labelled_continue_outer_update() {
    labelled_continue("ts");
}

fn switch_middle_default(ext: &str) {
    let source = "function run(value,first,fallback,second,third,after){\n switch(value){\n case 1:\n first();\n default:\n fallback();\n case 2:\n second();\n break;\n case 3:\n third();\n }\n after();\n}";
    let f = Flow::new(ext, source);
    let first = f.call(source, "first()");
    let fallback = f.call(source, "fallback()");
    let second = f.call(source, "second()");
    let third = f.call(source, "third()");
    let after = f.call(source, "after()");
    f.before(first, fallback, second);
    assert!(
        f.reaches(f.entry(), second, Some(fallback)),
        "case after default can match directly"
    );
    assert!(f.reaches(second, after, None));
    assert!(
        !f.reaches(second, third, None),
        "break prevents further case fallthrough"
    );
    assert!(f.reaches(third, after, None));
}
// Contract: [F6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f6)
// Layer: CFG. A middle default participates in fallthrough but does not preempt
// a later matching case; break terminates that case's sequential execution.
#[test]
fn f6_js_middle_default_fallthrough_and_break() {
    switch_middle_default("js");
}
// Contract: [F6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f6)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f6_ts_middle_default_fallthrough_and_break() {
    switch_middle_default("ts");
}

fn switch_tests(ext: &str) {
    let source = "function run(value,testOne,testTwo,hitOne,hitTwo,fallback,after){\n switch(value){\n case testOne():\n hitOne();\n break;\n default:\n fallback();\n break;\n case testTwo():\n hitTwo();\n break;\n }\n after();\n}";
    let f = Flow::new(ext, source);
    let one = f.call(source, "testOne()");
    let two = f.call(source, "testTwo()");
    let first = f.call(source, "hitOne()");
    let fallback = f.call(source, "fallback()");
    let after = f.call(source, "after()");
    f.before(f.entry(), one, two);
    f.before(f.entry(), two, fallback);
    assert!(f.reaches(first, after, None));
    assert!(
        !f.reaches(first, two, None),
        "a matched first case does not evaluate later case expressions"
    );
}
// Contract: [F6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f6)
// Layer: CFG. Case expression effects are ordered, and default selection waits
// for unsuccessful tests on both sides of a middle default.
#[test]
fn f6_js_ordered_case_tests_before_default() {
    switch_tests("js");
}
// Contract: [F6](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f6)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f6_ts_ordered_case_tests_before_default() {
    switch_tests("ts");
}

fn optional_evaluation(ext: &str, expression: &str, conditional_calls: &[&str]) {
    let source =
        format!("function run(candidate,key,argument,after){{\n {expression};\n after();\n}}");
    let f = Flow::new(ext, &source);
    let after = f.call(&source, "after()");
    let effects: Vec<_> = conditional_calls
        .iter()
        .map(|marker| f.call(&source, marker))
        .collect();
    assert!(
        f.reaches_avoiding(f.entry(), after, &effects),
        "one nullish path skips all conditional effects"
    );
    for marker in conditional_calls {
        let effect = f.call(&source, marker);
        assert!(
            f.reaches(f.entry(), effect, None),
            "effect remains possible on non-nullish path"
        );
        assert!(f.reaches(effect, after, None));
        assert!(
            f.reaches(f.entry(), after, Some(effect)),
            "nullish path skips {marker}"
        );
    }
    if conditional_calls.len() == 2 {
        use rgctl_analysis::operands::ExpressionKind;
        let operands = &f.cfg().operands;
        let call = |text: &str| {
            let calls: Vec<_> = operands
                .calls
                .iter()
                .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some(text))
                .collect();
            assert_eq!(calls.len(), 1, "one exact source invocation");
            calls[0]
        };
        let outer = call(expression);
        let key = call(conditional_calls[0]);
        let argument = call(conditional_calls[1]);
        let callee = &operands.expressions[outer.callee.0 as usize];
        assert_eq!(
            callee.kind,
            ExpressionKind::Element,
            "optional computed member remains the callee reference"
        );
        let children = callee.inputs.slice(&operands.inputs).unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(
            children[1], key.result,
            "computed key is a reference operand"
        );
        let actuals = outer.arguments.slice(&operands.arguments).unwrap();
        assert_eq!(actuals.len(), 1);
        assert_eq!(
            actuals[0].value, argument.result,
            "argument effect supplies the actual, not the computed key"
        );
    }
}
// Contract: [C11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c11)
// Layer: CFG. Calls in optional-call arguments and optional computed keys have
// feasible execution and one shared skip path. Native operand roles distinguish
// the computed reference key from the argument. StatementRef is not a microstep;
// within-statement evaluation order and target discovery remain separate.
#[test]
fn c11_js_optional_call_skips_argument() {
    optional_evaluation("js", "candidate?.(argument())", &["argument()"]);
}
// Contract: [C11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c11)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn c11_ts_optional_call_skips_argument() {
    optional_evaluation("ts", "candidate?.(argument())", &["argument()"]);
}
// Contract: [C11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c11)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn c11_js_optional_member_skips_key_and_argument() {
    optional_evaluation(
        "js",
        "candidate?.[key()](argument())",
        &["key()", "argument()"],
    );
}
// Contract: [C11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c11)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn c11_ts_optional_member_skips_key_and_argument() {
    optional_evaluation(
        "ts",
        "candidate?.[key()](argument())",
        &["key()", "argument()"],
    );
}

fn jump_finalizer(ext: &str, jump: &str) {
    let source = format!(
        "function run(condition,cleanup,after){{\n while(condition()){{\n try{{\n {jump};\n }}finally{{\n cleanup();\n }}\n }}\n after();\n}}"
    );
    let f = Flow::new(ext, &source);
    let jump = f.statement(&source, &format!("{jump};"));
    let cleanup = f.call(&source, "cleanup()");
    let after = f.call(&source, "after()");
    assert!(f.reaches(f.entry(), jump, None));
    f.before(jump, cleanup, after);
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG. Both break and continue pass through finalization. Continue may
// later exit when the condition returns false; no completion-value or scheduling claim is made.
#[test]
fn f9_js_break_runs_finalizer() {
    jump_finalizer("js", "break");
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f9_ts_break_runs_finalizer() {
    jump_finalizer("ts", "break");
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f9_js_continue_runs_finalizer() {
    jump_finalizer("js", "continue");
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f9_ts_continue_runs_finalizer() {
    jump_finalizer("ts", "continue");
}

fn nested_finalizers(ext: &str) {
    let source = "function run(produce,innerCleanup,outerCleanup){\n try{\n try{\n return produce();\n }finally{\n innerCleanup();\n }\n }finally{\n outerCleanup();\n }\n}";
    let f = Flow::new(ext, source);
    let returned = f.statement(source, "return produce();");
    let inner = f.call(source, "innerCleanup()");
    let outer = f.call(source, "outerCleanup()");
    f.before(returned, inner, outer);
    let terminals: Vec<_> = f
        .cfg()
        .blocks
        .values()
        .filter(|b| !f.cfg().edges.iter().any(|e| e.from == b.id))
        .map(|b| (b.id, b.statements.len()))
        .filter(|exit| f.reaches(returned, *exit, None))
        .collect();
    assert!(
        !terminals.is_empty(),
        "pending return has a final completion path"
    );
    for exit in terminals {
        f.before(returned, outer, exit);
    }
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG. Nested finalization follows inner-to-outer order on a pending
// return. This asserts path obligations, not replacement/exception value flow.
#[test]
fn f9_js_nested_finalizers_order() {
    nested_finalizers("js");
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f9_ts_nested_finalizers_order() {
    nested_finalizers("ts");
}

fn finalizer_return(ext: &str) {
    let source = "function run(work,finish){\n try{\n work();\n }finally{\n return finish();\n }\n dead();\n}";
    let f = Flow::new(ext, source);
    assert!(f.reaches(f.entry(), f.call(source, "work()"), None));
    assert!(f.reaches(f.entry(), f.call(source, "finish()"), None));
    f.unreachable(source, "dead();");
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG. A returning finalizer prevents normal continuation after try.
// The replacement return value is a separate interprocedural obligation.
#[test]
fn f9_js_returning_finalizer_stops_fallthrough() {
    finalizer_return("js");
}
// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f9_ts_returning_finalizer_stops_fallthrough() {
    finalizer_return("ts");
}

fn empty_statements(ext: &str) {
    let source =
        "function run(first,second){\n first();\n ;\n debugger;\n {\n ;\n second();\n }\n}";
    let f = Flow::new(ext, source);
    let first = f.call(source, "first()");
    let second = f.call(source, "second()");
    f.before(f.entry(), first, second);
    let calls: BTreeSet<_> = f
        .cfg()
        .operands
        .calls
        .iter()
        .map(|c| &source[c.span.start as usize..c.span.end as usize])
        .collect();
    assert_eq!(
        calls,
        BTreeSet::from(["first()", "second()"]),
        "empty/debugger/block syntax creates no invocation"
    );
    let names: Vec<_> = f
        .cfg()
        .operands
        .formals
        .iter()
        .map(|p| f.cfg().operands.operand_name(p.name).unwrap())
        .collect();
    assert_eq!(
        names,
        vec!["first", "second"],
        "source formals remain intact"
    );
    assert_eq!(
        f.cfg().operands.calls.len(),
        2,
        "no duplicated invocation facts"
    );
}
// Contract: [F22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f22)
// Layer: CFG/native operands. Empty and debugger statements preserve surrounding
// effects and do not create calls. Statement completion values remain untested.
#[test]
fn f22_js_empty_debugger_block_sequencing() {
    empty_statements("js");
}
// Contract: [F22](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f22)
// Layer: CFG/native operands; same helper and semantic subset as the paired fixture above.
#[test]
fn f22_ts_empty_debugger_block_sequencing() {
    empty_statements("ts");
}

fn logical_assignment_reference_control(ext: &str, operator: &str) {
    let source = format!(
        "function run(base,key,compute,after){{\n base()[key()] {operator} compute();\n after();\n}}"
    );
    let f = Flow::new(ext, &source);
    let base = f.call(&source, "base()");
    let key = f.call(&source, "key()");
    let rhs = f.call(&source, "compute()");
    let after = f.call(&source, "after()");
    let facts = &f.cfg().operands;
    let result_for = |text: &str| {
        let calls: Vec<_> = facts
            .calls
            .iter()
            .filter(|c| source.get(c.span.start as usize..c.span.end as usize) == Some(text))
            .collect();
        assert_eq!(
            calls.len(),
            1,
            "one written invocation fact per reference component"
        );
        calls[0].result
    };
    let element = f.native.expression(f.run, "base()[key()]");
    let reference = &facts.expressions[element.expression.0 as usize];
    assert_eq!(
        reference.kind,
        rgctl_analysis::operands::ExpressionKind::Element
    );
    assert_eq!(
        reference.inputs.slice(&facts.inputs).unwrap(),
        &[result_for("base()"), result_for("key()")],
        "computed reference retains distinct actual base and key result operands"
    );
    f.before(f.entry(), base, after);
    f.before(f.entry(), key, after);
    assert_ne!(
        key, rhs,
        "conditional RHS needs a distinct execution point from the mandatory reference evaluation"
    );
    assert!(f.reaches(key, rhs, None), "RHS evaluation is feasible");
    assert!(f.reaches(rhs, after, None), "RHS can complete normally");
    assert!(
        f.reaches(f.entry(), after, Some(rhs)),
        "short-circuit assignment skips the RHS while evaluating base and key"
    );
    // Shared mandatory anchors cannot establish intra-statement order or exact
    // execution multiplicity. The conditional RHS must still have a skip path.
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: native reference operand roles + CFG mandatory anchors and RHS skip path.
// Shared anchors do not certify intra-statement order or exact evaluation counts.
#[test]
fn f3_js_and_assignment_reference_operands_and_rhs_control() {
    logical_assignment_reference_control("js", "&&=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: native reference operand roles + CFG mandatory anchors and RHS skip path.
// Shared anchors do not certify intra-statement order or exact evaluation counts.
#[test]
fn f3_ts_and_assignment_reference_operands_and_rhs_control() {
    logical_assignment_reference_control("ts", "&&=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: native reference operand roles + CFG mandatory anchors and RHS skip path.
// Shared anchors do not certify intra-statement order or exact evaluation counts.
#[test]
fn f3_js_or_assignment_reference_operands_and_rhs_control() {
    logical_assignment_reference_control("js", "||=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: native reference operand roles + CFG mandatory anchors and RHS skip path.
// Shared anchors do not certify intra-statement order or exact evaluation counts.
#[test]
fn f3_ts_or_assignment_reference_operands_and_rhs_control() {
    logical_assignment_reference_control("ts", "||=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: native reference operand roles + CFG mandatory anchors and RHS skip path.
// Shared anchors do not certify intra-statement order or exact evaluation counts.
#[test]
fn f3_js_nullish_assignment_reference_operands_and_rhs_control() {
    logical_assignment_reference_control("js", "??=");
}

// Contract: [F3](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f3)
// Contract: [O12](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o12)
// Layer: native reference operand roles + CFG mandatory anchors and RHS skip path.
// Shared anchors do not certify intra-statement order or exact evaluation counts.
#[test]
fn f3_ts_nullish_assignment_reference_operands_and_rhs_control() {
    logical_assignment_reference_control("ts", "??=");
}

fn throwing_finalizer_handler(ext: &str) {
    let source = "function run(reason,produce,handle,after){\n try{\n try{\n return produce();\n }finally{\n throw reason;\n }\n }catch(caught){\n handle(caught);\n }\n after();\n}";
    let f = Flow::new(ext, source);
    let returned = f.statement(source, "return produce();");
    let thrown = f.statement(source, "throw reason;");
    let handler = f.call(source, "handle(caught)");
    let after = f.call(source, "after()");
    f.before(returned, thrown, handler);
    assert!(
        f.reaches(handler, after, None),
        "outer handler can complete normally after the finalizer throws"
    );
    assert!(
        !f.reaches(returned, after, Some(thrown)),
        "original return cannot bypass throwing finalizer"
    );
}

// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: throwing-finalizer CFG handler continuation; no merged-value elimination assertion.
#[test]
fn f9_js_throwing_finalizer_enters_outer_handler() {
    throwing_finalizer_handler("js");
}

// Contract: [F9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f9)
// Layer: throwing-finalizer CFG handler continuation; no merged-value elimination assertion.
#[test]
fn f9_ts_throwing_finalizer_enters_outer_handler() {
    throwing_finalizer_handler("ts");
}

fn disposal_positions(f: &Flow, callee: uuid::Uuid, after: Point) -> BTreeSet<Point> {
    let facts = &f.cfg().operands;
    let targets: Vec<_> = f
        .native
        .targets
        .iter()
        .filter(|t| t.call.caller == f.run && t.callee == callee)
        .collect();
    assert!(
        !targets.is_empty(),
        "implicit disposal has an actual source-selected native invocation"
    );
    let mut positions = BTreeSet::new();
    for target in targets {
        let call = &facts.calls[target.call.site.0 as usize];
        let mut pending = vec![call.callee];
        pending.extend(call.receiver);
        let mut expressions = BTreeSet::new();
        while let Some(value) = pending.pop() {
            if expressions.insert(value.0) {
                pending.extend(
                    facts.expressions[value.0 as usize]
                        .inputs
                        .slice(&facts.inputs)
                        .unwrap(),
                );
            }
        }
        for used in facts
            .local_uses
            .iter()
            .filter(|u| expressions.contains(&u.value.0))
        {
            let point = (used.statement.block, used.statement.index as usize);
            if f.reaches(after, point, None) {
                positions.insert(point);
            }
        }
    }
    assert!(
        !positions.is_empty(),
        "disposer execution has a CFG operand position after the return operand was evaluated"
    );
    positions
}
fn reverse_scope_disposal(async_dispose: bool) {
    let symbol = if async_dispose {
        "asyncDispose"
    } else {
        "dispose"
    };
    let prefix = if async_dispose { "async " } else { "" };
    let keyword = if async_dispose {
        "await using"
    } else {
        "using"
    };
    let source = format!(
        "function closeFirst(){{return 1;}}\nfunction closeSecond(){{return 2;}}\nfunction produce(){{return 3;}}\n{prefix}function run(){{\n {keyword} first={{[Symbol.{symbol}]:closeFirst}};\n {keyword} second={{[Symbol.{symbol}]:closeSecond}};\n return produce();\n}}"
    );
    let (_root, graph) = super::support::Graph::project(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"target":"ES2022","module":"ESNext","lib":["ES2022","ESNext.Disposable"]}}"#,
        ),
        ("case.ts", &source),
    ]);
    let native = Native::from_graph(graph);
    let run = native.function("case.ts", "function run");
    let first = native.function("case.ts", "function closeFirst");
    let second = native.function("case.ts", "function closeSecond");
    let f = Flow { native, run };
    let produced = f.call(&source, "produce()");
    let first_positions = disposal_positions(&f, first, produced);
    let second_positions = disposal_positions(&f, second, produced);
    assert_reverse_disposal(&f, produced, &first_positions, &second_positions);
    if async_dispose {
        let facts = &f.cfg().operands;
        for callee in [first, second] {
            let sites: Vec<_> = f
                .native
                .targets
                .iter()
                .filter(|t| t.call.caller == run && t.callee == callee)
                .map(|t| facts.calls[t.call.site.0 as usize].result)
                .collect();
            assert!(
                sites
                    .iter()
                    .any(|result| facts.expressions.iter().any(|e| e.kind
                        == rgctl_analysis::operands::ExpressionKind::AwaitedValue
                        && e.inputs.slice(&facts.inputs).unwrap().contains(result))),
                "async disposal retains await dependency on its actual call result"
            );
        }
    }
}
// Contract: [X4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x4)
// Actual source-selected disposer operand positions establish exit/reverse order;
// no engine lifecycle states, invented source body, or error-combination model.
#[test]
fn x4_using_reverse_disposal_after_return_operand_before_exit() {
    reverse_scope_disposal(false);
}
// Contract: [X4](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#x4)
#[test]
fn x4_await_using_reverse_disposal_and_actual_await_dependencies() {
    reverse_scope_disposal(true);
}

fn assert_reverse_disposal(
    f: &Flow,
    produced: Point,
    first_positions: &BTreeSet<Point>,
    second_positions: &BTreeSet<Point>,
) {
    assert!(!first_positions.is_empty() && !second_positions.is_empty());
    assert!(
        first_positions.is_disjoint(second_positions),
        "distinct disposer operations need distinct represented positions to certify order"
    );
    let seconds: Vec<_> = second_positions.iter().copied().collect();
    for &first in first_positions {
        assert!(
            f.reaches(produced, first, None),
            "first disposal is feasible after return-operand evaluation"
        );
        assert!(
            !f.reaches_avoiding(produced, first, &seconds),
            "every represented path to first disposal must already execute a second-disposal position"
        );
    }
    let terminals: Vec<_> = f
        .cfg()
        .blocks
        .values()
        .filter(|b| !f.cfg().edges.iter().any(|e| e.from == b.id))
        .map(|b| (b.id, b.statements.len()))
        .filter(|&p| f.reaches(produced, p, None))
        .collect();
    assert!(
        !terminals.is_empty(),
        "exit obligations need at least one reachable actual terminal"
    );
    for end in terminals {
        assert!(
            !f.reaches_avoiding(
                produced,
                end,
                &first_positions.iter().copied().collect::<Vec<_>>()
            ),
            "scope exit cannot bypass first disposal"
        );
        assert!(
            !f.reaches_avoiding(produced, end, &seconds),
            "scope exit cannot bypass second disposal"
        );
    }
}
// Contract: [G11](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g11)
// Layer: disposal-order oracle control against a real native branched CFG.
// One correct cleanup branch cannot conceal an opposite-order branch.
#[test]
fn g11_reverse_disposal_oracle_rejects_one_wrong_cleanup_branch() {
    let source = "function closeFirst(){}function closeSecond(){}function produce(){}function run(flag){produce();if(flag){closeSecond();closeFirst();}else{closeFirst();closeSecond();}}";
    let f = Flow::new("js", source);
    let produced = f.call(source, "produce()");
    let first = f.native.function("case.js", "function closeFirst");
    let second = f.native.function("case.js", "function closeSecond");
    let first = disposal_positions(&f, first, produced);
    let second = disposal_positions(&f, second, produced);
    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 2);
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert_reverse_disposal(&f, produced, &first, &second)
    }));
    assert!(
        proof.is_err(),
        "mixed cleanup order is not a valid reverse-disposal proof"
    );
}

// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
// Class evaluation visits all keys before static initialization. Source-owned
// instance initializers and method bodies are deferred until their own use.
fn class_evaluation_order(ext: &str) {
    let source = "function run(heritage,key,later,stat,block,instance,body,after){\nclass Item extends heritage(){\n[key()] = instance();\nstatic first = stat();\n[later()](){body();}\nstatic {block();}\n}\nafter();\nreturn Item;\n}";
    let f = Flow::new(ext, source);
    let heritage = f.call(source, "heritage()");
    let key = f.call(source, "key()");
    let later = f.call(source, "later()");
    let stat = f.call(source, "stat()");
    let block = f.call(source, "block()");
    let after = f.call(source, "after()");
    for (from, required, to) in [
        (f.entry(), heritage, key),
        (heritage, key, later),
        (key, later, stat),
        (later, stat, block),
        (stat, block, after),
    ] {
        f.before(from, required, to);
    }
    for deferred in ["instance()", "body()"] {
        for call in &f.cfg().operands.calls {
            assert_ne!(
                source.get(call.span.start as usize..call.span.end as usize),
                Some(deferred),
                "deferred body must not enter class-evaluation procedure"
            );
        }
    }
}
// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
// Base fields precede parameter defaults; derived fields follow successful
// super() after parameter initialization and before the next body use.
fn constructor_field_order(ext: &str, derived: bool) {
    let source = if derived {
        "class Base{}class Item extends Base{field=initialize();constructor(value=parameter()){super();body();}}"
    } else {
        "class Item{field=initialize();constructor(value=parameter()){body();}}"
    };
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "constructor(value");
    let f = Flow { native, run };
    let parameter = f.call(source, "parameter()");
    let initialize = f.call(source, "initialize()");
    let body = f.call(source, "body()");
    if derived {
        let base = f.call(source, "super()");
        f.before(f.entry(), base, initialize);
        f.before(parameter, base, initialize);
        f.before(base, initialize, body);
    } else {
        f.before(f.entry(), initialize, body);
        f.before(f.entry(), initialize, parameter);
    }
}
// Contract: [O9](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o9)
// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
#[test]
fn o9_js_class_keys_before_static_effects() {
    class_evaluation_order("js");
}
#[test]
fn o9_ts_class_keys_before_static_effects() {
    class_evaluation_order("ts");
}
// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
#[test]
fn o10_js_base_field_before_constructor_body() {
    constructor_field_order("js", false);
}
#[test]
fn o10_ts_base_field_before_constructor_body() {
    constructor_field_order("ts", false);
}
// Contract: [O10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o10)
// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
#[test]
fn o18_js_derived_field_after_super() {
    constructor_field_order("js", true);
}
#[test]
fn o18_ts_derived_field_after_super() {
    constructor_field_order("ts", true);
}

// Contract: [F17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f17)
// Contract: [F25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f25)
// Actual async break enters source close before finally; native operands retain
// the awaited close-completion dependency (transitive for sync fallback). This
// is not a claim about await microstep positions or a concrete suspension count.
fn async_abrupt_close(ext: &str, sync_fallback: bool) {
    let symbol = if sync_fallback {
        "iterator"
    } else {
        "asyncIterator"
    };
    let source = format!(
        "const source={{[Symbol.{symbol}]:function acquire(){{return {{next:function advance(){{return {{done:false,value:1}};}},return:function close(){{return {{done:true}};}}}};}}}};async function run(finalize,after){{\ntry{{\nfor await(const value of source){{\nbreak;\n}}\n}}finally{{\nfinalize();\n}}\nafter();\n}}"
    );
    let native = Native::build(ext, &source);
    let run = native.function(&format!("case.{ext}"), "function run");
    let close = native.function(&format!("case.{ext}"), "function close");
    let f = Flow { native, run };
    let broken = f.statement(&source, "break;");
    let finalized = f.call(&source, "finalize()");
    let after = f.call(&source, "after()");
    let positions = disposal_positions(&f, close, broken);
    assert!(f.reaches(broken, finalized, None));
    assert!(
        !f.reaches_avoiding(
            broken,
            finalized,
            &positions.iter().copied().collect::<Vec<_>>()
        ),
        "async break cannot skip iterator close before finally"
    );
    f.before(broken, finalized, after);
    let facts = &f.cfg().operands;
    let results: Vec<_> = f
        .native
        .targets
        .iter()
        .filter(|target| target.call.caller == run && target.callee == close)
        .map(|target| facts.calls[target.call.site.0 as usize].result)
        .collect();
    let depends_on = |expression: &rgctl_analysis::operands::ExpressionFact, result| {
        let mut pending = expression.inputs.slice(&facts.inputs).unwrap().to_vec();
        let mut seen = BTreeSet::new();
        while let Some(value) = pending.pop() {
            if value == result {
                return true;
            }
            if sync_fallback && seen.insert(value.0) {
                pending.extend(
                    facts.expressions[value.0 as usize]
                        .inputs
                        .slice(&facts.inputs)
                        .unwrap(),
                );
            }
        }
        false
    };
    assert!(
        results.iter().any(
            |&result| facts.expressions.iter().any(|expression| expression.kind
                == rgctl_analysis::operands::ExpressionKind::AwaitedValue
                && depends_on(expression, result))
        ),
        "actual close result contributes through the adapter to awaited completion"
    );
}
// Contract: [F17](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f17)
// Contract: [F25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#f25)
#[test]
fn f25_js_async_abrupt_close_before_finally() {
    async_abrupt_close("js", false);
}
#[test]
fn f25_ts_async_abrupt_close_before_finally() {
    async_abrupt_close("ts", false);
}
#[test]
fn f25_js_sync_fallback_abrupt_close_await() {
    async_abrupt_close("js", true);
}
#[test]
fn f25_ts_sync_fallback_abrupt_close_await() {
    async_abrupt_close("ts", true);
}

// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
// Valid syntax with a runtime pre-super this error. Potential base Calls may
// remain; a normal native continuation must not certify success silently.
fn presuper_this(ext: &str) {
    let source = "class Base{}class Item extends Base{constructor(){\nvoid this;\nsuper();\n}}function entry(){return new Item();}";
    let native = Native::build(ext, source);
    let run = native.function(&format!("case.{ext}"), "constructor()");
    let read = native.expression(run, "this");
    let f = Flow { native, run };
    let facts = &f.cfg().operands;
    let uses: Vec<_> = facts
        .local_uses
        .iter()
        .filter(|used| used.value == read.expression)
        .collect();
    assert!(
        !uses.is_empty(),
        "retain actual pre-super source receiver use"
    );
    assert!(uses.iter().any(|used| f.reaches(
        f.entry(),
        (used.statement.block, used.statement.index as usize),
        None
    )));
    let base = f.call(source, "super()");
    let query = f.native.origins(&[]);
    let start = source.find("this;").unwrap();
    assert!(
        !f.reaches(f.entry(), base, None)
            || super::residual_source_partitions::partial_operation(
                &f.native,
                &query,
                run,
                start,
                start + 4
            ),
        "pre-super this does not yield an unqualified successful native continuation"
    );
}
// Contract: [O18](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o18)
#[test]
fn o18_js_presuper_this_error_or_local_uncertainty() {
    presuper_this("js");
}
#[test]
fn o18_ts_presuper_this_error_or_local_uncertainty() {
    presuper_this("ts");
}
