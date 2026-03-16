use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::api::run_completion;
use crate::scoring::score_field;
use crate::types::{
    CachedModel, CaseResult, EvalConfig, FieldScore, ModelTaskResult, ScoringRule, TestCase,
};

/// Load eval config from a TOML or JSON file.
pub fn load_eval_config(path: &str) -> Result<EvalConfig, String> {
    let content =
        fs::read_to_string(path).map_err(|e| format!("Failed to read config {path}: {e}"))?;

    if path.ends_with(".json") {
        serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse JSON config: {e}"))
    } else {
        toml::from_str(&content).map_err(|e| format!("Failed to parse TOML config: {e}"))
    }
}

/// Load test cases from a directory of JSON files.
fn load_test_cases(cases_dir: &str, config_dir: &Path) -> Result<Vec<(String, TestCase)>, String> {
    let dir = config_dir.join(cases_dir);
    if !dir.exists() {
        return Err(format!("Cases directory not found: {}", dir.display()));
    }

    let mut cases = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| format!("Failed to read cases dir: {e}"))?
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|ext| ext == "json")
        })
        .collect();

    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let content = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read case {}: {e}", path.display()))?;
        let case: TestCase = serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse case {}: {e}", path.display()))?;
        cases.push((name, case));
    }

    if cases.is_empty() {
        return Err(format!(
            "No JSON test cases found in {}",
            dir.display()
        ));
    }

    Ok(cases)
}

/// Run evaluation for all tasks and models.
pub fn run_eval(
    config: &EvalConfig,
    config_dir: &Path,
    models_info: &[CachedModel],
) -> Vec<ModelTaskResult> {
    let mut all_results = Vec::new();

    for task in &config.tasks {
        // Load prompt
        let prompt_path = config_dir.join(&task.prompt_file);
        let prompt = match fs::read_to_string(&prompt_path) {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "\x1b[31mFailed to read prompt {}: {e}\x1b[0m",
                    prompt_path.display()
                );
                continue;
            }
        };

        // Load test cases
        let cases = match load_test_cases(&task.cases_dir, config_dir) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("\x1b[31m{e}\x1b[0m");
                continue;
            }
        };

        let total_cases = cases.len();
        println!(
            "\n\x1b[1mTask: {}\x1b[0m ({total_cases} cases)",
            task.name
        );

        for model in &config.models {
            println!(
                "\n  \x1b[36m{}\x1b[0m",
                model.id
            );

            let model_info = models_info.iter().find(|m| m.id == model.id);
            let prompt_price_per_token = model_info
                .and_then(|m| m.prompt_price)
                .map(|p| p / 1_000_000.0)
                .unwrap_or(0.0);
            let completion_price_per_token = model_info
                .and_then(|m| m.completion_price)
                .map(|p| p / 1_000_000.0)
                .unwrap_or(0.0);

            let mut case_results = Vec::new();
            let mut total_cost = 0.0;

            for (i, (case_name, case)) in cases.iter().enumerate() {
                eprint!(
                    "    [{}/{}] {case_name}... ",
                    i + 1,
                    total_cases
                );

                let result = run_single_case(
                    &model.id,
                    &prompt,
                    case,
                    &task.scoring,
                    prompt_price_per_token,
                    completion_price_per_token,
                );

                match &result.error {
                    Some(err) => eprintln!("\x1b[31mERROR: {err}\x1b[0m"),
                    None => {
                        let passed = result.field_scores.iter().filter(|f| f.passed).count();
                        let total = result.field_scores.len();
                        eprintln!(
                            "\x1b[32m{passed}/{total} fields\x1b[0m  ({:.1}s)",
                            result.latency_ms as f64 / 1000.0
                        );
                    }
                }

                total_cost += result.prompt_tokens as f64 * prompt_price_per_token
                    + result.completion_tokens as f64 * completion_price_per_token;

                case_results.push(result);
            }

            all_results.push(ModelTaskResult {
                model_id: model.id.clone(),
                task_name: task.name.clone(),
                case_results,
                total_cost,
            });
        }
    }

    all_results
}

