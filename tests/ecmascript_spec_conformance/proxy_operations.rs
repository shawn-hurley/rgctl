//! Distinct proxy internal-operation selectors choose the actual source trap.
use super::{builtin_hooks::hook_case, support::dual_case};

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
dual_case!(
    o30_js_get_trap_selector,
    o30_ts_get_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);function run(){return proxy.value;}",
    &[("function run", &["function getTrap"])]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
dual_case!(
    o30_js_set_trap_selector,
    o30_ts_set_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);function run(){return proxy.value=1;}",
    &[("function run", &["function setTrap"])]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
dual_case!(
    o30_js_delete_trap_selector,
    o30_ts_delete_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);function run(){return delete proxy.value;}",
    &[("function run", &["function deleteTrap"])]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    o30_js_define_trap_selector,
    o30_ts_define_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);",
    "Reflect.defineProperty(proxy,'value',{value:1})",
    "Reflect.defineProperty",
    &["function defineTrap"]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    o30_js_descriptor_trap_selector,
    o30_ts_descriptor_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);",
    "Reflect.getOwnPropertyDescriptor(proxy,'value')",
    "Reflect.getOwnPropertyDescriptor",
    &["function descriptorTrap"]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    o30_js_get_prototype_trap_selector,
    o30_ts_get_prototype_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);",
    "Reflect.getPrototypeOf(proxy)",
    "Reflect.getPrototypeOf",
    &["function prototypeTrap"]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    o30_js_set_prototype_trap_selector,
    o30_ts_set_prototype_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);",
    "Reflect.setPrototypeOf(proxy,null)",
    "Reflect.setPrototypeOf",
    &["function setPrototypeTrap"]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    o30_js_is_extensible_trap_selector,
    o30_ts_is_extensible_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);",
    "Reflect.isExtensible(proxy)",
    "Reflect.isExtensible",
    &["function extensibleTrap"]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    o30_js_prevent_extensions_trap_selector,
    o30_ts_prevent_extensions_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);",
    "Reflect.preventExtensions(proxy)",
    "Reflect.preventExtensions",
    &["function preventTrap"]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
// Contract: [I68](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i68)
hook_case!(
    o30_js_own_keys_trap_selector,
    o30_ts_own_keys_trap_selector,
    "const target={};const handler={get:function getTrap(){return 1;},set:function setTrap(){return true;},deleteProperty:function deleteTrap(){return true;},defineProperty:function defineTrap(){return true;},getOwnPropertyDescriptor:function descriptorTrap(){return {configurable:true,value:1};},getPrototypeOf:function prototypeTrap(){return null;},setPrototypeOf:function setPrototypeTrap(){return true;},isExtensible:function extensibleTrap(){return true;},preventExtensions:function preventTrap(){Object.preventExtensions(target);return true;},ownKeys:function keysTrap(){return [];},has:function hasTrap(){return true;}};const proxy=new Proxy(target,handler);",
    "Reflect.ownKeys(proxy)",
    "Reflect.ownKeys",
    &["function keysTrap"]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
dual_case!(
    o30_js_construct,
    o30_ts_construct,
    "function target(){}const handler={construct:function constructTrap(){return {};},apply:function applyTrap(){return {};}};const proxy=new Proxy(target,handler);function run(){return new proxy();}",
    &[("function run", &["function constructTrap"])]
);

// Contract: [O30](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o30)
dual_case!(
    o30_js_absent_apply_delegates,
    o30_ts_absent_apply_delegates,
    "function target(){}const proxy=new Proxy(target,{});function run(){return proxy();}",
    &[("function run", &["function target"])]
);

// Contract: [O25](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#o25)
// Contract: [I10](../../crates/rgctl-lang-javascript/SPEC_GRAPH_CONTRACT.md#i10)
// Object.values reads enumerable own getters; inherited and nonenumerable do not.
hook_case!(
    o25_js_values_own_enumerable_hook,
    o25_ts_values_own_enumerable_hook,
    "const prototype={get inherited(){return 0;}};const source={__proto__:prototype,get own(){return 1;}};Object.defineProperty(source,'hidden',{get:function hidden(){return 2;},enumerable:false});",
    "Object.values(source)",
    "Object.values",
    &["get own"]
);
