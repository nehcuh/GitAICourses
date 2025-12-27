# IDE Host (Cursor/RooCode) MCP 配置与契约规范（Strict JSON + TOML defaults）

> 目标：把 GitAI 作为 MCP Server 集成到现有 MCP Host（Cursor、VS Code + RooCode/Claude Code/Continue 等），以“手动触发优先、可选半自动增强”的方式提供：
>
> - 生成代码后的质量/安全守护（扫描、提示修复、可选架构偏差提示）
> - 补丁校验与归一化（Host 生成候选 diff，Server 校验后输出最终 diff）
>
> 设计原则：**对外 MCP 输入/输出严格 JSON（版本化）**；**Server 默认策略用 TOML（可注释、可理解）**。

---

## 1. MCP Host 的两种能力模型（都要兼容）

- **A. 纯 MCP 调用 + 结果展示（最低保障）**：Host 能调用 tool 并展示 JSON 文本，但不一定能拿到 buffer、也不一定有 diff/apply UI。
- **B. 深度 IDE 操作（增强体验）**：Host 能拿到 buffer/selection、能展示 diagnostics、能预览/应用 diff。

本规范以 **A 可用** 为底线，同时允许在 **B** 下利用更多字段做增强体验（Host 不认识的字段可忽略，但在 strict 模式下我们建议 Host 不主动发送未知字段）。

---

## 2. 配置分层与优先级（Strict + 可配置）

### 2.1 三层策略

- **层 0：Server 硬上限（不可覆盖）**
  - 扫描：最大文件数/总字节/解析时间等 guardrails
  - patch 校验：最大改动文件数/行数、禁止路径、禁止越界 root
- **层 1：Server 默认策略（TOML，可注释）**
  - 默认阈值（Medium+）、预算（2s）、是否包含 snippets 等
- **层 2：Host request 级覆盖（每次 tool 调用携带）**
  - 本次调用的 event、budget_ms、threshold、是否启用架构检查等

### 2.2 发现与优先级（从高到低）

1) MCP request 参数（Host 传入；但仍受层 0 约束）  
2) 项目级：`$GITAI_ROOT/.gitai/ide_guard.toml`、`$GITAI_ROOT/.gitai/patch_validate.toml`  
3) 用户级：`~/.config/gitai/ide_guard.toml`、`~/.config/gitai/patch_validate.toml`  
4) 内置默认（代码内 default）

> `GITAI_ROOT` 优先级高于进程工作目录；若不设置则从 CWD 向上查找 `.git` 或 `.gitai` 推断根目录。

---

## 3. 严格 JSON 契约（建议：版本化 + 不接受未知字段）

### 3.1 推荐策略

- 每个“面向 IDE 的新工具”请求/响应都带 `version`（整数，初版为 1）。
- Rust 侧解析 JSON 时建议开启严格校验（例如 `deny_unknown_fields`），确保 Host 传参错误可快速暴露。
- 所有“可扩展字段”应显式放到 `ext`/`metadata` 这种 map 中，避免破坏 strict schema。
- **兼容性约束（Cursor/RooCode 友好）**：工具输出建议只返回 **1 个 `Text`**，内容为 **单一 JSON 字符串**（不要依赖“两段 text / summary+payload”的展示约定）。

---

## 4. TOML：`ide_guard.toml`（默认策略）

文件位置（项目级优先）：`$GITAI_ROOT/.gitai/ide_guard.toml`

```toml
# IDE 守护默认策略（层 1）
version = 1

[ide_guard]
# 默认阈值：low | medium | high | critical
threshold_severity = "medium"
# 默认预算（ms）：建议 <= 2000（生成后守护）
budget_ms = 2000
# 默认是否在输出中包含 snippets
include_snippets = true
# snippets 上下文行数（Host 提供全文时用于裁剪；磁盘兜底读取时也使用）
snippet_context_lines = 4
# snippet 最大字符数（超过会截断）
max_snippet_chars = 4096

[scan]
# 是否启用 opengrep（如果不可用仍会产生 fallback finding）
enable_opengrep = true
# remote SAST：off | auto | always
remote_mode = "auto"
# 是否允许从磁盘读取文件（C 模式可用；但生成后建议优先用 Host 传入内容）
allow_disk_read = true

[architecture]
# 是否启用架构分析（按触发信号）
enable = true
# 触发策略：imports_or_cross_file | always | never
trigger = "imports_or_cross_file"
# 粒度：file | symbol（symbol 仅在 auto=true 时可用）
granularity = "symbol"

# auto discovery guardrails（层 1 默认值；层 0 仍可更严格）
auto_limit = 400
auto_max_file_bytes = 524288
auto_max_total_bytes = 16777216
auto_max_parse_ms = 3000

[requirements]
# 需求来源：manual | github | both（both=默认 manual，可选 github）
mode = "both"
```

