//! Program dependence graph construction from CFG and def-use facts.

use crate::cfg::{BlockId, ControlFlowGraph, Statement};
use crate::dataflow::{ReachingDefs, compute_reaching_definitions};
use crate::dominance::DominatorTree;
use crate::hash_maps::{FxHashMap, FxHashSet};
use rgctl_error::Result;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Deterministic PDG node id from block / statement position and content (no CSPRNG).
pub fn deterministic_pdg_node_id(
    block_id: BlockId,
    stmt_idx: usize,
    line: usize,
    text: &str,
) -> Uuid {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"rgctl.pdg.node.v1");
    hasher.update(&block_id.0.to_le_bytes());
    hasher.update(&(stmt_idx as u64).to_le_bytes());
    hasher.update(&(line as u64).to_le_bytes());
    hasher.update(text.as_bytes());
    let hash = hasher.finalize();
    let b = hash.as_bytes();
    Uuid::from_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15],
    ])
}

/// Identifier for a PDG node.
pub type PdgNodeId = Uuid;

/// Program dependence graph combining data and control dependencies.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ProgramDependenceGraph {
    /// PDG nodes keyed by id.
    pub nodes: HashMap<PdgNodeId, PdgNode>,
    /// Data dependence edges.
    pub data_deps: Vec<DataDependency>,
    /// Control dependence edges.
    pub control_deps: Vec<ControlDependency>,
    /// Map from CFG block to PDG node ids in that block.
    #[serde(default)]
    block_nodes: HashMap<BlockId, Vec<PdgNodeId>>,
    /// Outgoing data-dependence adjacency (rebuilt on load when empty).
    #[serde(default)]
    data_succ: HashMap<PdgNodeId, Vec<PdgNodeId>>,
    /// Statement line → PDG node ids (rebuilt on load when empty).
    #[serde(default)]
    line_nodes: HashMap<usize, Vec<PdgNodeId>>,
    #[serde(skip)]
    seen_data_edges: FxHashSet<(PdgNodeId, PdgNodeId, u32, u8)>,
    #[serde(skip)]
    var_intern: FxHashMap<String, u32>,
    #[serde(skip)]
    next_var_id: u32,
}

impl<'de> Deserialize<'de> for ProgramDependenceGraph {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Stored {
            nodes: HashMap<PdgNodeId, PdgNode>,
            data_deps: Vec<DataDependency>,
            control_deps: Vec<ControlDependency>,
            #[serde(default)]
            block_nodes: HashMap<BlockId, Vec<PdgNodeId>>,
            #[serde(default)]
            data_succ: HashMap<PdgNodeId, Vec<PdgNodeId>>,
            #[serde(default)]
            line_nodes: HashMap<usize, Vec<PdgNodeId>>,
        }
        let stored = Stored::deserialize(deserializer)?;
        Ok(Self::from_parts(
            stored.nodes,
            stored.data_deps,
            stored.control_deps,
            stored.block_nodes,
            stored.data_succ,
            stored.line_nodes,
        ))
    }
}

/// A PDG node representing one statement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdgNode {
    /// Node id.
    pub id: PdgNodeId,
    /// Underlying statement.
    pub statement: Statement,
    /// CFG block containing this statement.
    pub block: BlockId,
    /// Variables defined.
    pub defined_vars: HashSet<String>,
    /// Variables used.
    pub used_vars: HashSet<String>,
}

/// Data dependence between two statements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataDependency {
    /// Definition node.
    pub from: PdgNodeId,
    /// Use node.
    pub to: PdgNodeId,
    /// Variable linking the dependence.
    pub variable: String,
    /// Dependence classification.
    pub dep_type: DataDepType,
    /// True when the dependence crosses a CFG cycle (loop-carried).
    ///
    /// Populated when PDG is built with [`PdgBuildOptions::classify_loop_carried`].
    #[serde(default)]
    pub loop_carried: bool,
}

