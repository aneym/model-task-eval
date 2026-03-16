use crate::types::ModelTaskResult;
use std::collections::HashMap;

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const CYAN: &str = "\x1b[36m";
const GRAY: &str = "\x1b[90m";

/// Strip ANSI escape sequences for visible length calculation.
fn visible_len(s: &str) -> usize {
    let mut len = 0;
    let mut in_escape = false;
    for ch in s.chars() {
        if in_escape {
            if ch.is_ascii_alphabetic() {
                in_escape = false;
            }
        } else if ch == '\x1b' {
            in_escape = true;
        } else {
            len += 1;
        }
    }
    len
}

fn pad(s: &str, width: usize, right: bool) -> String {
    let vis = visible_len(s);
    if vis >= width {
        return s.to_string();
    }
    let padding = " ".repeat(width - vis);
    if right {
        format!("{padding}{s}")
    } else {
        format!("{s}{padding}")
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}\u{2026}", &s[..max - 1])
    }
}

fn fmt_score(v: f64) -> String {
    if v >= 0.95 {
        format!("{GREEN}{v:.2}{RESET}")
    } else if v >= 0.80 {
        format!("{YELLOW}{v:.2}{RESET}")
    } else {
        format!("\x1b[31m{v:.2}{RESET}")
    }
}

fn fmt_cost(v: f64) -> String {
    if v < 0.01 {
        format!("{GREEN}${v:.4}{RESET}")
    } else if v < 0.10 {
        format!("{GREEN}${v:.3}{RESET}")
    } else if v < 1.0 {
        format!("{YELLOW}${v:.2}{RESET}")
    } else {
        format!("${v:.2}")
    }
}

fn fmt_price(v: Option<f64>) -> String {
    match v {
        Some(p) if p < 0.10 => format!("{GREEN}${p:.3}{RESET}"),
        Some(p) if p < 1.0 => format!("{GREEN}${p:.2}{RESET}"),
        Some(p) if p < 5.0 => format!("{YELLOW}${p:.2}{RESET}"),
        Some(p) => format!("${p:.2}"),
        None => format!("{DIM}-{RESET}"),
    }
}

/// Print the results scorecard after an eval run.
pub fn print_results(results: &[ModelTaskResult]) {
    // Group results by task
    let mut by_task: HashMap<String, Vec<&ModelTaskResult>> = HashMap::new();
    for r in results {
        by_task.entry(r.task_name.clone()).or_default().push(r);
    }

    for (task_name, task_results) in &by_task {
        let case_count = task_results
            .first()
            .map(|r| r.case_results.len())
            .unwrap_or(0);

        println!(
            "\n{BOLD}Task: {task_name}{RESET} ({case_count} cases)"
        );
        let line = "\u{2500}".repeat(78);
        println!("{DIM}{line}{RESET}");

        // Header
        let header = format!(
            "{}  {}  {}  {}  {}  {}",
            pad(&format!("{BOLD}Model{RESET}"), 34, false),
            pad(&format!("{BOLD}F1{RESET}"), 8, true),
            pad(&format!("{BOLD}Prec{RESET}"), 8, true),
            pad(&format!("{BOLD}Recall{RESET}"), 8, true),
            pad(&format!("{BOLD}Cost{RESET}"), 10, true),
            pad(&format!("{BOLD}Latency{RESET}"), 11, true),
        );
        println!("{header}");
        println!("{DIM}{line}{RESET}");

        // Find best F1 for highlighting
        let mut best_f1 = 0.0_f64;
        let mut best_model = String::new();
        for r in task_results {
            let (_, _, f1) = r.precision_recall_f1();
            if f1 > best_f1 {
                best_f1 = f1;
                best_model = r.model_id.clone();
            }
        }

        for r in task_results {
            let (prec, recall, f1) = r.precision_recall_f1();
            let avg_latency = r.avg_latency_ms() / 1000.0;

            let model_display = truncate(&r.model_id, 32);
            let row = format!(
                "{}  {}  {}  {}  {}  {}",
                pad(&model_display, 32, false),
                pad(&fmt_score(f1), 8, true),
                pad(&fmt_score(prec), 8, true),
                pad(&fmt_score(recall), 8, true),
                pad(&fmt_cost(r.total_cost), 10, true),
                pad(&format!("{avg_latency:.1}s avg"), 9, true),
            );
            println!("{row}");
        }

        println!("{DIM}{line}{RESET}");

        // Print field breakdown for best model
        if !best_model.is_empty() {
            if let Some(best) = task_results.iter().find(|r| r.model_id == best_model) {
                println!(
                    "\n{CYAN}Field Breakdown{RESET} ({BOLD}{}{RESET}):",
                    truncate(&best_model, 40)
                );

                let mut fields: HashMap<String, (usize, usize)> = HashMap::new();
                let mut field_order: Vec<String> = Vec::new();
                for case in &best.case_results {
                    for fs in &case.field_scores {
                        let entry = fields.entry(fs.field.clone()).or_insert_with(|| {
                            field_order.push(fs.field.clone());
                            (0, 0)
                        });
                        entry.1 += 1;
                        if fs.passed {
                            entry.0 += 1;
                        }
                    }
                }

                for field in &field_order {
                    if let Some((passed, total)) = fields.get(field) {
                        let ratio = if *total > 0 {
                            *passed as f64 / *total as f64
                        } else {
                            0.0
                        };
                        let score_str = fmt_score(ratio);
                        println!(
                            "  {}  {score_str}  {GRAY}({passed}/{total}){RESET}",
                            pad(field, 22, false),
                        );
                    }
                }
            }
        }
    }
    println!();
}

