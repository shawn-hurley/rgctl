use super::*;

#[test]
fn test_typescript_plugin_language_id() {
    let plugin = TypeScriptPlugin::new().unwrap();
    assert_eq!(plugin.language_id(), "typescript");
}

#[test]
fn test_typescript_plugin_file_extensions() {
    let plugin = TypeScriptPlugin::new().unwrap();
    assert_eq!(plugin.file_extensions(), vec!["ts", "tsx"]);
}

// Contract: [B6](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b6)
// Contract: [G2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: exact ordinary declaration span, kind and ordered formal names.
#[test]
fn b6_test_extract_function() {
    let plugin = TypeScriptPlugin::new().unwrap();
    let source = b"function add(a: number, b: number): number { return a + b; }";
    let symbols = plugin
        .extract_symbols(Path::new("test.ts"), source)
        .unwrap();

    assert_eq!(symbols.len(), 1, "exact source function inventory");
    let add_fn = symbols
        .iter()
        .find(|s| s.name == "add")
        .expect("add function not found");
    assert_eq!(add_fn.symbol_type, SymbolType::Function);
    assert_eq!(
        add_fn
            .parameters
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b"]
    );
    assert_eq!(add_fn.start_byte, Some(0));
    assert_eq!(add_fn.end_byte, Some(source.len() as u32));
}

// Contract: [B21](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b21)
// Contract: [G2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: bound arrow name/kind and exact expression span.
#[test]
fn b21_test_extract_arrow_function() {
    let plugin = TypeScriptPlugin::new().unwrap();
    let source = b"const multiply = (x: number, y: number): number => x * y;";
    let symbols = plugin
        .extract_symbols(Path::new("test.ts"), source)
        .unwrap();

    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].symbol_type, SymbolType::Function);
    assert_eq!(symbols[0].name, "multiply");
    let text = std::str::from_utf8(source).unwrap();
    let expression = "(x: number, y: number): number => x * y";
    assert_eq!(
        symbols[0].start_byte,
        Some(text.find(expression).unwrap() as u32)
    );
    assert_eq!(
        symbols[0].end_byte,
        Some((text.find(expression).unwrap() + expression.len()) as u32)
    );
}

// Contract: [B21](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#b21)
// plugin extraction: exact named/anonymous callable inventory; no map callback invocation
// claim.
#[test]
fn b21_test_extract_named_arrows_distinct() {
    let plugin = TypeScriptPlugin::new().unwrap();
    let source = br#"
export function declaredAdd(a: number, b: number): number { return a + b; }
export const arrowAdd = (a: number, b: number): number => a + b;
const arrowHelper = (): number => 1;
const api = { fetchAll: async (): Promise<number> => 0 };
class C { foo = (): number => 2; }
[1].map((x) => x + 1);
"#;
    let symbols = plugin
        .extract_symbols(Path::new("arrows.ts"), source)
        .unwrap();
    let names: Vec<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Function)
        .map(|s| s.name.as_str())
        .collect();
    let ordinary = names
        .iter()
        .copied()
        .filter(|n| !n.starts_with("anonymous@L"))
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        ordinary,
        ["declaredAdd", "arrowAdd", "arrowHelper", "fetchAll", "foo"]
            .into_iter()
            .collect()
    );
    assert_eq!(
        names.len(),
        6,
        "exact callable inventory including one anonymous callback"
    );
    assert!(names.contains(&"declaredAdd"), "{names:?}");
    assert!(names.contains(&"arrowAdd"), "{names:?}");
    assert!(names.contains(&"arrowHelper"), "{names:?}");
    assert!(names.contains(&"fetchAll"), "{names:?}");
    assert!(names.contains(&"foo"), "{names:?}");
    assert!(
        names.iter().any(|n| n.starts_with("anonymous@L")),
        "callback should stay span-disambiguated anonymous: {names:?}"
    );
    // Declarations must not also emit a body-less keyword duplicate.
    let decl_dupes: Vec<_> = names
        .iter()
        .filter(|n| n.starts_with("anonymous@L"))
        .collect();
    assert_eq!(
        decl_dupes.len(),
        1,
        "only the map callback should be anonymous, got {names:?}"
    );
}

