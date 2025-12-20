# 使用：MCP `resources/*` 与 `prompts/*`（GITAI-011）

> 目标：让外部 LLM 客户端（Cursor/Claude Code/Codex 等）能以标准 MCP 接口获取：
> - **Resources**：项目/课程的“只读参考资料”（文档、规范、指南）
> - **Prompts**：可复用的“提示词模板”（把需求/安全约束注入上下文）

## 1. 支持的方法

- `resources/list`：列出资源
- `resources/read`：读取资源内容
- `prompts/list`：列出提示词模板
- `prompts/get`：获取提示词模板（可带参数渲染）

## 2. 默认资源（与代码一致）

当你通过 `gitai-cli mcp` 启动 MCP Server 时，会默认注册以下资源：

- `gitai://docs/project_brief` → `docs/PROJECT_BRIEF.md`
- `gitai://docs/course_roadmap` → `docs/课程路线图_模块化渐进建设.md`
- `gitai://docs/github_integration` → `docs/设计_GitHub接口对接.md`
- `gitai://docs/gitaiignore` → `docs/使用_.gitaiignore误报管理.md`

## 3. 默认 prompts（与代码一致）

- `requirements_alignment`：需求对齐模板（可注入 `RequirementContext`）
- `secure_fix`：安全修复模板（可注入 findings/requirements）

## 4. 调用示例（JSON-RPC）

### 4.1 列出 resources

```json
{"jsonrpc":"2.0","id":1,"method":"resources/list"}
```

### 4.2 读取 resource

```json
{"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"gitai://docs/project_brief"}}
```

### 4.3 列出 prompts

```json
{"jsonrpc":"2.0","id":3,"method":"prompts/list"}
```

### 4.4 获取 prompt（带参数）

```json
{
  "jsonrpc": "2.0",
  "id": 4,
  "method": "prompts/get",
  "params": {
    "name": "requirements_alignment",
    "arguments": {
      "issueRef": "#123",
      "requirementContextJson": "{...RequirementContext JSON...}"
    }
  }
}
```

## 5. 路径与环境变量约定

- 默认情况下，资源读取以**进程工作目录**为根（例如你在仓库根目录运行 `gitai-cli mcp`）。
- 如果 MCP Server 的工作目录不是仓库根目录，可设置：
  - `GITAI_ROOT=/path/to/repo`
  用于让资源读取定位到正确的 `docs/*` 文件。

## 6. 扩展（课程练习建议）

默认注册逻辑在：

- `gitai-cli/src/main.rs` 的 `register_default_resources_and_prompts`

你可以添加更多资源（例如团队规范、Threat Model、代码生成约束），或新增 prompts（例如“PR Review 模板”“依赖升级模板”）。

