use reqwest::Client;
use serde_json::json;
use tracing::{error, info};

#[derive(Clone, Debug)]
pub struct LlmClient {
    client: Client,
    api_key: String,
    base_url: String,
    model: String,
    temperature: f64,
}

impl LlmClient {
    pub fn new(
        api_key: String,
        base_url: Option<String>,
        model: Option<String>,
        temperature: Option<f64>,
    ) -> Self {
        Self {
            client: Client::new(),
            api_key,
            base_url: base_url.unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
            model: model.unwrap_or_else(|| "gpt-3.5-turbo".to_string()),
            temperature: temperature.unwrap_or(0.2),
        }
    }

    pub async fn complete(&self, prompt: &str) -> Result<String, String> {
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));

        // Basic chat completion request
        let payload = json!({
            "model": self.model,
            "messages": [
                {
                    "role": "user",
                    "content": prompt
                }
            ],
            "temperature": self.temperature
        });

        info!(model = %self.model, url = %url, "calling llm");

        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Request failed: {}", e))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            error!(%status, body = %text, "llm api error");
            return Err(format!("API Error {}: {}", status, text));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid JSON: {}", e))?;

        // Extract content from choices[0].message.content
        let content = body["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| "No content in response".to_string())?;

        Ok(content.to_string())
    }
}

use serde_json::Value;
