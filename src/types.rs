use std::collections::HashMap;

use serde::{Deserialize, Serialize};

// ── Config file (mte.toml / mte.json) ──────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct EvalConfig {
    pub eval: Option<EvalSection>,
    #[serde(rename = "tasks", default)]
    pub tasks: Vec<TaskConfig>,
    #[serde(rename = "models", default)]
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EvalSection {
    pub judge_model: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaskConfig {
    pub name: String,
    pub prompt_file: String,
    pub cases_dir: String,
    pub schema_file: Option<String>,
    #[serde(default)]
    pub scoring: Vec<ScoringRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScoringRule {
    pub field: String,
    pub method: String,
    pub tolerance: Option<f64>,
    pub threshold: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelEntry {
    pub id: String,
}

// ── Test case ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct TestCase {
    pub input: String,
    pub expected: HashMap<String, serde_json::Value>,
}

// ── App config (auth) ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    #[serde(rename = "apiKey", skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(rename = "envFile", skip_serializing_if = "Option::is_none")]
    pub env_file: Option<String>,
}

// ── OpenRouter API types ────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct ORModel {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub pricing: Option<ORPricing>,
    pub context_length: Option<u64>,
    #[serde(default)]
    pub architecture: Option<ORArchitecture>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORPricing {
    pub prompt: Option<String>,
    pub completion: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORArchitecture {
    pub modality: Option<String>,
    pub tokenizer: Option<String>,
    pub instruct_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORModelsResponse {
    pub data: Vec<ORModel>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORChatResponse {
    pub choices: Option<Vec<ORChoice>>,
    pub usage: Option<ORUsage>,
    pub error: Option<ORError>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORChoice {
    pub message: Option<ORMessage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORMessage {
    pub content: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORUsage {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ORError {
    pub message: Option<String>,
    pub code: Option<serde_json::Value>,
}

// ── Model list cache ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheData {
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    pub models: Vec<CachedModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedModel {
    pub id: String,
    pub name: String,
    pub prompt_price: Option<f64>,
    pub completion_price: Option<f64>,
    pub context_length: Option<u64>,
    pub supports_tools: bool,
    pub supports_structured: bool,
}

// ── Evaluation results ──────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct FieldScore {
    pub field: String,
    pub passed: bool,
    pub score: f64,
    pub expected: String,
    pub actual: String,
}

#[derive(Debug, Clone)]
pub struct CaseResult {
    pub case_name: String,
    pub field_scores: Vec<FieldScore>,
    pub latency_ms: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub raw_response: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ModelTaskResult {
    pub model_id: String,
    pub task_name: String,
    pub case_results: Vec<CaseResult>,
    pub total_cost: f64,
}

impl ModelTaskResult {
    pub fn avg_latency_ms(&self) -> f64 {
        let valid: Vec<_> = self
            .case_results
            .iter()
            .filter(|c| c.error.is_none())
            .collect();
        if valid.is_empty() {
            return 0.0;
        }
        valid.iter().map(|c| c.latency_ms as f64).sum::<f64>() / valid.len() as f64
    }

    pub fn field_accuracy(&self, field: &str) -> (usize, usize) {
        let mut passed = 0;
        let mut total = 0;
        for case in &self.case_results {
            if case.error.is_some() {
                continue;
            }
            for fs in &case.field_scores {
                if fs.field == field {
                    total += 1;
                    if fs.passed {
                        passed += 1;
                    }
                }
            }
        }
        (passed, total)
    }

    pub fn precision_recall_f1(&self) -> (f64, f64, f64) {
        let mut tp = 0;
        let mut fp = 0;
        let mut fn_count = 0;

        for case in &self.case_results {
            if case.error.is_some() {
                // Count all expected fields as false negatives
                fn_count += case.field_scores.len();
                continue;
            }
            for fs in &case.field_scores {
                if fs.passed {
                    tp += 1;
                } else if fs.actual.is_empty() || fs.actual == "null" {
                    fn_count += 1;
                } else {
                    fp += 1;
                    // Also a missed correct answer
                    fn_count += 1;
                }
            }
        }

        let precision = if tp + fp > 0 {
            tp as f64 / (tp + fp) as f64
        } else {
            0.0
        };
        let recall = if tp + fn_count > 0 {
            tp as f64 / (tp + fn_count) as f64
        } else {
            0.0
        };
        let f1 = if precision + recall > 0.0 {
            2.0 * precision * recall / (precision + recall)
        } else {
            0.0
        };

        (precision, recall, f1)
    }
}