/// Print models table for the `mte models` command.
pub fn print_models_table(
    models: &[crate::types::CachedModel],
    limit: Option<usize>,
    sort: &str,
) {
    let mut sorted = models.to_vec();

    match sort {
        "cost" => sorted.sort_by(|a, b| {
            a.completion_price
                .unwrap_or(f64::MAX)
                .partial_cmp(&b.completion_price.unwrap_or(f64::MAX))
                .unwrap()
        }),
        "context" => sorted.sort_by(|a, b| {
            b.context_length
                .unwrap_or(0)
                .cmp(&a.context_length.unwrap_or(0))
        }),
        _ => sorted.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
    }

    let display = match limit {
        Some(n) if n < sorted.len() => &sorted[..n],
        _ => &sorted,
    };

    // Header
    let header = format!(
        "{}  {}  {}  {}",
        pad(&format!("{BOLD}#  {RESET}"), 5, false),
        pad(&format!("{BOLD}Model{RESET}"), 48, false),
        pad(&format!("{BOLD}In $/M{RESET}"), 10, true),
        pad(&format!("{BOLD}Out $/M{RESET}"), 10, true),
    );

    println!();
    println!("{header}  {BOLD}Context{RESET}");
    let line = "\u{2500}".repeat(90);
    println!("{DIM}{line}{RESET}");

    for (i, m) in display.iter().enumerate() {
        let rank = format!("{DIM}{}{RESET}", i + 1);
        let name = format!("{BOLD}{}{RESET}", truncate(&m.name, 46));
        let ctx = m
            .context_length
            .map(|c| {
                if c >= 1_000_000 {
                    format!("{}M", c / 1_000_000)
                } else {
                    format!("{}K", c / 1000)
                }
            })
            .unwrap_or_else(|| format!("{DIM}-{RESET}"));

        println!(
            "{}  {}  {}  {}  {GRAY}{ctx}{RESET}",
            pad(&rank, 3, false),
            pad(&name, 48, false),
            pad(&fmt_price(m.prompt_price), 10, true),
            pad(&fmt_price(m.completion_price), 10, true),
        );
    }

    println!();
    if limit.is_some_and(|n| sorted.len() > n) {
        println!(
            "{DIM}{} of {} models shown (use --limit or --all){RESET}",
            display.len(),
            sorted.len()
        );
    } else {
        println!(
            "{DIM}{} of {} models shown{RESET}",
            display.len(),
            sorted.len()
        );
    }
    println!("{DIM}Data from openrouter.ai{RESET}");
    println!();
}