/// Options for PDG construction (hybrid CPG P3 tiers).
#[derive(Debug, Clone, Copy, Default)]
pub struct PdgBuildOptions {
    /// Tag data deps that participate in a CFG cycle (T1 / `--with-dfg-loops`).
    pub classify_loop_carried: bool,
}

/// Data dependence classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataDepType {
    /// True (flow) dependence: def then use.
    Flow,
    /// Anti dependence: use then def.
    Anti,
    /// Output dependence: def then def.
    Output,
}

/// Control dependence between statements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlDependency {
    /// Controlling statement.
    pub controller: PdgNodeId,
    /// Controlled statement.
    pub dependent: PdgNodeId,
}

impl ProgramDependenceGraph {
    /// Typed entry definitions corresponding to the native formal operand pool.
    /// Build an index once when joining many bindings; names and lines are not IDs.
    pub fn formal_definitions(
        &self,
    ) -> impl Iterator<Item = (crate::operands::FormalId, &PdgNode)> {
        self.nodes
            .values()
            .filter_map(|node| match node.statement.kind {
                crate::cfg::StatementKind::Parameter(id) => Some((id, node)),
                _ => None,
            })
    }

    pub(crate) fn from_parts(
        nodes: HashMap<PdgNodeId, PdgNode>,
        data_deps: Vec<DataDependency>,
        control_deps: Vec<ControlDependency>,
        block_nodes: HashMap<BlockId, Vec<PdgNodeId>>,
        data_succ: HashMap<PdgNodeId, Vec<PdgNodeId>>,
        line_nodes: HashMap<usize, Vec<PdgNodeId>>,
    ) -> Self {
        Self {
            nodes,
            data_deps,
            control_deps,
            block_nodes,
            data_succ,
            line_nodes,
            seen_data_edges: FxHashSet::default(),
            var_intern: FxHashMap::default(),
            next_var_id: 0,
        }
    }

    fn intern_var(&mut self, variable: &str) -> u32 {
        if let Some(&id) = self.var_intern.get(variable) {
            return id;
        }
        let id = self.next_var_id;
        self.next_var_id += 1;
        self.var_intern.insert(variable.to_string(), id);
        id
    }

    /// Build a PDG from a CFG and source bytes for def-use refinement.
    pub fn build(cfg: &ControlFlowGraph, source: &[u8]) -> Result<Self> {
        Self::build_with_options(cfg, source, PdgBuildOptions::default())
    }

    /// Build a PDG reusing a precomputed dominator tree.
    pub fn build_with_dominator(
        cfg: &ControlFlowGraph,
        source: &[u8],
        dom: &DominatorTree,
    ) -> Result<Self> {
        Self::build_with_dominator_options(cfg, source, dom, PdgBuildOptions::default())
    }

    /// Build with explicit tier options (loop-carried classification, …).
    pub fn build_with_options(
        cfg: &ControlFlowGraph,
        source: &[u8],
        options: PdgBuildOptions,
    ) -> Result<Self> {
        let dom = DominatorTree::build(cfg);
        Self::build_with_dominator_options(cfg, source, &dom, options)
    }

    /// Build with a precomputed dominator tree and tier options.
    pub fn build_with_dominator_options(
        cfg: &ControlFlowGraph,
        source: &[u8],
        dom: &DominatorTree,
        options: PdgBuildOptions,
    ) -> Result<Self> {
        let mut pdg = Self::default();
        pdg.create_nodes_from_cfg(cfg);
        pdg.rebuild_line_nodes();
        let _ = source;
        let reaching = compute_reaching_definitions(cfg, &pdg);
        pdg.build_data_dependencies(cfg, &reaching);
        pdg.build_control_dependencies_dominance(cfg, dom);
        if options.classify_loop_carried {
            pdg.classify_loop_carried(cfg);
        }
        Ok(pdg)
    }

    /// Mark data dependencies that close a CFG cycle (use can reach def).
    pub fn classify_loop_carried(&mut self, cfg: &ControlFlowGraph) {
        for dep in &mut self.data_deps {
            let Some(from_node) = self.nodes.get(&dep.from) else {
                continue;
            };
            let Some(to_node) = self.nodes.get(&dep.to) else {
                continue;
            };
            dep.loop_carried = cfg_block_can_reach(cfg, to_node.block, from_node.block);
        }
    }