// Contract: [G1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g1)
// plugin extraction: single source declaration without keyword duplicate; no identity-under-
// edit claim.
#[test]
fn g1_test_function_declaration_has_no_anonymous_duplicate() {
    let plugin = TypeScriptPlugin::new().unwrap();
    let source = br#"
export function gamma(n: number): number {
  return n + 1;
}
"#;
    let symbols = plugin
        .extract_symbols(Path::new("gamma.ts"), source)
        .unwrap();
    let fns: Vec<_> = symbols
        .iter()
        .filter(|s| s.symbol_type == SymbolType::Function)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(fns, vec!["gamma"], "unexpected functions: {fns:?}");
}

// Contract: [O1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o1)
// Contract: [G2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: exact class kind/source span and declared fields where present.
#[test]
fn o1_test_extract_class() {
    let plugin = TypeScriptPlugin::new().unwrap();
    let source = b"class User { name: string; age: number; }";
    let symbols = plugin
        .extract_symbols(Path::new("test.ts"), source)
        .unwrap();

    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].name, "User");
    assert_eq!(symbols[0].symbol_type, SymbolType::Class);
    assert_eq!(symbols[0].start_byte, Some(0));
    assert_eq!(symbols[0].end_byte, Some(source.len() as u32));
    assert_eq!(
        symbols[0]
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        ["name", "age"].into_iter().collect()
    );
}

// Contract: [TS2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts2)
// Contract: [G2](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#g2)
// plugin extraction: exact interface span and declared field names/types; no runtime body
// claim.
#[test]
fn ts2_test_extract_interface() {
    let plugin = TypeScriptPlugin::new().unwrap();
    let source = b"interface Person { name: string; age: number; }";
    let symbols = plugin
        .extract_symbols(Path::new("test.ts"), source)
        .unwrap();

    assert_eq!(symbols.len(), 1, "exact interface inventory");
    let person_iface = symbols
        .iter()
        .find(|s| s.name == "Person")
        .expect("Person interface not found");
    assert_eq!(person_iface.symbol_type, SymbolType::Interface);
    assert_eq!(
        person_iface
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.field_type.as_deref()))
            .collect::<std::collections::BTreeSet<_>>(),
        [("name", Some("string")), ("age", Some("number"))]
            .into_iter()
            .collect()
    );
    assert_eq!(person_iface.start_byte, Some(0));
    assert_eq!(person_iface.end_byte, Some(source.len() as u32));
}

// Contract: [TS8](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts8)
// plugin extraction: enum/type-alias declaration facts; runtime initializer effects are
// separate.
#[test]
fn ts8_test_extract_enum_and_type_alias() {
    let plugin = TypeScriptPlugin::new().unwrap();
    let source = br#"
enum Status { Pending, Done }
type Id = string | number;
"#;
    let symbols = plugin
        .extract_symbols(Path::new("types.ts"), source)
        .unwrap();
    let en = symbols
        .iter()
        .find(|s| s.name == "Status" && s.symbol_type == SymbolType::Enum)
        .expect("Status enum");
    assert_eq!(
        en.fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        ["Pending", "Done"].into_iter().collect()
    );
    let alias = symbols
        .iter()
        .find(|s| s.name == "Id" && s.symbol_type == SymbolType::TypeAlias)
        .expect("Id type alias");
    assert!(
        alias
            .signature
            .as_deref()
            .is_some_and(|s| s.contains("string")),
        "alias signature: {:?}",
        alias.signature
    );
}

// Contract: [C1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#c1)
// plugin extraction: exact native caller/helper pair; downstream materialization covered
// separately.
#[test]
fn c1_test_extract_relations_calls() {
    let source = br#"
function caller(): void {
    helper();
}

function helper(): void {}
"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let path = Path::new("test.ts");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    let actual: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| r.relation_type == RelationType::Calls)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(
        actual,
        [("test.caller", "test.helper")].into_iter().collect()
    );
}

