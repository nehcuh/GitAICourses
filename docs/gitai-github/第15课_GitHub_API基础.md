# 第15课: GitHub API 基础

> **目标**：掌握 GitHub API 的使用，能够与 GitHub 进行交互

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 理解 GitHub API 的认证方式
- ✅ 掌握基本的 API 调用（仓库、问题、PR）
- ✅ 掌握 Webhook 的使用
- ✅ 能够集成 GitAI 与 GitHub Actions

---

## 🔑 GitHub API 认证

### Personal Access Token (PAT)

#### 创建 PAT

1. 访问 GitHub Settings → Developer Settings → Personal access tokens
2. 点击 "Generate new token (classic)"
3. 设置 token 权限：
   - `repo`（完整仓库访问）
   - `issues`（问题访问）
   - `pull_requests`（PR 访问）
4. 复制 token（只显示一次！）

#### 使用 Token

```bash
# 在环境变量中设置
export GITHUB_TOKEN=your_token_here

# 在 curl 中使用
curl -H "Authorization: Bearer $GITHUB_TOKEN" \
  https://api.github.com/user

# 在 Rust 中使用
let token = std::env::var("GITHUB_TOKEN").unwrap();
```

### OAuth App（用于生产环境）

```rust
use reqwest::Client;

struct GitHubAuth {
    client_id: String,
    client_secret: String,
}

impl GitHubAuth {
    async fn get_token(&self, code: &str) -> Result<String, Box<dyn std::error::Error>> {
        let client = Client::new();
        let response = client
            .post("https://github.com/login/oauth/access_token")
            .form(&[
                ("client_id", &self.client_id),
                ("client_secret", &self.client_secret),
                ("code", code),
            ])
            .send()
            .await?
            .json::<serde_json::Value>()
            .await?;
        
        let token = response["access_token"].as_str()
            .ok_or("Missing access_token")?;
        
        Ok(token.to_string())
    }
}
```

---

## 📊 GitHub API 基础

### 1. 仓库操作

#### 获取仓库信息

```rust
use reqwest::Client;
use serde_json::Value;
use tokio;

#[derive(Deserialize)]
struct Repository {
    id: u64,
    name: String,
    full_name: String,
    description: Option<String>,
    default_branch: Option<String>,
    language: Option<String>,
}

async fn get_repository(owner: &str, repo: &str) -> Result<Repository, Box<dyn std::error::Error>> {
    let token = std::env::var("GITHUB_TOKEN")?;
    let client = Client::new();
    
    let url = format!("https://api.github.com/repos/{}/{}", owner, repo);
    let response = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .json::<Repository>()
        .await?;
    
    Ok(response)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let repo = get_repository("rust-lang", "rust").await?;
    println!("Repository: {}", repo.full_name);
    println!("Language: {}", repo.language.unwrap_or_else(|| "Unknown".to_string()));
    
    Ok(())
}
```

#### 创建仓库

```rust
use serde_json::json;

#[derive(Serialize)]
struct CreateRepositoryRequest {
    name: String,
    description: String,
    private: bool,
    auto_init: bool,
}

async fn create_repository(token: &str, request: CreateRepositoryRequest) -> Result<Repository, Box<dyn std::error::Error>> {
    let client = Client::new();
    
    let response = client
        .post("https://api.github.com/user/repos")
        .header("Authorization", format!("Bearer {}", token))
        .json(&request)
        .send()
        .await?
        .json::<Repository>()
        .await?;
    
    Ok(response)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let token = std::env::var("GITHUB_TOKEN")?;
    
    let request = CreateRepositoryRequest {
        name: "test-repo".to_string(),
        description: "Test repository created via API".to_string(),
        private: false,
        auto_init: true,
    };
    
    let repo = create_repository(&token, request).await?;
    println!("Created repository: {}", repo.full_name);
    
    Ok(())
}
```

### 2. 问题 (Issues) 操作

#### 获取问题列表

```rust
#[derive(Deserialize)]
struct Issue {
    id: u64,
    number: u32,
    title: String,
    state: String,
    html_url: String,
    user: User,
    created_at: String,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

async fn get_issues(owner: &str, repo: &str, state: Option<&str>) -> Result<Vec<Issue>, Box<dyn std::error::Error>> {
    let token = std::env::var("GITHUB_TOKEN")?;
    let client = Client::new();
    
    let mut url = format!("https://api.github.com/repos/{}/issues", owner, repo);
    if let Some(state) = state {
        url.push_str(&format!("?state={}", state));
    }
    
    let response = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .json::<Vec<Issue>>()
        .await?;
    
    Ok(response)
}
```

#### 创建问题