### 4.1 字段说明（摘要）

- `ide_guard.threshold_severity`：默认 Medium+（你的选择）
- `ide_guard.budget_ms`：默认 2000ms（平衡档）
- `ide_guard.include_snippets`：默认 true（输出即展示）
- `scan.allow_disk_read`：默认 true（兜底）；但 Host 若能提供 buffer/fulltext，应以 Host 为准
- `architecture.trigger`：默认 imports/cross-file 信号触发（你的选择）

---

## 5. TOML：`patch_validate.toml`（默认策略 + 硬上限的可视化）

文件位置（项目级优先）：`$GITAI_ROOT/.gitai/patch_validate.toml`

```toml
version = 1

[patch_validate]
# 默认策略：strict | bounded
# strict：默认只允许修改 findings 涉及文件；必要时 Host 显式提升到 bounded
default_policy = "strict"

# bounded 策略上限（仍会被层 0 硬上限进一步收紧）
max_files = 8
max_lines = 400

# 禁止修改的路径（glob）
deny_globs = [
  "**/.git/**",
  "**/target/**",
]

# 是否允许创建新文件
allow_create = true

[lockfiles]
# lockfile 处理策略：
# - allow: 允许且不提示
# - warn: 允许但返回 risk=touches_lockfile（默认）
# - deny: 禁止修改 lockfiles（返回 ok=false）
mode = "warn"
```

---

## 6. 面向 IDE 的 MCP 工具建议（概念）

> 下面是建议新增的“IDE 友好工具”。它们的 JSON schema 应严格、版本化。此处先定义意图与字段方向，便于 Host 集成方对齐。

### 6.1 `ide_guard`（聚合：scan + suggest_fix + (optional) architecture）

**输入（JSON-RPC tools/call arguments）**（示意）：

```json
{
  "name": "ide_guard",
  "arguments": {
    "version": 1,
    "event": "manual_scan",
    "root": "/path/to/workspace",
    "snippet": { "path": "src/main.rs", "code": "..." },
    "files": { "src/main.rs": "full file content..." },
    "threshold_severity": "medium",
    "budget_ms": 2000,
    "include_snippets": true,
    "snippet_context_lines": 4,
    "requirements": { "manual_text": "..." }
  }
}
```

**输出（单一 JSON；作为唯一一个 `ToolContent::text` 返回）**（示意）：

```json
{
  "version": 1,
  "scan": { "envelope": { "version": "scan_envelope_v1", "...": "..." } },
  "findings": [
    { "vulnerability": { "...": "..." }, "snippet": { "path": "src/main.rs", "text": "..." } }
  ],
  "suggest_fix": {
    "enabled": true,
    "prompt": "...",
    "explanation": "..."
  },
  "architecture": {
    "enabled": false,
    "summary": null,
    "violations": []
  },
  "meta": { "elapsed_ms": 1234, "used_fallback": true }
}
```

#### 6.1.1 `ide_guard` v1（Strict JSON）字段与约束（定稿）

> v1 的设计目标：**首屏以 findings 列表为中心**（每条 finding 默认带 snippet），并在满足阈值/触发条件时附带 `suggest_fix`（prompt+上下文）与可选 `architecture` 摘要。
>
> 注意：虽然 Host 可能允许磁盘访问（root 可读），但**生成后守护**经常发生在“未保存”状态；因此 v1 推荐 Host 传入最新代码内容（`files`），Server 以 Host 提供内容为准，磁盘读取仅作为兜底。

**Request**
- `version`：`1`
- `event`：`"manual_scan" | "post_generation"`（必填；第一阶段对外宣称 manual_scan 优先）
- `root`：`string`（必填；workspace root；必须是目录）
- `snippet`：`object`（必填；本次触发的主要上下文）
  - `path: string`（相对 root 的路径）
  - `code: string`（生成/选区代码片段）
- `files`：`object`（可选；**推荐**；用于 snippet/上下文准确性）
  - `additionalProperties: string`（key=相对 root 的 path，value=该文件完整内容）