fn run_single_case(
    model_id: &str,
    prompt: &str,
    case: &TestCase,
    scoring_rules: &[ScoringRule],
    prompt_price_per_token: f64,
    completion_price_per_token: f64,
) -> CaseResult {
    let _ = prompt_price_per_token;
    let _ = completion_price_per_token;

    let (response, latency_ms) = match run_completion(model_id, prompt, &case.input) {
        Ok(r) => r,
        Err(e) => {
            return CaseResult {
                case_name: String::new(),
                field_scores: Vec::new(),
                latency_ms: 0,
                prompt_tokens: 0,
                completion_tokens: 0,
                raw_response: None,
                error: Some(e),
            };
        }
    };

    let prompt_tokens = response
        .usage
        .as_ref()
        .and_then(|u| u.prompt_tokens)
        .unwrap_or(0);
    let completion_tokens = response
        .usage
        .as_ref()
        .and_then(|u| u.completion_tokens)
        .unwrap_or(0);

    let raw_content = response
        .choices
        .as_ref()
        .and_then(|c| c.first())
        .and_then(|c| c.message.as_ref())
        .and_then(|m| m.content.clone())
        .unwrap_or_default();

    // Parse response as JSON
    let actual: HashMap<String, serde_json::Value> = match serde_json::from_str(&raw_content) {
        Ok(v) => v,
        Err(e) => {
            return CaseResult {
                case_name: String::new(),
                field_scores: Vec::new(),
                latency_ms,
                prompt_tokens,
                completion_tokens,
                raw_response: Some(raw_content),
                error: Some(format!("Failed to parse response as JSON: {e}")),
            };
        }
    };

    // Score each field
    let mut field_scores = Vec::new();
    for rule in scoring_rules {
        let expected_val = case
            .expected
            .get(&rule.field)
            .map(|v| json_value_to_string(v))
            .unwrap_or_default();

        let actual_val = actual
            .get(&rule.field)
            .map(|v| json_value_to_string(v))
            .unwrap_or_default();

        let (passed, score) = score_field(
            &rule.method,
            &expected_val,
            &actual_val,
            rule.tolerance,
            rule.threshold,
        );

        field_scores.push(FieldScore {
            field: rule.field.clone(),
            passed,
            score,
            expected: expected_val,
            actual: actual_val,
        });
    }

    CaseResult {
        case_name: String::new(),
        field_scores,
        latency_ms,
        prompt_tokens,
        completion_tokens,
        raw_response: Some(raw_content),
        error: None,
    }
}

fn json_value_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Run judge model for qualitative review of results.
pub fn run_judge(judge_model: &str, results: &[ModelTaskResult]) -> Option<String> {
    let mut summary = String::from("Here are the evaluation results for multiple LLM models on extraction tasks. ");
    summary.push_str("Please provide a qualitative review comparing the models, noting strengths, weaknesses, and recommendations.\n\n");

    for result in results {
        summary.push_str(&format!(
            "## Model: {} | Task: {}\n",
            result.model_id, result.task_name
        ));
        let (prec, recall, f1) = result.precision_recall_f1();
        summary.push_str(&format!(
            "F1: {f1:.2}, Precision: {prec:.2}, Recall: {recall:.2}\n"
        ));
        summary.push_str(&format!(
            "Cost: ${:.4}, Avg latency: {:.0}ms\n",
            result.total_cost,
            result.avg_latency_ms()
        ));

        // Field breakdown
        let mut fields: HashMap<String, (usize, usize)> = HashMap::new();
        for case in &result.case_results {
            for fs in &case.field_scores {
                let entry = fields.entry(fs.field.clone()).or_insert((0, 0));
                entry.1 += 1;
                if fs.passed {
                    entry.0 += 1;
                }
            }
        }
        for (field, (passed, total)) in &fields {
            summary.push_str(&format!(
                "  {field}: {passed}/{total} ({:.0}%)\n",
                *passed as f64 / *total as f64 * 100.0
            ));
        }
        summary.push('\n');
    }

    println!("\n\x1b[1mRunning judge model: {judge_model}\x1b[0m...");

    match run_completion(judge_model, "You are an expert evaluator of LLM extraction quality.", &summary) {
        Ok((response, _)) => {
            response
                .choices
                .as_ref()
                .and_then(|c| c.first())
                .and_then(|c| c.message.as_ref())
                .and_then(|m| m.content.clone())
        }
        Err(e) => {
            eprintln!("\x1b[31mJudge model failed: {e}\x1b[0m");
            None
        }
    }
}
