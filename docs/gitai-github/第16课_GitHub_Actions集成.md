# 第16课: GitAI 与 GitHub Actions 集成

> **目标**：掌握如何将 GitAI 集成到 GitHub Actions 工作流

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 理解 GitHub Actions 的工作流和配置
- ✅ 掌握 GitAI Guard 在 GitHub Actions 中的使用
- ✅ 掌握 GitAI Scan 在 GitHub Actions 中的使用
- ✅ 掌握 GitAI Arch 在 GitHub Actions 中的使用
- ✅ 能够创建自定义的 GitHub Actions 工作流

---

## 🔄 GitHub Actions 基础

### 工作流 (Workflow)

**工作流**是 GitHub Actions 的核心概念，包含：
- **Triggers (触发器)**：什么时候运行（push、PR、schedule）
- **Jobs (任务)**：要做什么（build、test、scan）
- **Steps (步骤)**：具体怎么执行（checkout、setup、run）

### 基本工作流结构

```yaml
name: GitAI Scan Workflow

on:
  push:
    branches: [main, develop]
  pull_request:
    branches: [main, develop]

jobs:
  scan:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      
      - name: Run GitAI Scan
        run: |
          gitai scan .
```

---

## 🔍 GitAI Guard 集成

### 目标

在 PR 或 push 时，运行 GitAI Guard，检查代码安全性。

### 工作流配置

```yaml
name: GitAI Guard

on:
  pull_request:
    branches: [main]
  push:
    branches: [main]

jobs:
  guard:
    runs-on: ubuntu-latest
    
    steps:
      - name: Checkout code
        uses: actions/checkout@v4
      
      - name: Install GitAI CLI
        run: |
          curl -sSL https://github.com/your-org/gitai/releases/latest/download/gitai-cli-linux-amd64 -o gitai-cli
          chmod +x gitai-cli
          sudo mv gitai-cli /usr/local/bin/gitai
      
      - name: Run GitAI Guard
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          SCAN_INGEST_TOKEN: ${{ secrets.SCAN_INGEST_TOKEN }}
        run: |
          gitai guard \
            --fail-on error \
            --pr ${{ github.event.number }}
      
      - name: Check Guard Decision
        run: |
          if [ $? -ne 0 ]; then
            echo "::error::Guard check failed"
            exit 1
          fi
```

### 配置说明

| 参数 | 说明 |
|------|------|
| `GITHUB_TOKEN` | GitHub PAT，用于访问 PR 信息 |
| `SCAN_INGEST_TOKEN` | GitAI Web ingest token |
| `--fail-on error` | 遇到错误时阻止 PR 合并 |
| `--pr` | 指定 PR 号 |

---

## 🔍 GitAI Scan 集成

### 目标

在 PR 或 push 时，对代码进行扫描，并发布结果到 GitAI Web。

### 工作流配置

```yaml
name: GitAI Scan

on:
  pull_request:
    branches: [main, develop]
  push:
    branches: [main, develop]

jobs:
  scan:
    runs-on: ubuntu-latest
    
    steps:
      - name: Checkout code
        uses: actions/checkout@v4
      
      - name: Install GitAI CLI
        run: |
          curl -sSL https://github.com/your-org/gitai/releases/latest/download/gitai-cli-linux-amd64 -o gitai-cli
          chmod +x gitai-cli
          sudo mv gitai-cli /usr/local/bin/gitai
      
      - name: Scan code with GitAI
        env:
          SCAN_WEBHOOK_URL: ${{ secrets.SCAN_WEBHOOK_URL }}
          SCAN_INGEST_TOKEN: ${{ secrets.SCAN_INGEST_TOKEN }}
        run: |
          gitai scan . | jq '{scan_id: .scan_id, findings: .findings}' > scan_result.json
          
          cat scan_result.json
      
      - name: Upload scan result as artifact
        uses: actions/upload-artifact@v4
        with:
          name: scan-result
          path: scan_result.json
```

### 配置说明

| 参数 | 说明 |
|------|------|
| `SCAN_WEBHOOK_URL` | GitAI Web Webhook URL |
| `SCAN_INGEST_TOKEN` | GitAI Web ingest token |
| `jq` | JSON 处理工具，用于提取 scan_id |

---

## 🏗️ GitAI Arch 集成

### 目标

在 PR 或 push 时，分析代码架构，并发布影响分析结果。

### 工作流配置

```yaml
name: GitAI Arch Analysis

on:
  pull_request:
    branches: [main]
  push:
    branches: [main]

jobs:
  arch:
    runs-on: ubuntu-latest
    
    steps:
      - name: Checkout code
        uses: actions/checkout@v4
      
      - name: Install GitAI CLI
        run: |
          curl -sSL https://github.com/your-org/gitai/releases/latest/download/gitai-cli-linux-amd64 -o gitai-cli
          chmod +x gitai-cli
          sudo mv gitai-cli /usr/local/bin/gitai
      
      - name: Analyze architecture with GitAI
        run: |
          gitai arch --target src/main.rs . | jq '{summary: .summary, impacts: .impacts}' > arch_result.json
          
          cat arch_result.json
      
      - name: Upload arch result as artifact
        uses: actions/upload-artifact@v4
        with:
          name: arch-result
          path: arch_result.json
```

### 配置说明

| 参数 | 说明 |
|------|------|
| `--target` | 指定分析的入口文件或模块 |
| `jq` | JSON 处理工具，用于提取 summary 和 impacts |

---

## 🎓 高级配置

### 1. 矩阵策略

针对不同的触发器，执行不同的检查：

