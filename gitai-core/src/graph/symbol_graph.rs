use serde::{Deserialize, Serialize};

use crate::graph::SourceEdge;
use crate::graph::rust_semantic::{RustSymbolKind, RustSymbolNode};

pub const SYMBOL_GRAPH_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolEdgeKindV1 {
    Calls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolSpanV1 {
    pub start_line: u32,
    pub end_line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolNodeV1 {
    pub id: String,
    pub language: String,
    pub kind: String,
    pub name: String,
    pub file: String,
    pub span: SymbolSpanV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolEdgeV1 {
    pub from: String,
    pub to: String,
    pub kind: SymbolEdgeKindV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolGraphV1 {
    pub schema_version: u32,
    pub language: String,
    pub nodes: Vec<SymbolNodeV1>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<SymbolEdgeV1>,
}

impl SymbolNodeV1 {
    pub fn from_rust(node: &RustSymbolNode) -> Self {
        let kind = match node.kind {
            RustSymbolKind::Function => "function",
            RustSymbolKind::Method => "method",
        };
        Self {
            id: node.id.clone(),
            language: "rust".to_string(),
            kind: kind.to_string(),
            name: node.name.clone(),
            file: node.file.clone(),
            span: SymbolSpanV1 { start_line: node.span.start_line, end_line: node.span.end_line },
            container: node.container.clone(),
        }
    }
}

impl SymbolGraphV1 {
    pub fn from_rust(nodes: Vec<RustSymbolNode>, edges: Vec<SourceEdge>) -> Self {
        let nodes = nodes
            .iter()
            .map(SymbolNodeV1::from_rust)
            .collect::<Vec<_>>();
        let edges = edges
            .into_iter()
            .map(|e| SymbolEdgeV1 {
                from: e.from,
                to: e.to,
                kind: SymbolEdgeKindV1::Calls,
                confidence: None,
                resolution: None,
            })
            .collect();

        Self {
            schema_version: SYMBOL_GRAPH_SCHEMA_VERSION,
            language: "rust".to_string(),
            nodes,
            edges,
        }
    }

    pub fn from_rust_nodes(nodes: Vec<RustSymbolNode>) -> Self {
        let nodes = nodes
            .iter()
            .map(SymbolNodeV1::from_rust)
            .collect::<Vec<_>>();
        Self {
            schema_version: SYMBOL_GRAPH_SCHEMA_VERSION,
            language: "rust".to_string(),
            nodes,
            edges: Vec::new(),
        }
    }
}
