use serde_json::json;

use crate::git::models::{AiModelConfig, GitAiAnalysis, OllamaGenerateResponse};
use crate::git::prompt::build_analysis_schema;

pub async fn call_ollama_generate(config: &AiModelConfig, prompt: &str) -> Result<GitAiAnalysis, String> {
    let endpoint = super::model_endpoint(&config.base_url, "api/generate")?;
    let client = super::model_client(180)?;

    let request_body = json!({
        "model": config.model,
        "prompt": prompt,
        "stream": false,
        "format": build_analysis_schema("en"),
        "think": false,
        "options": {
            "temperature": 0.2
        }
    });

    let response = client
        .post(endpoint)
        .json(&request_body)
        .send()
        .await
        .map_err(|e| super::model_request_error("Ollama", &e))?;

    if !response.status().is_success() {
        return Err(format!("Ollama HTTP {}。请检查模型与服务配置后重试。", response.status().as_u16()));
    }
    let reply: OllamaGenerateResponse = response.json().await
        .map_err(|_| "OLLAMA_RESPONSE_INVALID: 请检查服务返回格式后重试。".to_string())?;
    parse_analysis(reply)
}

fn parse_analysis(reply: OllamaGenerateResponse) -> Result<GitAiAnalysis, String> {
    if reply.error.is_some() {
        return Err("OLLAMA_GENERATION_FAILED: 请检查模型是否可用后重试。".to_string());
    }
    serde_json::from_str(reply.response.trim())
        .map_err(|_| "OLLAMA_JSON_INVALID: 请使用支持结构化输出的模型后重试。".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_model_errors_do_not_echo_generated_text_or_provider_details() {
        for error in [None, Some("PRIVATE_TEST".to_string())] {
            let reply = OllamaGenerateResponse { response: "PRIVATE_TEST".into(), error };
            let message = parse_analysis(reply).unwrap_err();
            assert!(message.starts_with("OLLAMA_") && message.contains("重试"));
            assert!(!message.contains("PRIVATE_TEST"));
        }
    }
}