```yaml
name: GitAI Matrix Check

on:
  push:
  pull_request:

jobs:
  check:
    strategy:
      matrix:
        check-type: [guard, scan, arch]
        fail-on: [error, warn]
        branch: [main, develop]
    
    runs-on: ubuntu-latest
    
    steps:
      - name: Checkout code
        uses: actions/checkout@v4
      
      - name: Install GitAI CLI
        run: |
          curl -sSL https://github.com/your-org/gitai/releases/latest/download/gitai-cli-linux-amd64 -o gitai-cli
          chmod +x gitai-cli
          sudo mv gitai-cli /usr/local/bin/gitai
      
      - name: Run GitAI Check
        env:
          CHECK_TYPE: ${{ matrix.check-type }}
          FAIL_ON: ${{ matrix.fail-on }}
          BRANCH: ${{ matrix.branch }}
        run: |
          case $CHECK_TYPE in
            guard)
              gitai guard --fail-on $FAIL_ON ;;
            scan)
              gitai scan . ;;
            arch)
              gitai arch --target src/main.rs . ;;
          esac
```

### 2. 条件执行

只在满足特定条件时运行：

```yaml
name: GitAI Conditional Guard

on:
  pull_request:
    branches: [main]

jobs:
  guard:
    if: ${{ github.event.pull_request.draft == false }}
    runs-on: ubuntu-latest
    
    steps:
      - name: Checkout code
        uses: actions/checkout@v4
      
      - name: Run Guard
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: |
          gitai guard --pr ${{ github.event.number }}
```

### 3. 定时扫描

定期扫描代码，而不是只在 PR 时：

```yaml
name: GitAI Scheduled Scan

on:
  schedule:
    # 每天凌晨 2 点（UTC）运行
    - cron: '0 2 * * *'
  workflow_dispatch:

jobs:
  scan:
    runs-on: ubuntu-latest
    
    steps:
      - name: Checkout code
        uses: actions/checkout@v4
      
      - name: Install GitAI CLI
        run: |
          curl -sSL https://github.com/your-org/gitai/releases/latest/download/gitai-cli-linux-amd64 -o gitai-cli
          chmod +x gitai-cli
          sudo mv gitai-cli /usr/local/bin/gitai
      
      - name: Run scheduled scan
        env:
          SCAN_WEBHOOK_URL: ${{ secrets.SCAN_WEBHOOK_URL }}
          SCAN_INGEST_TOKEN: ${{ secrets.SCAN_INGEST_TOKEN }}
        run: |
          gitai scan . | jq '.scan_id' > scan_id.txt
          echo "Scan ID: $(cat scan_id.txt)"
```

---

## 🧪 测试 GitHub Actions 工作流

### 本地测试

使用 `act` 本地测试 GitHub Actions：

```bash
# 安装 act
brew install act  # macOS
# 或者
curl https://raw.githubusercontent.com/nektos/act/master/install.sh | bash

# 本地运行工作流
act push
```

### Push 测试

```bash
# 推送到 GitHub
git push origin main

# 或者创建 PR
git checkout -b feature/new-feature
git push origin feature/new-feature
```

---

## 🎓 最佳实践

### 1. Secrets 管理

**不要在代码中硬编码 Secrets**：

```yaml
# ❌ 不推荐
jobs:
  scan:
    steps:
      - run: gitai scan --token ghp_xxxxxxxxxxxx

# ✅ 推荐
jobs:
  scan:
    steps:
      - env:
          SCAN_TOKEN: ${{ secrets.SCAN_TOKEN }}
        run: gitai scan --token $SCAN_TOKEN
```

### 2. 缓存依赖

缓存 GitAI CLI 以加速工作流：

```yaml
jobs:
  scan:
    runs-on: ubuntu-latest
    
    steps:
      - name: Cache GitAI CLI
        uses: actions/cache@v4
        with:
          path: ~/.cache/gitai
          key: ${{ runner.os }}-gitai-cli
          
      - name: Install GitAI CLI
        run: |
          if [ ! -f ~/.cache/gitai/gitai ]; then
            curl -sSL https://github.com/your-org/gitai/releases/latest/download/gitai-cli-linux-amd64 -o gitai-cli
            chmod +x gitai-cli
            sudo mv gitai-cli /usr/local/bin/gitai
          fi
```

### 3. 使用 Artifacts

保存扫描结果和架构分析结果：

```yaml
jobs:
  scan:
    runs-on: ubuntu-latest
    
    steps:
      - name: Scan code
        run: |
          gitai scan . > scan_result.json
      
      - name: Upload scan result
        uses: actions/upload-artifact@v4
        with:
          name: scan-result
          path: scan_result.json
```

---

## 🎓 本课知识点总结

### GitHub Actions 基础
- ✅ 工作流（Workflow）结构
- ✅ 触发器（Triggers）
- ✅ 任务（Jobs）和步骤（Steps）

### GitAI Guard 集成
- ✅ Guard 工作流配置
- ✅ Guard 参数和配置
- ✅ Guard 结果检查

### GitAI Scan 集成
- ✅ Scan 工作流配置
- ✅ Scan 参数和配置
- ✅ Scan 结果处理

### GitAI Arch 集成
- ✅ Arch 工作流配置
- ✅ Arch 参数和配置
- ✅ Arch 结果处理

### 高级配置
- ✅ 矩阵策略
- ✅ 条件执行
- ✅ 定时扫描

### 最佳实践
- ✅ Secrets 管理
- ✅ 缓存依赖
- ✅ 使用 Artifacts

---

## 🚀 下一步

在接下来的文档中，我们将学习：
- **测试和 DevOps 教程**
  - 集成测试策略
  - E2E 测试实现
  - Docker 和容器化
  - CI/CD 配置

---

**继续学习！** 🎉