    /// Ensure adjacency index exists (no-op when already built).
    pub fn ensure_data_succ(&mut self) {
        if !self.data_succ.is_empty() || self.data_deps.is_empty() {
            return;
        }
        self.rebuild_data_succ();
    }

    /// Rebuild in-memory indexes after bincode/JSON deserialization.
    pub fn restore_derived_indexes(&mut self) {
        self.rebuild_block_nodes();
        self.rebuild_data_succ();
        self.rebuild_line_nodes();
        self.seen_data_edges.clear();
    }

    fn rebuild_block_nodes(&mut self) {
        self.block_nodes.clear();
        for node in self.nodes.values() {
            self.block_nodes
                .entry(node.block)
                .or_default()
                .push(node.id);
        }
    }

    fn rebuild_line_nodes(&mut self) {
        self.line_nodes.clear();
        for node in self.nodes.values() {
            self.line_nodes
                .entry(node.statement.line)
                .or_default()
                .push(node.id);
        }
    }

    /// PDG nodes whose statement is on `line`.
    pub fn nodes_at_line(&self, line: usize) -> &[PdgNodeId] {
        self.line_nodes
            .get(&line)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    fn rebuild_data_succ(&mut self) {
        self.data_succ.clear();
        for dep in &self.data_deps {
            self.data_succ.entry(dep.from).or_default().push(dep.to);
        }
    }

    /// Build outgoing data-dependence adjacency (for taint / traversal).
    pub fn data_succ_map(&self) -> HashMap<PdgNodeId, Vec<PdgNodeId>> {
        if !self.data_succ.is_empty() {
            return self.data_succ.clone();
        }
        let mut map: HashMap<PdgNodeId, Vec<PdgNodeId>> = HashMap::new();
        for dep in &self.data_deps {
            map.entry(dep.from).or_default().push(dep.to);
        }
        map
    }

    fn create_nodes_from_cfg(&mut self, cfg: &ControlFlowGraph) {
        for block in cfg.blocks.values() {
            for (stmt_idx, stmt) in block.statements.iter().enumerate() {
                let id = deterministic_pdg_node_id(block.id, stmt_idx, stmt.line, &stmt.text);
                let node = PdgNode {
                    id,
                    statement: stmt.clone(),
                    block: block.id,
                    defined_vars: stmt.defined_vars.iter().map(|d| d.name()).collect(),
                    used_vars: stmt.used_vars.iter().cloned().collect(),
                };
                self.block_nodes.entry(block.id).or_default().push(id);
                self.nodes.insert(id, node);
            }
        }
    }

    fn build_data_dependencies(&mut self, cfg: &ControlFlowGraph, reaching: &ReachingDefs) {
        let mut blocks: Vec<_> = cfg.blocks.keys().copied().collect();
        blocks.sort_unstable();
        for block in blocks {
            let mut current: FxHashMap<u32, Vec<PdgNodeId>> = FxHashMap::default();
            let mut readers: FxHashMap<u32, Vec<PdgNodeId>> = FxHashMap::default();
            for definition in reaching.in_definitions(block) {
                current
                    .entry(definition.var_id)
                    .or_default()
                    .push(definition.pdg_node);
            }
            let statements = self.block_nodes.get(&block).cloned().unwrap_or_default();
            for statement in statements {
                let Some(node) = self.nodes.get(&statement) else {
                    continue;
                };
                let mut used: Vec<_> = node.used_vars.iter().cloned().collect();
                let mut defined: Vec<_> = node.defined_vars.iter().cloned().collect();
                used.sort_unstable();
                defined.sort_unstable();
                // Reads precede writes within a compound assignment. A later
                // definite local store kills earlier same-block definitions.
                for variable in &used {
                    let Some(id) = reaching.catalog.var_id_of(variable) else {
                        continue;
                    };
                    for &producer in current.get(&id).into_iter().flatten() {
                        self.push_data_dep(producer, statement, variable, DataDepType::Flow);
                    }
                    readers.entry(id).or_default().push(statement);
                }
                for variable in &defined {
                    let Some(id) = reaching.catalog.var_id_of(variable) else {
                        continue;
                    };
                    for &producer in current.get(&id).into_iter().flatten() {
                        self.push_data_dep(producer, statement, variable, DataDepType::Output);
                    }
                    if let Some(reads) = readers.get_mut(&id) {
                        for &reader in reads.iter() {
                            self.push_data_dep(reader, statement, variable, DataDepType::Anti);
                        }
                        reads.clear();
                    }
                    let producers = current.entry(id).or_default();
                    producers.clear();
                    producers.push(statement);
                }
            }
        }
    }

    fn push_data_dep(
        &mut self,
        from: PdgNodeId,
        to: PdgNodeId,
        variable: &str,
        dep_type: DataDepType,
    ) {
        if from == to {
            return;
        }
        let var_id = self.intern_var(variable);
        let key = (from, to, var_id, dep_type as u8);
        if !self.seen_data_edges.insert(key) {
            return;
        }
        self.data_deps.push(DataDependency {
            from,
            to,
            variable: variable.to_string(),
            dep_type,
            loop_carried: false,
        });
        self.data_succ.entry(from).or_default().push(to);
    }

    /// A branch controls the nodes along each successor's postdominator chain
    /// up to the branch's immediate postdominator. Forward dominance frontiers
    /// describe joins, not the control dependence of their predecessor arms.
    fn build_control_dependencies_dominance(
        &mut self,
        cfg: &ControlFlowGraph,
        _dom_tree: &DominatorTree,
    ) {
        let post = ImmediatePostdominators::build(cfg);
        let mut seen = FxHashSet::default();
        for (from, &block) in post.blocks.iter().enumerate() {
            if cfg.successors(block).len() < 2 {
                continue;
            }
            let Some(controller) = self.block_nodes.get(&block).and_then(|ids| {
                ids.iter()
                    .rev()
                    .copied()
                    .find(|id| {
                        self.nodes.get(id).is_some_and(|node| {
                            node.statement.kind == crate::cfg::StatementKind::Branch
                        })
                    })
                    .or_else(|| ids.last().copied())
            }) else {
                continue;
            };
            let Some(stop) = post.parent[from] else {
                continue;
            };
            for &successor in cfg.successors(block) {
                let Some(&start) = post.index.get(&successor) else {
                    continue;
                };
                let mut runner = start;
                for _ in 0..=post.blocks.len() {
                    if runner == stop || runner == post.blocks.len() {
                        break;
                    }
                    if let Some(nodes) = self.block_nodes.get(&post.blocks[runner]) {
                        for &dependent in nodes {
                            if dependent != controller && seen.insert((controller, dependent)) {
                                self.control_deps.push(ControlDependency {
                                    controller,
                                    dependent,
                                });
                            }
                        }
                    }
                    let Some(next) = post.parent[runner] else {
                        break;
                    };
                    if next == runner {
                        break;
                    }
                    runner = next;
                }
            }
        }
    }

    /// Find a PDG node by block and statement line.
    pub fn find_node_by_block_and_line(&self, block: BlockId, line: usize) -> Option<&PdgNode> {
        self.block_nodes.get(&block).and_then(|ids| {
            ids.iter().find_map(|id| {
                let node = &self.nodes[id];
                if node.statement.line == line {
                    Some(node)
                } else {
                    None
                }
            })
        })
    }

    /// Find a PDG node by block and statement index within that block ($O(1)$).
    pub fn find_node_by_block_and_index(&self, block: BlockId, index: usize) -> Option<&PdgNode> {
        self.block_nodes
            .get(&block)
            .and_then(|ids| ids.get(index).map(|id| &self.nodes[id]))
    }

    /// Upstream definition nodes for a variable.
    pub fn get_dependencies(&self, var: &str) -> Vec<PdgNodeId> {
        self.data_deps
            .iter()
            .filter(|dep| dep.variable == var)
            .map(|dep| dep.from)
            .collect()
    }

    /// Downstream nodes depending on `node_id`.
    pub fn get_dependents(&self, node_id: PdgNodeId) -> Vec<PdgNodeId> {
        if !self.data_succ.is_empty() {
            return self.data_succ.get(&node_id).cloned().unwrap_or_default();
        }
        self.data_deps
            .iter()
            .filter(|dep| dep.from == node_id)
            .map(|dep| dep.to)
            .collect()
    }

    /// Maximum forward data-flow depth from statements that use `symbol_name`.
    pub fn data_flow_depth_for_symbol(&self, symbol_name: &str) -> usize {
        let seeds: Vec<PdgNodeId> = self
            .nodes
            .values()
            .filter(|n| n.used_vars.contains(symbol_name))
            .map(|n| n.id)
            .collect();
        if seeds.is_empty() {
            return 0;
        }

        let has_succ = !self.data_succ.is_empty();

        let mut max_depth = 0usize;
        for seed in seeds {
            let mut queue = std::collections::VecDeque::from([(seed, 0usize)]);
            let mut visited = HashSet::new();
            while let Some((node, depth)) = queue.pop_front() {
                if !visited.insert(node) {
                    continue;
                }
                max_depth = max_depth.max(depth);
                if has_succ {
                    if let Some(next) = self.data_succ.get(&node) {
                        for &child in next {
                            queue.push_back((child, depth + 1));
                        }
                    }
                } else {
                    for dep in self.data_deps.iter().filter(|d| d.from == node) {
                        queue.push_back((dep.to, depth + 1));
                    }
                }
            }
        }
        max_depth
    }
}

/// Dense reverse-CFG CHK index. The extra root joins actual terminal blocks;
/// no CFG statements, edges, or completion paths are fabricated or cloned.
struct ImmediatePostdominators {
    blocks: Vec<BlockId>,
    index: FxHashMap<BlockId, usize>,
    parent: Vec<Option<usize>>,
}
impl ImmediatePostdominators {
    fn build(cfg: &ControlFlowGraph) -> Self {
        let mut blocks: Vec<_> = cfg.blocks.keys().copied().collect();
        blocks.sort_unstable();
        let count = blocks.len();
        let root = count;
        let index: FxHashMap<_, _> = blocks.iter().enumerate().map(|(i, &b)| (b, i)).collect();
        let exits: FxHashSet<_> = cfg.exits.iter().copied().collect();
        let mut reverse = vec![Vec::new(); count + 1];
        let mut incoming = vec![Vec::new(); count + 1];
        for (i, &block) in blocks.iter().enumerate() {
            for &successor in cfg.successors(block) {
                if let Some(&j) = index.get(&successor) {
                    reverse[j].push(i);
                    incoming[i].push(j);
                }
            }
            if cfg.successors(block).is_empty() || exits.contains(&block) {
                reverse[root].push(i);
                incoming[i].push(root);
            }
        }
        let mut seen = vec![false; count + 1];
        let mut order = Vec::with_capacity(count + 1);
        let mut pending = vec![(root, 0usize)];
        seen[root] = true;
        while let Some((node, offset)) = pending.last_mut() {
            if let Some(&next) = reverse[*node].get(*offset) {
                *offset += 1;
                if !seen[next] {
                    seen[next] = true;
                    pending.push((next, 0));
                }
            } else {
                order.push(*node);
                pending.pop();
            }
        }
        order.reverse();
        let mut rank = vec![usize::MAX; count + 1];
        for (i, &node) in order.iter().enumerate() {
            rank[node] = i;
        }
        let mut parents = vec![usize::MAX; count + 1];
        parents[root] = root;
        let mut changed = true;
        while changed {
            changed = false;
            for &node in order.iter().skip(1) {
                let mut next = None;
                for &predecessor in &incoming[node] {
                    if parents[predecessor] == usize::MAX {
                        continue;
                    }
                    next = Some(match next {
                        None => predecessor,
                        Some(mut left) => {
                            let mut right = predecessor;
                            while left != right {
                                while rank[left] > rank[right] {
                                    left = parents[left];
                                }
                                while rank[right] > rank[left] {
                                    right = parents[right];
                                }
                            }
                            left
                        }
                    });
                }
                if let Some(next) = next
                    && parents[node] != next
                {
                    parents[node] = next;
                    changed = true;
                }
            }
        }
        Self {
            blocks,
            index,
            parent: parents
                .into_iter()
                .map(|p| (p != usize::MAX).then_some(p))
                .collect(),
        }
    }
}

/// True if `from` can reach `to` following CFG successors (including trivial `from == to`).
fn cfg_block_can_reach(cfg: &ControlFlowGraph, from: BlockId, to: BlockId) -> bool {
    if from == to {
        return true;
    }
    let mut seen = HashSet::new();
    let mut stack = vec![from];
    while let Some(b) = stack.pop() {
        if !seen.insert(b) {
            continue;
        }
        if b == to {
            return true;
        }
        for &succ in cfg.successors(b) {
            stack.push(succ);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfg_builder::build_cfg_for_function;

    #[test]
    fn test_pdg_bincode_roundtrip() {
        let code = "fn add(a: i32, b: i32) -> i32 { a + b }";
        let cfg = build_cfg_for_function("rust", code, "add").unwrap();
        let pdg = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();
        let bytes = bincode::serialize(&pdg).unwrap();
        let _: ProgramDependenceGraph = bincode::deserialize(&bytes).unwrap();
    }

    #[test]
    fn test_pdg_build_is_deterministic() {
        let code = r#"
fn example(a: i32) -> i32 {
    let x = a + 1;
    let y = x * 2;
    y
}
"#;
        let cfg = build_cfg_for_function("rust", code, "example").unwrap();
        let pdg1 = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();
        let pdg2 = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();

        let mut ids1: Vec<_> = pdg1.nodes.keys().copied().collect();
        let mut ids2: Vec<_> = pdg2.nodes.keys().copied().collect();
        ids1.sort();
        ids2.sort();
        assert_eq!(ids1, ids2, "PdgNodeIds must match across builds");

        let mut deps1: Vec<_> = pdg1
            .data_deps
            .iter()
            .map(|d| (d.from, d.to, d.variable.clone(), d.dep_type as u8))
            .collect();
        let mut deps2: Vec<_> = pdg2
            .data_deps
            .iter()
            .map(|d| (d.from, d.to, d.variable.clone(), d.dep_type as u8))
            .collect();
        deps1.sort();
        deps2.sort();
        assert_eq!(deps1, deps2);

        let mut ctrl1: Vec<_> = pdg1
            .control_deps
            .iter()
            .map(|c| (c.controller, c.dependent))
            .collect();
        let mut ctrl2: Vec<_> = pdg2
            .control_deps
            .iter()
            .map(|c| (c.controller, c.dependent))
            .collect();
        ctrl1.sort();
        ctrl2.sort();
        assert_eq!(ctrl1, ctrl2);
    }

    #[test]
    fn test_pdg_data_dependency() {
        let code = r#"
fn example(a: i32) -> i32 {
    let x = a + 1;
    let y = x * 2;
    y
}
"#;
        let cfg = build_cfg_for_function("rust", code, "example").unwrap();
        let pdg = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();

        let y_node = pdg
            .nodes
            .values()
            .find(|n| n.defined_vars.contains("y"))
            .expect("y node");

        let dep = pdg
            .data_deps
            .iter()
            .find(|d| d.to == y_node.id && d.variable == "x");
        assert!(
            dep.is_some(),
            "expected flow dep on x, deps: {:?}",
            pdg.data_deps
        );
    }

    #[test]
    fn test_get_dependencies() {
        let code = "fn f(a: i32) { let x = a; let y = x; }";
        let cfg = build_cfg_for_function("rust", code, "f").unwrap();
        let pdg = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();
        let deps = pdg.get_dependents(
            pdg.nodes
                .values()
                .find(|n| n.defined_vars.contains("x"))
                .unwrap()
                .id,
        );
        assert!(!deps.is_empty());
    }

    #[test]
    fn test_data_flow_depth_uses_data_succ() {
        let code = r#"
fn chain(a: i32) -> i32 {
    let x = a + 1;
    let y = x + 1;
    let z = y + 1;
    z
}
"#;
        let cfg = build_cfg_for_function("rust", code, "chain").unwrap();
        let pdg = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();
        assert!(!pdg.data_succ.is_empty());
        assert!(pdg.data_flow_depth_for_symbol("a") >= 2);

        let mut reloaded: ProgramDependenceGraph =
            bincode::deserialize(&bincode::serialize(&pdg).expect("serialize pdg"))
                .expect("deserialize pdg");
        reloaded.data_succ.clear();
        assert!(pdg.data_flow_depth_for_symbol("a") >= 2);
        assert!(reloaded.data_flow_depth_for_symbol("a") >= 2);
    }

    #[test]
    fn test_loop_carried_classification() {
        let code = r#"
fn sum(n: i32) -> i32 {
    let mut acc = 0;
    let mut i = 0;
    while i < n {
        acc = acc + i;
        i = i + 1;
    }
    acc
}
"#;
        let cfg = build_cfg_for_function("rust", code, "sum").unwrap();
        let pdg = ProgramDependenceGraph::build_with_options(
            &cfg,
            code.as_bytes(),
            PdgBuildOptions {
                classify_loop_carried: true,
            },
        )
        .unwrap();
        let carried = pdg.data_deps.iter().filter(|d| d.loop_carried).count();
        assert!(
            carried > 0,
            "expected at least one loop-carried dep, deps={:?}",
            pdg.data_deps
        );
        let independent = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();
        assert!(independent.data_deps.iter().all(|d| !d.loop_carried));
    }

    #[test]
    fn test_guard_clause_control_deps_cover_true_and_fallthrough() {
        let code = r#"
fn guard(flag: bool, a: i32, b: i32) -> i32 {
    if flag {
        return a;
    }
    return b;
}
"#;
        let cfg = build_cfg_for_function("rust", code, "guard").unwrap();
        let pdg = ProgramDependenceGraph::build(&cfg, code.as_bytes()).unwrap();

        let branch = pdg
            .nodes
            .values()
            .find(|n| {
                n.statement.kind == crate::cfg::StatementKind::Branch
                    && n.statement.text.contains("flag")
            })
            .expect("branch on flag");
        let ret_a = pdg
            .nodes
            .values()
            .find(|n| {
                n.statement.kind == crate::cfg::StatementKind::Return
                    && n.statement.text.contains('a')
            })
            .expect("return a");
        let ret_b = pdg
            .nodes
            .values()
            .find(|n| {
                n.statement.kind == crate::cfg::StatementKind::Return
                    && n.statement.text.contains('b')
            })
            .expect("return b");
        let from_flag: Vec<_> = pdg
            .control_deps
            .iter()
            .filter(|c| c.controller == branch.id)
            .collect();
        assert!(
            from_flag.iter().any(|c| c.dependent == ret_a.id),
            "expected control dep flag → return a, deps={from_flag:?}"
        );
        assert!(
            from_flag.iter().any(|c| c.dependent == ret_b.id),
            "expected control dep flag → fallthrough b, deps={from_flag:?}"
        );
        assert!(
            from_flag.len() >= 2,
            "expected ≥2 control deps from flag, got {}",
            from_flag.len()
        );

        let slicer = crate::slicing::BackwardSlicer::new(&pdg, &cfg);
        let slice = slicer
            .slice(crate::slicing::SliceCriterion {
                variable: "b".into(),
                line: ret_b.statement.line,
            })
            .expect("backward slice");
        let texts: Vec<_> = slice
            .statements
            .iter()
            .filter_map(|id| pdg.nodes.get(id).map(|n| n.statement.text.as_str()))
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("flag")),
            "backward slice from fallthrough must include flag, got {texts:?}"
        );
    }
}
