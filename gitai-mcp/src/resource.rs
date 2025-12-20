//! MCP resources support (resources/list, resources/read).

use crate::error::{McpError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Resource descriptor (as returned by `resources/list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceInfo {
    pub uri: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

/// Resource content item (as returned by `resources/read`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContent {
    pub uri: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListResourcesParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListResourcesResult {
    pub resources: Vec<ResourceInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadResourceParams {
    pub uri: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadResourceResult {
    pub contents: Vec<ResourceContent>,
}

#[derive(Debug, Clone)]
enum ResourceBody {
    Text(String),
    File { root: PathBuf, rel: PathBuf },
}

#[derive(Debug, Clone)]
struct ResourceEntry {
    info: ResourceInfo,
    body: ResourceBody,
}

/// Registry for MCP resources.
pub struct ResourceRegistry {
    entries: HashMap<String, ResourceEntry>,
}

impl ResourceRegistry {
    pub fn new() -> Self {
        Self { entries: HashMap::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn register_text(&mut self, info: ResourceInfo, text: String) -> Result<()> {
        if info.uri.trim().is_empty() {
            return Err(McpError::InvalidParams("resource uri must be non-empty".to_string()));
        }
        if self.entries.contains_key(&info.uri) {
            return Err(McpError::InvalidRequest(format!(
                "Resource '{}' already registered",
                info.uri
            )));
        }
        let body = ResourceBody::Text(text);
        self.entries
            .insert(info.uri.clone(), ResourceEntry { info, body });
        Ok(())
    }

    pub fn register_file(
        &mut self,
        info: ResourceInfo,
        root: impl Into<PathBuf>,
        rel: impl Into<PathBuf>,
    ) -> Result<()> {
        if info.uri.trim().is_empty() {
            return Err(McpError::InvalidParams("resource uri must be non-empty".to_string()));
        }
        if self.entries.contains_key(&info.uri) {
            return Err(McpError::InvalidRequest(format!(
                "Resource '{}' already registered",
                info.uri
            )));
        }
        let root = root.into();
        let rel = rel.into();
        if rel.as_os_str().is_empty() {
            return Err(McpError::InvalidParams(
                "resource file path must be non-empty".to_string(),
            ));
        }
        if rel.is_absolute() {
            return Err(McpError::InvalidParams(
                "resource file path must be relative to root".to_string(),
            ));
        }
        let body = ResourceBody::File { root, rel };
        self.entries
            .insert(info.uri.clone(), ResourceEntry { info, body });
        Ok(())
    }

    pub fn list(&self) -> Vec<ResourceInfo> {
        let mut out: Vec<ResourceInfo> = self.entries.values().map(|e| e.info.clone()).collect();
        out.sort_by(|a, b| a.uri.cmp(&b.uri));
        out
    }

    pub fn read(&self, uri: &str) -> Result<ReadResourceResult> {
        let uri = uri.trim();
        if uri.is_empty() {
            return Err(McpError::InvalidParams("uri must be non-empty".to_string()));
        }
        let entry = self
            .entries
            .get(uri)
            .ok_or_else(|| McpError::InvalidParams(format!("resource not found: {uri}")))?;

        let content = match &entry.body {
            ResourceBody::Text(text) => ResourceContent {
                uri: entry.info.uri.clone(),
                mime_type: entry.info.mime_type.clone(),
                text: Some(text.clone()),
                blob: None,
            },
            ResourceBody::File { root, rel } => {
                let path = safe_join(root, rel);
                let text = std::fs::read_to_string(&path)
                    .map_err(|e| McpError::IoError(format!("read {}: {}", path.display(), e)))?;
                ResourceContent {
                    uri: entry.info.uri.clone(),
                    mime_type: entry.info.mime_type.clone(),
                    text: Some(text),
                    blob: None,
                }
            }
        };

        Ok(ReadResourceResult { contents: vec![content] })
    }
}

impl Default for ResourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn safe_join(root: &Path, rel: &Path) -> PathBuf {
    let rel = rel
        .components()
        .filter(|c| !matches!(c, std::path::Component::ParentDir))
        .collect::<PathBuf>();
    root.join(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_and_read_text_resource() {
        let mut reg = ResourceRegistry::new();
        reg.register_text(
            ResourceInfo {
                uri: "gitai://docs/example".to_string(),
                name: "Example".to_string(),
                description: None,
                mime_type: Some("text/plain".to_string()),
            },
            "hello".to_string(),
        )
        .unwrap();

        let list = reg.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].uri, "gitai://docs/example");

        let read = reg.read("gitai://docs/example").unwrap();
        assert_eq!(read.contents.len(), 1);
        assert_eq!(read.contents[0].text.as_deref(), Some("hello"));
    }
}
