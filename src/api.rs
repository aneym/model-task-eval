use crate::cache::{get_cached_models, set_cached_models};
use crate::config::get_api_key;
use crate::types::{CachedModel, ORChatResponse, ORModel, ORModelsResponse};

const BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Fetch models from OpenRouter, using cache unless force_refresh.
pub fn fetch_models(force_refresh: bool) -> Result<Vec<CachedModel>, String> {
    if !force_refresh {
        if let Some(cached) = get_cached_models() {
            return Ok(cached);
        }
    }

    let api_key = get_api_key().ok_or_else(|| {
        "No API key configured. Run `mte auth <key>` or set OPENROUTER_API_KEY environment variable.\n\
         Get a key at https://openrouter.ai/keys"
            .to_string()
    })?;

    let client = reqwest::blocking::Client::new();
    let res = client
        .get(format!("{BASE_URL}/models"))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .map_err(|e| format!("HTTP request failed: {e}"))?;

    let status = res.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(
            "Invalid API key. Check your key at https://openrouter.ai/keys".to_string(),
        );
    }
    if !status.is_success() {
        return Err(format!("API error: {status}"));
    }

    let body: ORModelsResponse = res
        .json()
        .map_err(|e| format!("Failed to parse models response: {e}"))?;

    let models: Vec<CachedModel> = body.data.iter().map(|m| to_cached(m)).collect();

    set_cached_models(&models);
    Ok(models)
}

fn to_cached(m: &ORModel) -> CachedModel {
    let prompt_price = m
        .pricing
        .as_ref()
        .and_then(|p| p.prompt.as_ref())
        .and_then(|s| s.parse::<f64>().ok())
        .map(|per_token| per_token * 1_000_000.0); // Convert per-token to per-million

    let completion_price = m
        .pricing
        .as_ref()
        .and_then(|p| p.completion.as_ref())
        .and_then(|s| s.parse::<f64>().ok())
        .map(|per_token| per_token * 1_000_000.0);

    // Heuristic: model name/id containing "tool" or architecture hints
    // OpenRouter doesn't expose capabilities directly in the list endpoint,
    // so we default to false and let filtering work on what we can detect.
    let name_lower = m.name.to_lowercase();
    let id_lower = m.id.to_lowercase();
    let supports_tools = name_lower.contains("tool")
        || id_lower.contains("tool");
    let supports_structured = false; // Not reliably detectable from list endpoint

    CachedModel {
        id: m.id.clone(),
        name: m.name.clone(),
        prompt_price,
        completion_price,
        context_length: m.context_length,
        supports_tools,
        supports_structured,
    }
}

/// Run a chat completion against a model via OpenRouter.
pub fn run_completion(
    model_id: &str,
    system_prompt: &str,
    user_content: &str,
) -> Result<(ORChatResponse, u64), String> {
    let api_key = get_api_key().ok_or_else(|| {
        "No API key configured. Run `mte auth <key>` first.".to_string()
    })?;

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

    let mut messages = Vec::new();
    if !system_prompt.is_empty() {
        messages.push(serde_json::json!({
            "role": "system",
            "content": system_prompt
        }));
    }
    messages.push(serde_json::json!({
        "role": "user",
        "content": user_content
    }));

    let body = serde_json::json!({
        "model": model_id,
        "messages": messages,
        "response_format": { "type": "json_object" },
        "temperature": 0
    });

    let start = std::time::Instant::now();
    let res = client
        .post(format!("{BASE_URL}/chat/completions"))
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .map_err(|e| format!("Request failed: {e}"))?;
    let latency_ms = start.elapsed().as_millis() as u64;

    let status = res.status();
    if !status.is_success() {
        let text = res.text().unwrap_or_default();
        return Err(format!("API error {status}: {text}"));
    }

    let response: ORChatResponse = res
        .json()
        .map_err(|e| format!("Failed to parse completion response: {e}"))?;

    if let Some(ref err) = response.error {
        let msg = err
            .message
            .as_deref()
            .unwrap_or("unknown error");
        return Err(format!("OpenRouter error: {msg}"));
    }

    Ok((response, latency_ms))
}