```rust
#[derive(Serialize)]
struct CreateIssueRequest {
    title: String,
    body: String,
    labels: Vec<String>,
}

async fn create_issue(owner: &str, repo: &str, request: CreateIssueRequest) -> Result<Issue, Box<dyn std::error::Error>> {
    let token = std::env::var("GITHUB_TOKEN")?;
    let client = Client::new();
    
    let url = format!("https://api.github.com/repos/{}/issues", owner, repo);
    let response = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("Accept", "application/vnd.github+json")
        .json(&request)
        .send()
        .await?
        .json::<Issue>()
        .await?;
    
    Ok(response)
}
```

### 3. Pull Requests 操作

#### 获取 PR 列表

```rust
#[derive(Deserialize)]
struct PullRequest {
    id: u64,
    number: u32,
    title: String,
    state: String,
    html_url: String,
    user: User,
    base: Branch,
    head: Branch,
}

#[derive(Deserialize)]
struct Branch {
    ref: String,
}

async fn get_pull_requests(owner: &str, repo: &str, state: Option<&str>) -> Result<Vec<PullRequest>, Box<dyn std::error::Error>> {
    let token = std::env::var("GITHUB_TOKEN")?;
    let client = Client::new();
    
    let mut url = format!("https://api.github.com/repos/{}/pulls", owner, repo);
    if let Some(state) = state {
        url.push_str(&format!("?state={}", state));
    }
    
    let response = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .json::<Vec<PullRequest>>()
        .await?;
    
    Ok(response)
}
```

---

## 🪝 GitHub Webhook

### 什么是 Webhook？

**Webhook** 允许 GitHub 在特定事件发生时向你的服务器发送 HTTP POST 请求。

#### 常见事件

| 事件 | 说明 | GitAI 用途 |
|------|------|-----------|
| `push` | 代码推送 | 触发 GitAI Guard 扫描 |
| `pull_request` | PR 创建/更新 | 触发 GitAI 扫描或分析 |
| `issues` | 问题创建/更新 | 触发 GitAI 代码审查 |

### Webhook 实现

```rust
use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Json},
    routing::{get, post},
    Json,
};
use serde_json::Value;

#[derive(Clone)]
struct AppState {
    github_secret: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WebhookPayload {
    action: Option<String>,
    number: Option<u32>,
    pull_request: Option<PullRequest>,
    repository: Repository,
}

#[derive(Debug, Deserialize)]
struct PullRequest {
    html_url: String,
    state: String,
    user: User,
    base: Branch,
    head: Branch,
}

async fn github_webhook(
    headers: HeaderMap,
    body: Body,
    State(state): State<AppState>,
) -> Result<Json<Value>, StatusCode> {
    // 验证 GitHub Secret
    let signature = headers.get("x-hub-signature-256");
    let payload = body.to_vec().await?;
    
    if let (Some(sig), Some(secret)) = (signature, &state.github_secret) {
        let payload_str = String::from_utf8_lossy(&payload);
        let expected_sig = compute_hmac_sha256(&secret, &payload_str);
        
        if *sig != format!("sha256={}", expected_sig) {
            return Err(StatusCode::UNAUTHORIZED);
        }
    }
    
    // 解析 Webhook Payload
    let payload: WebhookPayload = serde_json::from_slice(&payload)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    
    // 处理事件
    println!("Webhook received: {:?}", payload.action);
    
    // 这里可以调用 GitAI 扫描或分析
    
    Ok(json!({"status": "ok"}))
}

fn compute_hmac_sha256(secret: &str, payload: &str) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    
    type HmacSha256 = Hmac<Sha256>;
    
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(payload.as_bytes());
    
    let result = mac.finalize();
    hex::encode(result)
}
```

---

## 🧪 测试 GitHub API

### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_get_repository() {
        let repo = get_repository("rust-lang", "rust").await.unwrap();
        assert_eq!(repo.full_name, "rust-lang/rust");
    }

    #[tokio::test]
    async fn test_webhook_signature() {
        let secret = "test-secret";
        let payload = r#"{"action":"test"}"#;
        
        let expected = compute_hmac_sha256(&secret, &payload);
        
        let computed = format!("sha256={}", expected);
        assert!(computed.starts_with("sha256="));
    }
}
```

---

## 🎓 本课知识点总结

### GitHub API 认证
- ✅ Personal Access Token (PAT)
- ✅ OAuth App

### 仓库操作
- ✅ 获取仓库信息
- ✅ 创建仓库

### 问题 (Issues) 操作
- ✅ 获取问题列表
- ✅ 创建问题

### Pull Requests 操作
- ✅ 获取 PR 列表

### GitHub Webhook
- ✅ Webhook 事件
- ✅ Webhook 验证（HMAC-SHA256）
- ✅ Webhook 处理

### 测试
- ✅ GitHub API 测试

---

## 🚀 下一步

在下一课中，我们将学习：
- **第16课: GitAI 与 GitHub Actions 集成**
  - GitHub Actions 工作流配置
  - GitAI Guard 扫描集成
  - 扫描结果发布

---

**继续学习！** 🎉
