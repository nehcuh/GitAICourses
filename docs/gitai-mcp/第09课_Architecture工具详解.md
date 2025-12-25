# 第09课: Architecture 工具详解

> **目标**：深入理解 `architecture` 工具的实现，掌握架构分析和依赖图生成

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 掌握依赖图的生成算法
- ✅ 理解影响分析 (Impact Analysis) 的原理
- ✅ 掌握代码架构的可视化展示
- ✅ 理解增量分析和变更影响

---

## 🏗️ 架构分析基础

### 什么是架构分析？

**架构分析** 是分析代码结构和依赖关系的过程，包括：
1. **依赖图**：文件/模块之间的依赖关系
2. **调用图**：函数/方法之间的调用关系
3. **数据流**：数据在系统中的流动路径
4. **影响分析**：代码变更的影响范围

### 应用场景

- **重构规划**：了解重构的影响范围
- **代码审查**：检查代码架构是否合理
- **依赖管理**：检测循环依赖
- **变更评估**：评估变更的影响

---

## 📊 依赖图生成算法

### 1. 语言检测

```rust
use std::path::Path;

pub fn detect_language(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?;
    
    match ext.to_lowercase().as_str() {
        "rs" => Some("rust".to_string()),
        "py" => Some("python".to_string()),
        "js" => Some("javascript".to_string()),
        "ts" => Some("typescript".to_string()),
        "java" => Some("java".to_string()),
        "go" => Some("go".to_string()),
        _ => None,
    }
}
```

### 2. AST 解析和依赖提取

```rust
use gitai_core::graph::ImpactAnalyzer;
use gitai_core::graph::build_analyzer;

pub fn extract_dependencies(code: &str, language: &str) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
    // 使用 ImpactAnalyzer 提取依赖
    let analyzer = build_analyzer(language).await?;
    
    let graph = analyzer.analyze_code(code).await?;
    let edges = graph.edges;
    
    // 转换为依赖对
    let dependencies = edges.iter()
        .map(|edge| (edge.from.clone(), edge.to.clone()))
        .collect();
    
    Ok(dependencies)
}
```

### 3. 依赖图构建

```rust
use std::collections::{HashMap, HashSet};

pub struct DependencyGraph {
    nodes: HashSet<String>,
    edges: Vec<(String, String)>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self {
            nodes: HashSet::new(),
            edges: Vec::new(),
        }
    }
    
    pub fn add_edge(&mut self, from: String, to: String) {
        self.nodes.insert(from.clone());
        self.nodes.insert(to.clone());
        self.edges.push((from, to));
    }
    
    pub fn add_edges(&mut self, edges: Vec<(String, String)>) {
        for (from, to) in edges {
            self.add_edge(from, to);
        }
    }
    
    pub fn find_circular_dependencies(&self) -> Vec<Vec<String>> {
        // 使用 DFS 检测循环依赖
        let mut cycles = Vec::new();
        let mut visited = HashSet::new();
        let mut visiting = HashSet::new();
        let mut path = Vec::new();
        
        for node in &self.nodes {
            if !visited.contains(node) {
                self.dfs(node, &mut visited, &mut visiting, &mut path, &mut cycles);
            }
        }
        
        cycles
    }
    
    fn dfs(&self, node: &str, visited: &mut HashSet<String>, visiting: &mut HashSet<String>, path: &mut Vec<String>, cycles: &mut Vec<Vec<String>>>) {
        if visiting.contains(node) {
            // 找到循环依赖
            let cycle_start = path.iter().position(|n| n == node).unwrap();
            let cycle = path[cycle_start..].to_vec();
            cycle.push(node.to_string());
            cycles.push(cycle);
            return;
        }
        
        if visited.contains(node) {
            return;
        }
        
        visiting.insert(node.to_string());
        path.push(node.to_string());
        
        for (from, to) in &self.edges {
            if from == node {
                self.dfs(to, visited, visiting, path, cycles);
            }
        }
        
        visiting.remove(node);
        visited.insert(node.to_string());
        path.pop();
    }
}
```

---

## 🔍 影响分析 (Impact Analysis)