- `threshold_severity`：`"low" | "medium" | "high" | "critical"`（可选；默认来自 `ide_guard.threshold_severity`）
- `budget_ms`：`number`（可选；默认来自 `ide_guard.budget_ms`）
- `include_snippets`：`boolean`（可选；默认来自 `ide_guard.include_snippets`；你选择的默认值为 true）
- `snippet_context_lines`：`number`（可选；默认来自 `ide_guard.snippet_context_lines`）
- `requirements`：`object`（可选）
  - `manual_text?: string`（用户粘贴的需求/AC；离线可用）
  - `github?: object`（可选增强；需要网络与 token）
    - `repo: string`（owner/repo）
    - `issue: number`（#123）
- `arch`：`object`（可选；通常由 Host 以“信号触发”决定是否打开）
  - `enable?: boolean`（默认来自 `architecture.enable`）
  - `granularity?: "file" | "symbol"`（默认来自 `architecture.granularity`）
  - `changed_files?: string[]`（可选；若不给则可由 Server 自行发现或只对 snippet.path 分析）
- `ext`：`object`（可选；预留扩展；strict 模式下建议为空）

**Response**
- `version`：`1`
- `scan`：`object`（必填）
  - `envelope: ScanEnvelopeV1`（必填；统一扫描契约）
- `findings`：`array`（必填；用于首屏渲染）
  - item:
    - `vulnerability: Vulnerability`（必填）
    - `snippet?: object`（`include_snippets=true` 时必填）
      - `path: string`
      - `line: number`（1-based）
      - `context_lines: number`
      - `text: string`（格式建议：`{ln:>4} | {code}\n`，便于 IDE 直接展示）
      - `source: "host" | "disk" | "missing"`（snippet 来源）
- `suggest_fix`：`object`（必填；但可禁用/为空）
  - `enabled: boolean`（当存在 `threshold_severity` 以上 findings 时通常为 true）
  - `prompt?: string`（enabled=true 时必填；供 Host 交给 LLM 生成候选 diff）
  - `payload?: object`（可选；包含 vulnerabilities/snippets/deps/requirements 等上下文，便于 Host 展示解释）
  - `explanation?: string`（可选；短解释，便于 UI 显示）
- `architecture`：`object`（必填；但可禁用/为空）
  - `enabled: boolean`
  - `summary?: string`
  - `payload?: object`（例如 impacts/symbol_graph/auto_summary；Host 可选择性展示）
  - `violations: array`（建议预留；后续加入“分层规则/偏差提醒”时使用）
- `meta`：`object`（必填）
  - `budget_ms: number`
  - `elapsed_ms: number`
  - `used_fallback: boolean`
  - `notes: string[]`（可选；例如 opengrep 不可用等）

#### 6.1.2 TOML ↔ 行为映射（关键字段）

- `ide_guard.threshold_severity`：默认阈值（Medium+）
- `ide_guard.budget_ms`：默认预算（2000ms）
- `ide_guard.include_snippets`：默认是否输出 snippets（true）
- `ide_guard.snippet_context_lines`：默认 snippets 上下文行数（4）
- `ide_guard.max_snippet_chars`：snippets 最大字符数（4096）
- `requirements.mode`：manual/github/both（你的选择：both）
- `architecture.enable/trigger/granularity/...`：架构触发与 guardrails 默认值

### 6.2 `patch_validate`（diff 校验 + 归一化）

**输入**（示意）：

```json
{
  "name": "patch_validate",
  "arguments": {
    "version": 1,
    "root": "/path/to/workspace",
    "policy": "strict",
    "findings_files": ["src/main.rs"],
    "diff": "--- src/main.rs\n+++ src/main.rs\n@@\n..."
  }
}
```

**输出（单一 JSON；作为唯一一个 `ToolContent::text` 返回）**（示意）：

```json
{
  "version": 1,
  "ok": true,
  "normalized_diff": "diff --git a/src/main.rs b/src/main.rs\n...",
  "risks": [
    { "kind": "touches_outside_findings", "severity": "medium", "message": "..." }
  ],
  "explanation": "..."
}
```

#### 6.2.1 `patch_validate` v1（Strict JSON）字段与约束（定稿）

> v1 接受 **unified diff**，允许不带 `diff --git` 头，但必须包含 `---`/`+++` 文件头，且至少包含一个 `@@` hunk。

**Request**
- `version`：`1`
- `root`：`string`（必填；workspace root；必须是目录）
- `diff`：`string`（必填；unified diff）
- `policy`：`"strict" | "bounded"`（可选；默认来自 `patch_validate.default_policy`）
- `findings_files`：`string[]`（`policy=strict` 时必填；表示允许修改的文件集合，路径应为相对 `root`）
- `ext`：`object`（可选；严格模式下建议为空；用于未来扩展而不破坏 schema）