// Contract: [O1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o1)
// Contract: [O7](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o7)
// plugin extraction: exact fields and explicit constructor ownership/formals; no instance
// value-flow claim.
#[test]
fn o1_test_extract_fields_and_constructor() {
    let source = br#"
class OrderDTO {
  orderId: string;
  status: string;

  constructor(orderId: string, status: string) {
    this.orderId = orderId;
    this.status = status;
  }
}
"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let symbols = plugin
        .extract_symbols(Path::new("OrderDTO.ts"), source)
        .unwrap();
    let class = symbols
        .iter()
        .find(|s| s.name == "OrderDTO" && s.symbol_type == SymbolType::Class)
        .expect("class");
    assert_eq!(
        class
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        ["orderId", "status"].into_iter().collect()
    );
    assert_eq!(
        class
            .fields
            .iter()
            .find(|f| f.name == "orderId")
            .and_then(|f| f.field_type.as_deref()),
        Some("string")
    );
    let ctor = symbols
        .iter()
        .find(|s| {
            s.symbol_type == SymbolType::Function
                && s.metadata.get("is_constructor").and_then(|v| v.as_bool()) == Some(true)
        })
        .expect("constructor");
    assert_eq!(ctor.name, "OrderDTO");
    assert_eq!(ctor.qualified_name.as_deref(), Some("OrderDTO.<init>"));
    assert_eq!(ctor.parameters.len(), 2);
    assert_eq!(ctor.parameters[0].param_type.as_deref(), Some("string"));
    assert_eq!(ctor.parameters[1].param_type.as_deref(), Some("string"));
}

// Contract: [TS1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts1)
// Contract: [M1](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#m1)
// plugin extraction: exact per-binding type-only and runtime import facts.
#[test]
fn ts1_test_import_and_type_only() {
    let source = br#"import type { Foo } from './foo';
import { bar } from 'lodash';"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let symbols = plugin.extract_symbols(Path::new("m.ts"), source).unwrap();
    let bindings: std::collections::BTreeSet<_> = symbols
        .iter()
        .filter_map(|s| s.import_binding.as_deref())
        .filter(|b| !b.exported)
        .map(|b| {
            (
                b.local.as_ref(),
                b.module.as_deref(),
                b.imported.as_deref(),
                b.type_only,
            )
        })
        .collect();
    assert_eq!(
        bindings,
        [
            ("Foo", Some("./foo"), Some("Foo"), true),
            ("bar", Some("lodash"), Some("bar"), false),
        ]
        .into_iter()
        .collect()
    );
}

// Contract: [TS5](../../rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#ts5)
// plugin extraction: native Implements/Extends relations; final topology elsewhere.
#[test]
fn ts5_test_heritage_implements_and_interface_extends() {
    let source = br#"
interface IBase { run(): void; }
interface IDerived extends IBase { extra(): void; }
class Service implements IDerived {
  run() {}
  extra() {}
}"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let path = Path::new("h.ts");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    let owner = |name: &str| {
        let symbol = symbols.iter().find(|s| s.name == name).unwrap();
        symbol.qualified_name.as_deref().unwrap_or(&symbol.name)
    };
    let actual: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| {
            matches!(
                r.relation_type,
                RelationType::Extends | RelationType::Implements
            )
        })
        .map(|r| {
            (
                r.from.as_str(),
                r.to.as_str(),
                format!("{:?}", r.relation_type),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            (owner("Service"), "IDerived", "Implements".to_owned()),
            (owner("IDerived"), "IBase", "Extends".to_owned())
        ]
        .into_iter()
        .collect()
    );
}

#[test]
fn x3_test_decorators_annotated_with() {
    let source = br#"
@Controller('orders')
class OrdersController {
  @Get()
  list() {}
}"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let path = Path::new("d.ts");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    let class = symbols
        .iter()
        .find(|s| s.name == "OrdersController" && s.symbol_type == SymbolType::Class)
        .unwrap();
    let method = symbols
        .iter()
        .find(|s| s.name == "list" && s.symbol_type == SymbolType::Function)
        .unwrap();
    let class_owner = class.qualified_name.as_deref().unwrap_or(&class.name);
    let method_owner = method.qualified_name.as_deref().unwrap_or(&method.name);
    let actual: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| r.relation_type == RelationType::AnnotatedWith)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(
        actual,
        [(class_owner, "Controller"), (method_owner, "Get")]
            .into_iter()
            .collect()
    );
}