### 1. 基础影响分析

```rust
use gitai_core::graph::ImpactResult;
use gitai_core::graph::build_analyzer;

pub fn analyze_impact(
    root: &Path,
    changed_files: &[String],
    target: &str,
) -> Result<ImpactResult, Box<dyn std::error::Error>> {
    let language = detect_language(Path::new(target))
        .ok_or_else(|| "Failed to detect language")?;
    
    let analyzer = build_analyzer(&language).await?;
    
    let result = analyzer.analyze_impact(
        root.to_str(),
        changed_files,
        target,
    ).await?;
    
    Ok(result)
}
```

### 2. 增量影响分析

```rust
pub fn analyze_incremental_impact(
    root: &Path,
    base_commit: &str,
    head_commit: &str,
    target: &str,
) -> Result<ImpactResult, Box<dyn std::error::Error>> {
    // 1. 获取变更的文件
    let changed_files = get_changed_files(root, base_commit, head_commit).await?;
    
    // 2. 分析影响
    let result = analyze_impact(root, &changed_files, target)?;
    
    Ok(result)
}

async fn get_changed_files(
    root: &Path,
    base: &str,
    head: &str,
) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    // 使用 gitai-core 的 discover_git_changes
    let files = gitai_core::graph::discovery::discover_git_changes(root.to_str()).await?;
    
    // 筛选出在 base 和 head 之间变更的文件
    let changed_files = files.into_iter()
        .filter(|file| {
            // 简化的逻辑：实际实现需要检查文件是否在两个 commit 之间变更
            true
        })
        .collect();
    
    Ok(changed_files)
}
```

---

## 🌐 可视化展示

### Mermaid 图表生成

```rust
pub struct MermaidGraphBuilder {
    nodes: Vec<String>,
    edges: Vec<(String, String)>,
}

impl MermaidGraphBuilder {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }
    
    pub fn add_node(&mut self, node: String) {
        self.nodes.push(node);
    }
    
    pub fn add_edge(&mut self, from: String, to: String) {
        self.edges.push((from, to));
        if !self.nodes.contains(&from) {
            self.nodes.push(from);
        }
        if !self.nodes.contains(&to) {
            self.nodes.push(to);
        }
    }
    
    pub fn build(&self, direction: &str) -> String {
        let mut mermaid = format!("graph {}\n", direction);
        
        for (from, to) in &self.edges {
            mermaid.push(&format!("  {} --> {}\n", from, to));
        }
        
        mermaid.trim().to_string()
    }
}
```

### 静态资源生成

```rust
use std::io::Write;

pub fn generate_svg(edges: &[(String, String)], nodes: &[String]) -> Result<String, Box<dyn std::error::Error>> {
    let mut svg = String::new();
    
    // SVG 头
    svg.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"800\" height=\"600\">\n");
    
    // 边
    for (from, to) in edges {
        let from_x = get_node_x(from, nodes);
        let from_y = get_node_y(from, nodes);
        let to_x = get_node_x(to, nodes);
        let to_y = get_node_y(to, nodes);
        
        svg.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"black\" marker-end=\"url(#arrow)\"/>\n",
            from_x, from_y, to_x, to_y
        ));
    }
    
    // 节点
    for node in nodes {
        let x = get_node_x(node, nodes);
        let y = get_node_y(node, nodes);
        
        svg.push_str(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"120\" height=\"40\" fill=\"lightblue\" stroke=\"black\" rx=\"5\"/>\n",
            x - 60, y - 20
        ));
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-family=\"Arial\">{}</text>\n",
            x, y + 10, node
        ));
    }
    
    // SVG 尾
    svg.push_str("</svg>\n");
    
    Ok(svg)
}

fn get_node_x(node: &str, nodes: &[String]) -> i32 {
    let idx = nodes.iter().position(|n| n == node).unwrap_or(0);
    let cols = (nodes.len() as f32).sqrt().ceil() as i32;
    let x = (idx % cols) * 180 + 100;
    x
}

fn get_node_y(node: &str, nodes: &[String]) -> i32 {
    let idx = nodes.iter().position(|n| n == node).unwrap_or(0);
    let cols = (nodes.len() as f32).sqrt().ceil() as i32;
    let y = (idx / cols) * 90 + 50;
    y
}
```