**Response**
- `version`：`1`
- `ok`：`boolean`
- `normalized_diff`：`string | null`（`ok=true` 时必填；`ok=false` 时必须为 null）
- `stats`：`object`
  - `files_touched: number`
  - `files_created: number`
  - `lines_added: number`
  - `lines_removed: number`
- `risks`：`array`（可为空；即使 `ok=true` 也可以有 warnings）
  - item:
    - `kind: string`（见下方风险枚举）
    - `severity: "low" | "medium" | "high" | "critical"`
    - `message: string`
    - `files?: string[]`（可选）
    - `evidence?: object`（可选；例如超限值、命中的 glob）
- `explanation`：`string`（短文本，便于 Host 在 IDE 中展示）

**规范化（normalized diff）**
- 输出统一为 `diff --git a/<rel> b/<rel>` 风格（即使输入没有该头），路径为相对 `root` 的 POSIX 风格（`/` 分隔）。
- 不允许越界路径（`..`、绝对路径、或解析后不在 root 下）。
- 如遇无法确定路径/无法解析 hunk：`ok=false`，并返回结构化风险。

#### 6.2.2 风险枚举（v1 建议覆盖，偏严格但可解释）

> 说明：部分风险是“阻断型”（默认 `ok=false`），部分是“告警型”（`ok=true` 但附带 `risks`），是否阻断由 policy 与 TOML 控制。

**结构/一致性类**
- `invalid_diff_format`（阻断）：缺少 `---/+++` 或缺少 `@@` hunks
- `hunk_parse_error`（阻断）：hunk 结构不合法
- `ambiguous_file_header`（阻断）：无法确定文件路径（例如多个头冲突）
- `conflicting_paths`（阻断）：同一文件出现不一致路径写法且无法归一化
- `binary_patch_detected`（阻断或高风险）：检测到 `GIT binary patch` 等二进制 patch 迹象

**越权/范围类**
- `path_outside_root`（阻断）：任一文件越界 root
- `denied_path`（阻断）：命中 `patch_validate.deny_globs`
- `touches_git_dir`（阻断）：触达 `.git/`（通常也会命中 denied_path）
- `touches_generated_dir`（默认 warn）：触达 `target/`、`dist/` 等（建议默认在 deny_globs 内或至少 warn）
- `touches_outside_findings`（strict 下阻断）：修改了不在 `findings_files` 的文件
- `too_large_patch`（阻断）：超过 `patch_validate.max_files/max_lines`（或层 0 硬上限）
- `creates_new_files`（可配置）：新增文件（由 `patch_validate.allow_create` 决定阻断或 warn）
- `touches_lockfile`（默认 warn）：触达 lockfiles（由 `lockfiles.mode` 控制 allow/warn/deny）

**危险变更类（建议 v1 先做启发式，默认 warn）**
- `introduces_shell_execution`（warn）：新增疑似 shell 执行片段（如 `Command::new("sh")`）
- `introduces_hardcoded_secret`（warn）：新增疑似 hardcoded secret（token/password/api_key 等）
- `weakens_security_checks`（warn）：疑似删除鉴权/校验（启发式）
- `large_scope_change`（warn）：虽然未超硬上限，但改动面接近阈值

#### 6.2.3 TOML ↔ 行为映射（关键字段）

- `patch_validate.default_policy`：默认策略（`strict`/`bounded`）
- `patch_validate.max_files`：bounded 模式默认最大文件数（仍受层 0 硬上限约束）
- `patch_validate.max_lines`：bounded 模式默认最大变更行数（仍受层 0 约束）
- `patch_validate.deny_globs`：`denied_path` 的判定来源
- `patch_validate.allow_create`：控制 `creates_new_files` 是阻断还是 warn
- `lockfiles.mode`：控制 `touches_lockfile` 是 allow/warn/deny（你的选择：默认 warn）

---

## 7. 落地建议（非实现）

- 第一阶段对外宣称“手动触发优先”，自动触发是 Host 的增强能力（不同 Host 支持程度不同）。
- `ide_guard` 输出以 findings 为首屏（你的选择），让用户先信任事实，再引导一键修复。
- `suggest_fix` 与 `patch_validate` 分离：前者给建议，后者给护栏；避免把 LLM 密钥与网络成本耦合进 Server。
