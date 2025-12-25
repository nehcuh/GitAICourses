# GitAI 部署指南

> **目标**：提供完整的部署指南，让用户能够将 GitAI 部署到生产环境

---

## 📋 目录

- [部署模式](#部署模式)
- [本地开发部署](#本地开发部署)
- [生产环境部署](#生产环境部署)
- [Docker 部署](#docker-部署)
- [CI/CD 部署](#cicd-部署)
- [配置管理](#配置管理)
- [监控和日志](#监控和日志)

---

## 🚀 部署模式

### 开发环境

- **用途**：本地开发和测试
- **部署方式**：直接运行 `cargo run`
- **配置**：使用环境变量或配置文件

### 生产环境

- **用途**：线上服务
- **部署方式**：Docker 容器化部署
- **配置**：使用环境变量

---

## 💻 本地开发部署

### 前置要求

- Rust 1.75+
- Git
- Opengrep (可选）

### 安装依赖

```bash
# 克隆仓库
git clone https://github.com/your-org/gitai.git
cd gitai

# 构建 Workspace
cargo build

# 运行测试
cargo test
```

### 启动服务

```bash
# 启动 Web 服务（默认端口 8081）
cargo run -p gitai-cli -- web

# 启动 MCP 服务器（stdio 模式）
cargo run -p gitai-cli -- mcp

# 扫描代码
cargo run -p gitai-cli -- scan ./src
```

---

## 🐳 Docker 部署

### 创建 Dockerfile

#### gitai-web Dockerfile

```dockerfile
# 构建 Web 服务
FROM rust:1.75-slim as builder

WORKDIR /app

# 复制依赖配置
COPY Cargo.toml Cargo.lock ./
COPY gitai-* ./

# 构建二进制
RUN cargo build --release -p gitai-cli

# 运行时镜像
FROM debian:bookworm-slim

WORKDIR /app

# 安装运行时依赖
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

# 从构建阶段复制二进制
COPY --from=builder /app/target/release/gitai-cli /usr/local/bin/gitai

# 设置工作目录
WORKDIR /workspace

# 暴露端口
EXPOSE 8081

# 启动服务
CMD ["gitai", "web"]
```

### 构建 Docker 镜像

```bash
# 构建镜像
docker build -t gitai-web:latest .

# 运行容器
docker run -d -p 8081:8081 \
    -v $(pwd)/data:/workspace/data \
    -e SCAN_INGEST_TOKEN=your-token \
    gitai-web:latest
```

### Docker Compose

创建 `docker-compose.yml`：

```yaml
version: '3.8'

services:
  web:
    build: .
    ports:
      - "8081:8081"
    volumes:
      - ./data:/workspace/data
    environment:
      - RUST_LOG=info
      - SCAN_INGEST_TOKEN=${SCAN_INGEST_TOKEN}
    restart: unless-stopped
```

运行：

```bash
# 启动所有服务
docker-compose up -d

# 查看日志
docker-compose logs -f web

# 停止所有服务
docker-compose down
```

---

## 🚀 CI/CD 部署

### GitHub Actions 配置

创建 `.github/workflows/deploy.yml`：

```yaml
name: Deploy

on:
  push:
    branches: [main]
  workflow_dispatch:

jobs:
  build:
    runs-on: ubuntu-latest
    
    steps:
      - uses: actions/checkout@v4
      
      - name: Install Rust
        uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: stable
      
      - name: Build
        run: cargo build --release
      
      - name: Run tests
        run: cargo test --release
      
      - name: Login to Docker Hub
        uses: docker/login-action@v3
        with:
          username: ${{ secrets.DOCKER_USERNAME }}
          password: ${{ secrets.DOCKER_PASSWORD }}
      
      - name: Build Docker image
        run: docker build -t gitai/gitai-web:latest .
      
      - name: Push Docker image
        run: docker push gitai/gitai-web:latest

  deploy:
    needs: build
    runs-on: ubuntu-latest
    
    steps:
      - name: Deploy to production
        run: |
          # 你的部署脚本
          echo "Deploying to production..."
```

---

## ⚙️ 配置管理

### 环境变量

| 变量 | 说明 | 默认值 |
|------|------|--------|
| `RUST_LOG` | 日志级别 | `info` |
| `SCAN_INGEST_TOKEN` | Scan Webhook Token | 空 |
| `GUARD_TOKEN` | Guard Webhook Token | 空 |
| `OPENGREP_BIN` | Opengrep 二进制路径 | 自动查找 |
| `SEMGREP_RULES_PATH` | Semgrep 规则路径 | 自动查找 |

### 配置文件

在项目根目录创建 `gitai.toml`：

```toml
[web]
port = 8081
bind = "127.0.0.1"

[scanner]
max_files = 10000
timeout_ms = 5000

[mcp]
timeout_ms = 30000
```

---

## 📊 监控和日志

### 日志级别

- `trace`: 最详细的日志
- `debug`: 调试信息
- `info`: 一般信息（默认）
- `warn`: 警告信息
- `error`: 错误信息

### 日志输出

```bash
# 设置日志级别
export RUST_LOG=debug

# 运行服务
cargo run -p gitai-cli -- web
```

### 监控指标

建议监控以下指标：

- **服务健康**: HTTP 200 响应时间
- **错误率**: HTTP 500 错误率
- **扫描性能**: 平均扫描时间
- **内存使用**: 进程内存使用
- **CPU 使用**: 进程 CPU 使用

---

## 🔒 安全配置

### 认证

- **开发环境**: 使用环境变量或配置文件
- **生产环境**: 使用 Token 或 OAuth

### 安全头

Web 服务器已配置以下安全头：

- `Content-Security-Policy`: 防止 XSS
- `X-Frame-Options`: 防止点击劫持
- `X-Content-Type-Options`: 防止 MIME 嗅探
- `Strict-Transport-Security`: 强制 HTTPS (生产环境)

---

## 🐛 故障排查

### 常见问题

**Q: 服务启动失败**
A: 检查端口是否被占用，检查日志输出

**Q: 扫描结果不准确**
A: 检查 Opengrep 和规则路径配置

**Q: SSE 连接断开**
A: 检查网络配置和防火墙设置

更多故障排查信息请参考 [TROUBLESHOOTING.md](TROUBLESHOOTING.md)

---

**生成时间**：2025-12-25
