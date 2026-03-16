# mte — Model Task Eval

A CLI tool that evaluates which LLM performs best on **your specific tasks**. Define prompts, test cases, and scoring rules, then run the same inputs through multiple models via [OpenRouter](https://openrouter.ai). Get a ranked scorecard with quality (F1/precision/recall per field), cost, and latency — so you pick the right model with data, not vibes.

## Install

```bash
cargo install model-task-eval
```

Or build from source:

```bash
git clone https://github.com/aneym/model-task-eval
cd model-task-eval
cargo install --path .
```

## Quick Start

### 1. Authenticate

```bash
# Option A: save key directly
mte auth sk-or-v1-abc123...

# Option B: point to an existing .env file
mte auth --env-file ~/.openclaw/.env

# Option C: environment variable
export OPENROUTER_API_KEY=sk-or-v1-abc123...
```

Get a key at [openrouter.ai/keys](https://openrouter.ai/keys). Free tier works.

### 2. Initialize a config

```bash
mte init
```

This creates `mte.toml` with a commented starter config.

### 3. Create your prompt and test cases

```
my-project/
  mte.toml
  prompts/
    extraction.txt          # Your system prompt
  cases/
    extraction/
      case-001.json         # Test case with input + expected output
      case-002.json
      ...
```

Each test case is a JSON file:

```json
{
  "input": "Here is a utility bill from ComEd for account #338798218...",
  "expected": {
    "accountNumber": "338798218",
    "billAmount": "60.51",
    "serviceAddress": "123 Main St, Chicago IL 60601",
    "planName": "Unlimited Plus",
    "accountStatus": "active_customer"
  }
}
```

### 4. Run the evaluation

```bash
mte run
```

## Config Reference

### `mte.toml`

```toml
[eval]
judge_model = "anthropic/claude-opus-4-6"  # Optional: LLM judge for qualitative review

[[tasks]]
name = "email-extraction"
prompt_file = "prompts/extraction.txt"     # System prompt sent with every case
cases_dir = "cases/extraction/"            # Directory of test case JSON files
# schema_file = "schemas/extraction.json"  # Optional: JSON schema for validation

[[tasks.scoring]]
field = "accountNumber"
method = "exact_normalized"

[[tasks.scoring]]
field = "billAmount"
method = "numeric_tolerance"
tolerance = 0.01

[[tasks.scoring]]
field = "serviceAddress"
method = "fuzzy"
threshold = 0.80

[[tasks.scoring]]
field = "planName"
method = "fuzzy"
threshold = 0.75

[[tasks.scoring]]
field = "accountStatus"
method = "exact"

[[models]]
id = "google/gemini-2.5-flash"

[[models]]
id = "x-ai/grok-4.1-fast"

[[models]]
id = "xiaomi/mimo-v2-flash"
```

## Scoring Methods

| Method              | Description                                                   | Parameters                  |
| ------------------- | ------------------------------------------------------------- | --------------------------- |
| `exact`             | Case-sensitive exact match                                    | —                           |
| `exact_normalized`  | Strip whitespace, dashes, leading zeros, then compare         | —                           |
| `numeric_tolerance` | Parse as float, pass if within tolerance                      | `tolerance` (default: 0.01) |
| `fuzzy`             | Levenshtein similarity ratio, pass if >= threshold            | `threshold` (default: 0.80) |
| `contains`          | Expected is substring of actual (or vice versa)               | —                           |
| `date`              | Parse both to date (handles "03/27/2026" vs "March 27, 2026") | —                           |
| `phone`             | Strip to digits, compare last 10                              | —                           |
| `boolean`           | Normalize "true"/"yes"/"1" etc, then compare                  | —                           |

## Example Output

```
Task: email-extraction (50 cases)
──────────────────────────────────────────────────────────────────────────────
Model                             F1     Prec   Recall    Cost      Latency
──────────────────────────────────────────────────────────────────────────────
google/gemini-2.5-flash           0.87   0.91   0.83     $0.12     1.2s avg
x-ai/grok-4.1-fast               0.92   0.94   0.90     $0.08     0.9s avg
xiaomi/mimo-v2-flash              0.89   0.88   0.90     $0.04     1.5s avg
──────────────────────────────────────────────────────────────────────────────

Field Breakdown (grok-4.1-fast):
  accountNumber           1.00  (50/50)
  billAmount              0.98  (49/50)
  serviceAddress          0.88  (44/50)
  planName                0.82  (41/50)
  accountStatus           0.96  (48/50)
```

## Commands

| Command                             | Description                         |
| ----------------------------------- | ----------------------------------- |
| `mte auth [key]`                    | Set or show API key                 |
| `mte auth --env-file <path>`        | Read key from .env file             |
| `mte auth --clear`                  | Remove stored credentials           |
| `mte models`                        | List OpenRouter models with pricing |
| `mte models --filter gemini`        | Filter by name                      |
| `mte models --sort cost`            | Sort by: `cost`, `name`, `context`  |
| `mte models --limit 10`             | Limit results                       |
| `mte run`                           | Run evaluation (reads `./mte.toml`) |
| `mte run --config path/to/mte.toml` | Run with custom config              |
| `mte init`                          | Generate starter config             |
| `mte cache`                         | Show cache status                   |
| `mte cache --clear`                 | Clear model list cache              |

## Using with `aa` CLI

Use [`aa`](https://github.com/aneym/artificial-analysis-cli) (Artificial Analysis CLI) to find candidate models by benchmarks and pricing, then use `mte` to test them on your actual workload:

```bash
# Find cheap, high-quality models
aa models --sort value --cheap

# Pick 3-4 candidates, add to mte.toml, then:
mte run
```

`aa` tells you which models are _generally_ good. `mte` tells you which model is best _for your task_.

## How It Works

1. Reads your config (`mte.toml`) for tasks, scoring rules, and models
2. For each task x model x test case: sends the prompt + input to OpenRouter
3. Parses the JSON response and scores each field using the configured method
4. Tracks latency (wall clock), cost (from token usage x model pricing), and accuracy
5. Prints a ranked scorecard with F1, precision, recall, cost, and latency
6. Optionally runs a judge model for qualitative review

All completions use `temperature: 0` and `response_format: json_object` for deterministic, parseable outputs.

## API Key

Just needs an [OpenRouter](https://openrouter.ai) key. Free tier works for small evaluations. Pricing varies per model — `mte models` shows current rates.

## Contributing

PRs welcome. Some ideas for future work:

- **JSON output mode** (`--output json`) for CI integration
- **Chat/conversation mode** — multi-turn evaluations
- **Agentic/tool-calling mode** — test function calling accuracy
- **Parallel execution** — run multiple models concurrently
- **Schema validation** — validate response structure against JSON schema
- **Retry logic** — automatic retry on rate limits with backoff
- **Historical tracking** — store results over time, show regressions
- **Cost budgets** — abort if spend exceeds a limit

## License

MIT