#[test]
fn x3_test_decorators_on_exported_class() {
    let source = br#"
@Controller('orders')
export class OrdersControllerFixture {
  @Get()
  list() {}
}"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let path = Path::new("d.ts");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    let class = symbols
        .iter()
        .find(|s| s.name == "OrdersControllerFixture" && s.symbol_type == SymbolType::Class)
        .unwrap();
    let method = symbols
        .iter()
        .find(|s| s.name == "list" && s.symbol_type == SymbolType::Function)
        .unwrap();
    let class_owner = class.qualified_name.as_deref().unwrap_or(&class.name);
    let method_owner = method.qualified_name.as_deref().unwrap_or(&method.name);
    let actual: std::collections::BTreeSet<_> = relations
        .iter()
        .filter(|r| r.relation_type == RelationType::AnnotatedWith)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(
        actual,
        [(class_owner, "Controller"), (method_owner, "Get")]
            .into_iter()
            .collect()
    );
}

#[test]
fn o1_test_method_fqn_and_instantiates() {
    let source = br#"
class OrderService {
  checkout(): void {
    const dto = new OrderDto();
    this.repo.save(dto);
  }
}
class OrderDto {}
class Repo { save(x: OrderDto): void {} }
"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let path = Path::new("s.ts");
    let symbols = plugin.extract_symbols(path, source).unwrap();
    let checkout = symbols.iter().find(|s| s.name == "checkout").unwrap();
    assert_eq!(
        checkout.qualified_name.as_deref(),
        Some("OrderService.checkout")
    );
    let relations = plugin.extract_relations(path, source, &symbols).unwrap();
    assert!(
        relations
            .iter()
            .any(|r| r.relation_type == RelationType::Instantiates && r.to == "OrderDto"),
        "expected Instantiates: {relations:?}"
    );
}

#[test]
fn nestjs_extract_all_emits_exposes_route_and_controller_tags() {
    let source = br#"
@Controller('users')
export class UsersController {
  constructor(private readonly svc: UserService) {}

  @Get(':id')
  findOne(@Param('id') id: string) {
    return this.svc.get(id);
  }
}

@Injectable()
export class UserService {
  get(id: string) { return id; }
}
"#;
    let plugin = TypeScriptPlugin::new().unwrap();
    let result = plugin
        .extract_all(Path::new("users.controller.ts"), source)
        .unwrap();
    let routes: Vec<_> = result
        .relations
        .iter()
        .filter(|r| r.relation_type == RelationType::ExposesRoute)
        .map(|r| r.to.as_str())
        .collect();
    assert_eq!(
        routes,
        vec!["GET /users/:id"],
        "expected only GET /users/:id (no false-positive from this.svc.get(id)), got {routes:?}"
    );
    let injects: Vec<_> = result
        .relations
        .iter()
        .filter(|r| r.relation_type == RelationType::Injects)
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert!(
        injects.contains(&("users.controller.UsersController", "UserService")),
        "expected Injects UsersController -> UserService, got {injects:?}"
    );
    let ctrl = result
        .symbols
        .iter()
        .find(|s| s.name == "UsersController" && s.symbol_type == SymbolType::Class)
        .expect("UsersController");
    let tags = ctrl
        .metadata
        .get("semantic_tags")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(
        tags.contains("controller"),
        "controller semantic_tags={tags:?}"
    );
    let svc = result
        .symbols
        .iter()
        .find(|s| s.name == "UserService" && s.symbol_type == SymbolType::Class)
        .expect("UserService");
    let svc_tags = svc
        .metadata
        .get("semantic_tags")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(
        svc_tags.contains("provider") || svc_tags.contains("service"),
        "service semantic_tags={svc_tags:?}"
    );
}