---

## 🛠️ Architecture Tool 实现

### Tool 定义

```rust
use gitai_mcp::tool::{Tool, ToolError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize)]
struct ArchitectureInput {
    root: String,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    changed_files: Vec<String>,
    #[serde(default = "false")]
    auto_discover: bool,
}

#[derive(Serialize)]
struct ArchitectureOutput {
    summary: String,
    auto_warnings: Vec<String>,
    granularity: String,
    impacts: Vec<Impact>,
    symbol_graph: Option<Value>,
    target: String,
}

#[derive(Serialize)]
struct Impact {
    upstream: Vec<String>,
    target: String,
    downstream: Vec<String>,
}

pub struct ArchitectureTool {
    analyzer: Arc<gitai_core::graph::ImpactAnalyzer>,
}

impl ArchitectureTool {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        // 使用 gitai-core 的 ImpactAnalyzer
        let analyzer = gitai_core::graph::build_analyzer("rust").await?;
        Ok(Self { analyzer })
    }
}

#[async_trait]
impl Tool for ArchitectureTool {
    fn name(&self) -> &str {
        "architecture"
    }

    fn description(&self) -> &str {
        "Analyzes code architecture and generates dependency graphs"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "root": {
                    "type": "string",
                    "description": "Root directory of the project"
                },
                "target": {
                    "type": "string",
                    "description": "Target file/module to analyze"
                },
                "changed_files": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Changed files (for incremental analysis)"
                },
                "auto_discover": {
                    "type": "boolean",
                    "description": "Auto-discover changed files using git"
                }
            },
            "required": ["root"]
        })
    }

    async fn execute(&self, input: Value) -> Result<Value, ToolError> {
        // 1. 反序列化输入
        let args: ArchitectureInput = serde_json::from_value(input)
            .map_err(|e| ToolError::InvalidInput(e.to_string()))?;

        let root = std::path::Path::new(&args.root);
        let target = args.target.clone().unwrap_or_else(|| "src/main.rs".to_string());

        // 2. 如果自动发现，获取变更的文件
        let changed_files = if args.auto_discover {
            self.discover_changed_files(&root).await?
        } else {
            args.changed_files.clone()
        };

        // 3. 分析影响
        let impact_result = self.analyzer.analyze_impact(
            root.to_str(),
            &changed_files,
            &target,
        ).await
            .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;

        // 4. 生成图表
        let graph = self.generate_graph(&root, &changed_files).await?;

        // 5. 构建输出
        let output = ArchitectureOutput {
            summary: self.build_summary(&impact_result, &changed_files),
            auto_warnings: graph.warnings.clone(),
            granularity: "file".to_string(),
            impacts: self.build_impacts(&impact_result),
            symbol_graph: None, // 可选：符号图
            target: target.clone(),
        };

        Ok(serde_json::to_value(output).unwrap())
    }

    async fn discover_changed_files(&self, root: &Path) -> Result<Vec<String>, ToolError> {
        // 使用 gitai-core 的 discover_git_changes
        let files = gitai_core::graph::discovery::discover_git_changes(root.to_str()).await
            .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;

        Ok(files)
    }

    async fn generate_graph(&self, root: &Path, files: &[String]) -> Result<gitai_core::graph::SourceGraph, ToolError> {
        // 使用 gitai-core 的 ImpactAnalyzer 生成图表
        let mut edges = Vec::new();
        
        for file in files {
            let file_path = root.join(file);
            if file_path.exists() {
                let code = tokio::fs::read_to_string(&file_path).await
                    .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;
                
                let graph = self.analyzer.analyze_code(&code).await
                    .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;
                
                edges.extend(graph.edges);
            }
        }

        Ok(gitai_core::graph::SourceGraph {
            edges,
        })
    }

    fn build_summary(&self, impact: &gitai_core::graph::ImpactResult, files: &[String]) -> String {
        format!(
            "架构影响分析（architecture_summary）\n\
            目标: {}\n\
            root: {}\n\
            自动发现: {}\n\
            变更来源: 参数 changed_files（{} 个）\n\
            分析节点: {}（展示 {}）\n\n\
            • {} \n\
              依赖（transitive）: {} -> {} \n\
              被依赖（transitive）: {} -> -\n\n\
            自动发现统计: total_files={}, limit={}, truncated={}\n\
            预算: max_file_bytes={}, max_total_bytes={}, max_parse_ms={}\n\
            消耗: parsed_files={}, skipped_large_files={}, total_bytes={}, elapsed_ms={}\n\
            语言分布: {}\n\
            Top 目录: {}",
            impact.target,
            impact.root,
            files.len(),
            impact.impacts.len(),
            impact.impacts.len(),
            impact.target,
            impact.upstream.len(),
            impact.downstream.len(),
            impact.impacts.iter()
                .map(|i| format!("{}: 依赖 {} 个，被依赖 {} 个", i.target, i.upstream.len(), i.downstream.len()))
                .collect::<Vec<_>>()
                .join("\n• "),
            impact.stats.total_files,
            impact.stats.limit,
            impact.stats.truncated,
            impact.stats.max_file_bytes,
            impact.stats.max_total_bytes,
            impact.stats.max_parse_ms,
            impact.stats.parsed_files,
            impact.stats.skipped_large_files,
            impact.stats.total_bytes,
            impact.stats.elapsed_ms,
            impact.stats.language_distribution
                .iter()
                .map(|(lang, count)| format!("{}({})", lang, count))
                .collect::<Vec<_>>()
                .join(", "),
            impact.stats.top_directories
                .iter()
                .map(|dir| dir.display())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }

    fn build_impacts(&self, impact: &gitai_core::graph::ImpactResult) -> Vec<Impact> {
        impact.impacts.iter()
            .map(|i| Impact {
                upstream: i.upstream.clone(),
                target: i.target.clone(),
                downstream: i.downstream.clone(),
            })
            .collect()
    }
}
```

