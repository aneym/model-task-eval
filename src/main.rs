#[allow(dead_code)]
mod api;
mod cache;
mod config;
mod eval;
mod format;
mod scoring;
#[allow(dead_code)]
mod types;

use clap::{Parser, Subcommand};

use api::fetch_models;
use cache::{clear_cache, get_cache_age};
use config::{get_api_key, get_api_key_source, load_config, save_config};
use eval::{load_eval_config, run_eval, run_judge};
use format::{print_models_table, print_results};

#[derive(Parser)]
#[command(
    name = "mte",
    about = "Evaluate LLM performance on your specific tasks via OpenRouter — quality, cost, latency",
    version = "0.1.0"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List available OpenRouter models with pricing
    Models {
        /// Sort by: cost, name, context
        #[arg(short, long, default_value = "name")]
        sort: String,

        /// Filter models by name substring (case-insensitive)
        #[arg(short, long)]
        filter: Option<String>,

        /// Filter by capability: "tools" or "structured_outputs"
        #[arg(long)]
        supports: Option<String>,

        /// Number of models to show (default: 30)
        #[arg(short = 'n', long, default_value = "30")]
        limit: usize,

        /// Show all models (no limit)
        #[arg(short, long)]
        all: bool,

        /// Force refresh from API (ignores 24h cache)
        #[arg(long)]
        refresh: bool,
    },

    /// Run evaluation against models defined in config
    Run {
        /// Path to config file (default: ./mte.toml)
        #[arg(short, long, default_value = "./mte.toml")]
        config: String,
    },

    /// Set or show OpenRouter API key
    Auth {
        /// API key to save (omit to show current status)
        key: Option<String>,

        /// Path to a .env file containing OPENROUTER_API_KEY
        #[arg(long)]
        env_file: Option<String>,

        /// Remove stored key and env-file reference
        #[arg(long)]
        clear: bool,
    },

    /// Show cache status or clear it
    Cache {
        /// Clear the model list cache
        #[arg(long)]
        clear: bool,
    },

    /// Generate a starter mte.toml config file
    Init,
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Models {
            sort,
            filter,
            supports,
            limit,
            all,
            refresh,
        } => {
            let valid_sorts = ["cost", "name", "context"];
            if !valid_sorts.contains(&sort.as_str()) {
                return Err(format!(
                    "Invalid sort key '{sort}'. Valid: {}",
                    valid_sorts.join(", ")
                ));
            }

            let mut models = fetch_models(refresh)?;

            // Apply filters
            if let Some(ref term) = filter {
                let t = term.to_lowercase();
                models.retain(|m| {
                    m.name.to_lowercase().contains(&t) || m.id.to_lowercase().contains(&t)
                });
            }

            if let Some(ref cap) = supports {
                match cap.as_str() {
                    "tools" => models.retain(|m| m.supports_tools),
                    "structured_outputs" => models.retain(|m| m.supports_structured),
                    other => {
                        return Err(format!(
                            "Unknown capability '{other}'. Valid: tools, structured_outputs"
                        ))
                    }
                }
            }

            let display_limit = if all { None } else { Some(limit) };
            print_models_table(&models, display_limit, &sort);

            if let Some(age) = get_cache_age() {
                println!("  \x1b[90mCache: {age}\x1b[0m\n");
            }
        }

        Commands::Run { config: config_path } => {
            let eval_config = load_eval_config(&config_path)?;

            if eval_config.tasks.is_empty() {
                return Err("No tasks defined in config.".to_string());
            }
            if eval_config.models.is_empty() {
                return Err("No models defined in config.".to_string());
            }

            // Ensure we have an API key
            if get_api_key().is_none() {
                return Err(
                    "No API key configured. Run `mte auth <key>` first.".to_string(),
                );
            }

            // Fetch model info for pricing
            let models_info = fetch_models(false).unwrap_or_default();

            // Resolve config directory for relative paths
            let config_dir = std::path::Path::new(&config_path)
                .parent()
                .unwrap_or(std::path::Path::new("."));

            let results = run_eval(&eval_config, config_dir, &models_info);

            print_results(&results);

            // Run judge if configured
            if let Some(ref eval_section) = eval_config.eval {
                if let Some(ref judge_model) = eval_section.judge_model {
                    if let Some(review) = run_judge(judge_model, &results) {
                        println!("\n\x1b[1m\x1b[36mJudge Review ({judge_model}):\x1b[0m");
                        println!("{review}");
                    }
                }
            }
        }

        Commands::Auth {
            key,
            env_file,
            clear,
        } => {
            if clear {
                let mut cfg = load_config();
                cfg.api_key = None;
                cfg.env_file = None;
                save_config(&cfg);
                println!("\x1b[32mConfig cleared.\x1b[0m");
            } else if let Some(path) = env_file {
                let expanded = if path.starts_with('~') {
                    dirs::home_dir()
                        .map(|h| path.replacen('~', &h.to_string_lossy(), 1))
                        .unwrap_or_else(|| path.clone())
                } else {
                    path.clone()
                };
                if !std::path::Path::new(&expanded).exists() {
                    return Err(format!("File not found: {path}"));
                }
                let mut cfg = load_config();
                cfg.env_file = Some(path.clone());
                cfg.api_key = None;
                save_config(&cfg);
                match get_api_key() {
                    Some(_) => println!(
                        "\x1b[32mEnv file saved. OPENROUTER_API_KEY found in {path}\x1b[0m"
                    ),
                    None => println!(
                        "\x1b[33mWarning: env file saved but OPENROUTER_API_KEY not found in {path}\x1b[0m"
                    ),
                }
            } else if let Some(key) = key {
                let mut cfg = load_config();
                cfg.api_key = Some(key);
                cfg.env_file = None;
                save_config(&cfg);
                println!("\x1b[32mAPI key saved.\x1b[0m");
            } else {
                match get_api_key() {
                    Some(current) => {
                        let masked = format!(
                            "{}...{}",
                            &current[..current.len().min(6)],
                            &current[current.len().saturating_sub(4)..]
                        );
                        println!("Current API key: {masked}");
                        println!("Source: {}", get_api_key_source());
                        let cfg = load_config();
                        if let Some(ref path) = cfg.env_file {
                            println!("Env file: {path}");
                        }
                    }
                    None => {
                        println!("No API key configured.\n");
                        println!("Options:");
                        println!(
                            "  mte auth <key>                        Save key directly"
                        );
                        println!(
                            "  mte auth --env-file ~/.openclaw/.env  Read from .env file"
                        );
                        println!(
                            "  export OPENROUTER_API_KEY=<key>        Environment variable\n"
                        );
                        println!("Get a key at https://openrouter.ai/keys");
                    }
                }
            }
        }

        Commands::Cache { clear } => {
            if clear {
                let cleared = clear_cache();
                println!(
                    "{}",
                    if cleared {
                        "Cache cleared."
                    } else {
                        "No cache to clear."
                    }
                );
            } else {
                match get_cache_age() {
                    Some(age) => println!("Cache age: {age}"),
                    None => println!("No cache (will fetch on next request)"),
                }
            }
        }

        Commands::Init => {
            let output_path = "mte.toml";
            if std::path::Path::new(output_path).exists() {
                return Err(format!(
                    "{output_path} already exists. Remove it first or use a different directory."
                ));
            }

            let template = r##"# mte.toml — Model Task Eval configuration
#
# This file defines which tasks to evaluate, how to score them,
# and which models to test. Run with: mte run

# ── Global eval settings ─────────────────────────────────────────
[eval]
# Optional: an LLM judge that reviews all results at the end.
# This model gets a summary of every model's scores and writes
# a qualitative comparison. Remove or comment out to skip.
# judge_model = "anthropic/claude-opus-4-6"

# ── Tasks ─────────────────────────────────────────────────────────
# Each [[tasks]] block defines one evaluation task.
# You can have multiple tasks in a single config.

[[tasks]]
name = "my-extraction-task"

# Path to the system/user prompt file (relative to this config file).
# This prompt is sent as the system message for every test case.
prompt_file = "prompts/extraction.txt"

# Directory containing test case JSON files (relative to this config).
# Each file should have: { "input": "...", "expected": { ... } }
cases_dir = "cases/extraction/"

# Optional: JSON schema file for validating response structure
# schema_file = "schemas/extraction.json"

# ── Scoring rules ────────────────────────────────────────────────
# Each [[tasks.scoring]] block scores one field from the model's
# JSON response against the expected value in the test case.
#
# Available methods:
#   exact              — case-sensitive exact match
#   exact_normalized   — strip whitespace/dashes/leading zeros, then compare
#   numeric_tolerance  — parse as float, pass if within tolerance (default 0.01)
#   fuzzy              — Levenshtein similarity, pass if >= threshold (default 0.80)
#   contains           — expected is substring of actual (or vice versa)
#   date               — parse dates in various formats, compare
#   phone              — strip to digits, compare last 10
#   boolean            — normalize true/yes/1 etc, then compare

[[tasks.scoring]]
field = "accountNumber"
method = "exact_normalized"

[[tasks.scoring]]
field = "amount"
method = "numeric_tolerance"
tolerance = 0.01

[[tasks.scoring]]
field = "address"
method = "fuzzy"
threshold = 0.80

[[tasks.scoring]]
field = "status"
method = "exact"

# ── Models ────────────────────────────────────────────────────────
# Each [[models]] block specifies an OpenRouter model ID to test.
# Use `mte models` to browse available models and their pricing.

[[models]]
id = "google/gemini-2.5-flash"

[[models]]
id = "anthropic/claude-sonnet-4"

[[models]]
id = "openai/gpt-4o-mini"
"##;

            std::fs::write(output_path, template)
                .map_err(|e| format!("Failed to write {output_path}: {e}"))?;

            println!("\x1b[32mCreated {output_path}\x1b[0m");
            println!();
            println!("Next steps:");
            println!("  1. Create your prompt file (e.g., prompts/extraction.txt)");
            println!("  2. Create test cases in cases/extraction/*.json");
            println!("  3. Edit mte.toml to configure scoring fields and models");
            println!("  4. Run: mte run");
        }
    }

    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("\x1b[31mError: {e}\x1b[0m");
        std::process::exit(1);
    }
}
