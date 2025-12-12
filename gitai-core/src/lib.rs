use petgraph::graph::NodeIndex;
use petgraph::visit::{Dfs, Reversed};
use petgraph::Direction;
use petgraph::Graph;
use std::collections::HashMap;

pub type NodeId = String;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactResult {
    pub target: NodeId,
    pub downstream: Vec<NodeId>,
    pub upstream: Vec<NodeId>,
}

/// 依赖影响分析器（内存图）。
pub struct ImpactAnalyzer {
    graph: Graph<NodeId, ()>,
    index_map: HashMap<NodeId, NodeIndex>,
}

impl ImpactAnalyzer {
    pub fn new() -> Self {
        Self {
            graph: Graph::new(),
            index_map: HashMap::new(),
        }
    }

    /// 添加依赖边：from -> to（from 依赖 to）。
    pub fn add_dependency(&mut self, from: impl Into<NodeId>, to: impl Into<NodeId>) {
        let from = from.into();
        let to = to.into();
        let from_idx = *self
            .index_map
            .entry(from.clone())
            .or_insert_with(|| self.graph.add_node(from.clone()));
        let to_idx = *self
            .index_map
            .entry(to.clone())
            .or_insert_with(|| self.graph.add_node(to.clone()));
        self.graph.update_edge(from_idx, to_idx, ());
    }

    /// 计算某节点的上下游影响。
    pub fn impact(&self, target: &str) -> Option<ImpactResult> {
        let start = *self.index_map.get(target)?;

        let mut downstream = Vec::new();
        let mut dfs = Dfs::new(&self.graph, start);
        while let Some(nx) = dfs.next(&self.graph) {
            if nx != start {
                downstream.push(self.graph[nx].clone());
            }
        }

        let mut upstream = Vec::new();
        let mut dfs_up = Dfs::new(Reversed(&self.graph), start);
        while let Some(nx) = dfs_up.next(Reversed(&self.graph)) {
            if nx != start {
                upstream.push(self.graph[nx].clone());
            }
        }

        Some(ImpactResult {
            target: target.to_string(),
            downstream,
            upstream,
        })
    }
}

impl Default for ImpactAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_impact() {
        let mut analyzer = ImpactAnalyzer::new();
        analyzer.add_dependency("A", "B");
        analyzer.add_dependency("B", "C");
        analyzer.add_dependency("X", "A");

        let impact = analyzer.impact("A").unwrap();
        assert!(impact.downstream.contains(&"B".to_string()));
        assert!(impact.downstream.contains(&"C".to_string()));
        assert!(impact.upstream.contains(&"X".to_string()));
    }
}
