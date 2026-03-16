/// Score a single field by comparing expected vs actual using the given method.
/// Returns (passed, score) where score is 0.0..1.0.
pub fn score_field(
    method: &str,
    expected: &str,
    actual: &str,
    tolerance: Option<f64>,
    threshold: Option<f64>,
) -> (bool, f64) {
    match method {
        "exact" => score_exact(expected, actual),
        "exact_normalized" => score_exact_normalized(expected, actual),
        "numeric_tolerance" => score_numeric(expected, actual, tolerance.unwrap_or(0.01)),
        "fuzzy" => score_fuzzy(expected, actual, threshold.unwrap_or(0.80)),
        "contains" => score_contains(expected, actual),
        "date" => score_date(expected, actual),
        "phone" => score_phone(expected, actual),
        "boolean" => score_boolean(expected, actual),
        other => {
            eprintln!("  \x1b[33mUnknown scoring method: {other}, falling back to exact\x1b[0m");
            score_exact(expected, actual)
        }
    }
}

fn score_exact(expected: &str, actual: &str) -> (bool, f64) {
    let pass = expected == actual;
    (pass, if pass { 1.0 } else { 0.0 })
}

fn score_exact_normalized(expected: &str, actual: &str) -> (bool, f64) {
    let norm = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>()
            .to_lowercase()
            .trim_start_matches('0')
            .to_string()
    };
    let pass = norm(expected) == norm(actual);
    (pass, if pass { 1.0 } else { 0.0 })
}

fn score_numeric(expected: &str, actual: &str, tolerance: f64) -> (bool, f64) {
    let e = parse_number(expected);
    let a = parse_number(actual);
    match (e, a) {
        (Some(ev), Some(av)) => {
            let diff = (ev - av).abs();
            let pass = diff <= tolerance;
            let score = if pass {
                1.0
            } else if ev.abs() > 0.0 {
                (1.0 - diff / ev.abs()).max(0.0)
            } else {
                0.0
            };
            (pass, score)
        }
        _ => (false, 0.0),
    }
}

fn parse_number(s: &str) -> Option<f64> {
    // Strip common currency/formatting chars
    let cleaned: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    cleaned.parse().ok()
}

fn score_fuzzy(expected: &str, actual: &str, threshold: f64) -> (bool, f64) {
    let sim = levenshtein_similarity(
        &expected.to_lowercase(),
        &actual.to_lowercase(),
    );
    (sim >= threshold, sim)
}

fn score_contains(expected: &str, actual: &str) -> (bool, f64) {
    let e = expected.to_lowercase();
    let a = actual.to_lowercase();
    let pass = a.contains(&e) || e.contains(&a);
    (pass, if pass { 1.0 } else { 0.0 })
}

fn score_date(expected: &str, actual: &str) -> (bool, f64) {
    match (parse_date(expected), parse_date(actual)) {
        (Some(ed), Some(ad)) => {
            let pass = ed == ad;
            (pass, if pass { 1.0 } else { 0.0 })
        }
        _ => {
            // Fallback to normalized exact
            score_exact_normalized(expected, actual)
        }
    }
}

/// Parse common date formats into (year, month, day)
fn parse_date(s: &str) -> Option<(i32, u32, u32)> {
    let s = s.trim();

    // Try ISO: 2026-03-27
    if let Some((y, rest)) = s.split_once('-') {
        if let (Ok(year), Some((m, d))) = (y.parse::<i32>(), rest.split_once('-')) {
            if let (Ok(month), Ok(day)) = (m.parse::<u32>(), d.parse::<u32>()) {
                return Some((year, month, day));
            }
        }
    }

    // Try US: 03/27/2026 or 3/27/2026
    if s.contains('/') {
        let parts: Vec<&str> = s.split('/').collect();
        if parts.len() == 3 {
            if let (Ok(m), Ok(d), Ok(y)) = (
                parts[0].parse::<u32>(),
                parts[1].parse::<u32>(),
                parts[2].parse::<i32>(),
            ) {
                return Some((y, m, d));
            }
        }
    }

    // Try "Month Day, Year" like "March 27, 2026"
    let months = [
        "january", "february", "march", "april", "may", "june",
        "july", "august", "september", "october", "november", "december",
    ];
    let lower = s.to_lowercase();
    for (i, month_name) in months.iter().enumerate() {
        if lower.starts_with(month_name) {
            let rest = &lower[month_name.len()..];
            let digits: String = rest.chars().filter(|c| c.is_ascii_digit() || *c == ' ').collect();
            let nums: Vec<&str> = digits.split_whitespace().collect();
            if nums.len() == 2 {
                if let (Ok(day), Ok(year)) = (nums[0].parse::<u32>(), nums[1].parse::<i32>()) {
                    return Some((year, (i + 1) as u32, day));
                }
            }
        }
    }

    None
}