---

## 🧪 测试 Architecture Tool

### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_architecture_tool_basic() {
        let tool = ArchitectureTool::new().await.unwrap();
        
        // 测试 Tool 基本属性
        assert_eq!(tool.name(), "architecture");
        assert!(!tool.description().is_empty());
        
        // 测试 input_schema
        let schema = tool.input_schema();
        assert!(schema.is_object());
    }

    #[tokio::test]
    async fn test_architecture_tool_execute() {
        let tool = ArchitectureTool::new().await.unwrap();
        
        // 创建临时目录
        let temp_dir = tempfile::tempdir().unwrap();
        let root = temp_dir.path();
        
        // 创建测试文件
        let src_dir = root.join("src");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        
        let main_rs = src_dir.join("main.rs");
        tokio::fs::write(&main_rs, b"fn main() { println!(\"hello\"); }").await.unwrap();
        
        let input = json!({
            "root": root.display().to_string(),
            "target": "src/main.rs",
            "changed_files": ["src/main.rs"],
            "auto_discover": false
        });
        
        // 执行工具
        let result = tool.execute(input).await.unwrap();
        
        // 验证输出
        assert!(result.is_object());
        assert!(result["summary"].is_string());
        assert!(result["granularity"] == "file");
    }
}
```

---

## 🎓 本课知识点总结

### 架构分析
- ✅ 依赖图的生成算法
- ✅ 循环依赖检测
- ✅ 增量影响分析

### 可视化
- ✅ Mermaid 图表生成
- ✅ SVG 静态资源生成
- ✅ 图表布局算法

### gitai-core 集成
- ✅ ImpactAnalyzer 使用
- ✅ build_analyzer 使用
- ✅ discover_git_changes 使用

### Tool 实现
- ✅ 参数验证
- ✅ 文件系统集成
- ✅ 错误处理

---

## 🚀 下一步

在下一课中，我们将学习：
- **第10课: Mock_scan 工具详解**
  - 统一 Scan Pipeline 的使用
  - 扫描结果的序列化和反序列化
  - 扫描性能优化

---

**继续学习！** 🎉