fn score_phone(expected: &str, actual: &str) -> (bool, f64) {
    let digits = |s: &str| -> String {
        s.chars().filter(|c| c.is_ascii_digit()).collect()
    };
    let e = digits(expected);
    let a = digits(actual);
    // Compare last 10 digits
    let e_tail = if e.len() >= 10 { &e[e.len() - 10..] } else { &e };
    let a_tail = if a.len() >= 10 { &a[a.len() - 10..] } else { &a };
    let pass = e_tail == a_tail && !e_tail.is_empty();
    (pass, if pass { 1.0 } else { 0.0 })
}

fn score_boolean(expected: &str, actual: &str) -> (bool, f64) {
    let to_bool = |s: &str| -> Option<bool> {
        match s.trim().to_lowercase().as_str() {
            "true" | "yes" | "1" | "y" | "on" => Some(true),
            "false" | "no" | "0" | "n" | "off" => Some(false),
            _ => None,
        }
    };
    match (to_bool(expected), to_bool(actual)) {
        (Some(e), Some(a)) => {
            let pass = e == a;
            (pass, if pass { 1.0 } else { 0.0 })
        }
        _ => (false, 0.0),
    }
}

/// Levenshtein similarity ratio: 1.0 = identical, 0.0 = completely different
fn levenshtein_similarity(a: &str, b: &str) -> f64 {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let a_len = a_chars.len();
    let b_len = b_chars.len();

    if a_len == 0 && b_len == 0 {
        return 1.0;
    }
    if a_len == 0 || b_len == 0 {
        return 0.0;
    }

    let mut prev: Vec<usize> = (0..=b_len).collect();
    let mut curr = vec![0; b_len + 1];

    for i in 1..=a_len {
        curr[0] = i;
        for j in 1..=b_len {
            let cost = if a_chars[i - 1] == b_chars[j - 1] { 0 } else { 1 };
            curr[j] = (prev[j] + 1)
                .min(curr[j - 1] + 1)
                .min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let distance = prev[b_len];
    let max_len = a_len.max(b_len);
    1.0 - (distance as f64 / max_len as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exact() {
        assert_eq!(score_exact("hello", "hello"), (true, 1.0));
        assert_eq!(score_exact("hello", "Hello"), (false, 0.0));
    }

    #[test]
    fn test_exact_normalized() {
        assert_eq!(score_exact_normalized("338-798-218", "338798218"), (true, 1.0));
        assert_eq!(score_exact_normalized(" 0042 ", "42"), (true, 1.0));
    }

    #[test]
    fn test_numeric() {
        assert!(score_numeric("60.51", "60.51", 0.01).0);
        assert!(score_numeric("60.51", "60.515", 0.01).0);
        assert!(!score_numeric("60.51", "61.00", 0.01).0);
        assert!(score_numeric("$60.51", "60.51", 0.01).0);
    }

    #[test]
    fn test_fuzzy() {
        let (pass, score) = score_fuzzy("123 Main St, Chicago IL 60601", "123 Main Street, Chicago IL 60601", 0.80);
        assert!(pass);
        assert!(score > 0.80);
    }

    #[test]
    fn test_contains() {
        assert!(score_contains("Main St", "123 Main St, Chicago").0);
        assert!(score_contains("123 Main St, Chicago", "Main St").0);
    }

    #[test]
    fn test_date() {
        assert!(score_date("03/27/2026", "2026-03-27").0);
        assert!(score_date("March 27, 2026", "03/27/2026").0);
    }

    #[test]
    fn test_phone() {
        assert!(score_phone("(312) 555-1234", "3125551234").0);
        assert!(score_phone("+1-312-555-1234", "312-555-1234").0);
    }

    #[test]
    fn test_boolean() {
        assert!(score_boolean("true", "yes").0);
        assert!(score_boolean("false", "0").0);
        assert!(!score_boolean("true", "false").0);
    }

    #[test]
    fn test_levenshtein() {
        assert!((levenshtein_similarity("kitten", "sitting") - 0.571).abs() < 0.01);
        assert_eq!(levenshtein_similarity("hello", "hello"), 1.0);
        assert_eq!(levenshtein_similarity("", ""), 1.0);
    }
}
