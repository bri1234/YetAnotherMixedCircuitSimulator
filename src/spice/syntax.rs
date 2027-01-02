//! Lexical rules shared by element cards, sources and transient controls.
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

pub struct Card {
    pub line: usize,
    pub text: String,
}
impl Card {
    pub fn fields(&self) -> impl Iterator<Item = &str> {
        self.text
            .split(|c: char| c.is_whitespace() || "(),=".contains(c))
            .filter(|s| !s.is_empty())
    }
    /// Retain the original card for diagnostics, even after conversion.
    pub fn context(&self) -> crate::SourceLine {
        crate::SourceLine {
            ltspice: false,
            number: self.line,
            card: self.text.clone(),
        }
    }
}

/// Keep title-less exports as well as traditional decks starting with a title.
/// A component-like first line must never disappear just because it is unsupported.
fn title(s: &str) -> bool {
    let mut fields = s.split_whitespace();
    let name = fields.next().unwrap_or("");
    if name.starts_with(['.', '+']) || name.contains(|c: char| c.is_ascii_digit()) {
        return false;
    }
    if fields.clone().any(|token| {
        token == "0" || token.eq_ignore_ascii_case("gnd") || token.eq_ignore_ascii_case("dc")
    }) {
        return false;
    }
    let Some(value) = fields.nth(2) else {
        return true;
    };
    // Keep model references even when all terminals have symbolic names.
    let model_card = match name.as_bytes()[0].to_ascii_uppercase() {
        b'D' | b'X' => true,
        b'Q' => fields.next().is_some(),
        b'M' => fields.nth(1).is_some(),
        _ => false,
    };
    !model_card
        && !value.starts_with(['{', '\''])
        && number(value).is_err()
        && !s.contains(['(', ')', '='])
}

pub fn cards(input: &str) -> Result<Vec<Card>> {
    let mut cards: Vec<Card> = Vec::new();
    for (i, line) in input.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.split([';', '$']).next().unwrap().trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        if line.eq_ignore_ascii_case(".end") {
            break;
        }
        if let Some(extra) = line.strip_prefix('+') {
            let prev = cards.last_mut().ok_or_else(|| {
                crate::SourceLine {
                    ltspice: false,
                    number: i + 1,
                    card: line.to_string(),
                }
                .issue(crate::InputKind::Syntax, "orphan continuation")
            })?;
            prev.text.push(' ');
            prev.text.push_str(extra.trim());
        } else if !(i == 0 && title(line)) {
            cards.push(Card {
                line: i + 1,
                text: line.into(),
            });
        }
    }
    for card in &cards {
        let mut depth = 0;
        for c in card.text.chars() {
            if c == '(' {
                depth += 1
            }
            if c == ')' {
                depth -= 1
            }
            ensure!(
                (0..=1).contains(&depth),
                "{}: invalid parentheses",
                card.context()
            );
        }
        ensure!(
            depth == 0,
            "{}: missing closing parenthesis",
            card.context()
        );
    }
    Ok(cards)
}

/// SPICE prefixes are case insensitive. M means milli, MEG means mega.
/// Only recognize known unit tails, so expressions cannot be truncated to a number.
pub fn number(raw: &str) -> Result<f64> {
    let split = raw
        .find(|c: char| c.is_alphabetic() && c != 'e' && c != 'E' || c == 'µ' || c == 'Ω')
        .unwrap_or(raw.len());
    let (mantissa, suffix) = raw.split_at(split);
    let value: f64 = mantissa
        .parse()
        .with_context(|| format!("invalid SPICE number '{raw}'"))?;
    let suffix = suffix.to_ascii_lowercase();
    let (factor, tail) = if let Some(tail) = suffix.strip_prefix("meg") {
        (1e6, tail)
    } else if let Some(tail) = suffix.strip_prefix("mil") {
        (25.4e-6, tail)
    } else {
        let scale = match suffix.chars().next() {
            Some('t') => 1e12,
            Some('g') => 1e9,
            Some('k') => 1e3,
            Some('m') => 1e-3,
            Some('u' | 'µ' | 'μ') => 1e-6,
            Some('n') => 1e-9,
            Some('p') => 1e-12,
            Some('f') => 1e-15,
            _ => 1.,
        };
        (
            scale,
            if scale == 1. {
                suffix.as_str()
            } else {
                &suffix[suffix.chars().next().unwrap().len_utf8()..]
            },
        )
    };
    ensure!(
        matches!(
            tail,
            "" | "v"
                | "a"
                | "ohm"
                | "ohms"
                | "Ω"
                | "f"
                | "s"
                | "hz"
                | "sec"
                | "farad"
                | "amp"
                | "r"
        ),
        crate::InputKind::Unsupported.detail(format!("unsupported suffix in '{raw}'"))
    );
    let result = value * factor;
    let zero_literal = mantissa
        .split(['e', 'E'])
        .next()
        .unwrap()
        .bytes()
        .all(|b| matches!(b, b'0' | b'.' | b'-' | b'+'));
    ensure!(
        result.is_finite() && (result != 0. || zero_literal),
        "out of range '{raw}'"
    );
    Ok(if result == 0. { 0. } else { result })
}

pub fn positive(raw: &str) -> Result<f64> {
    let n = number(raw)?;
    ensure!(n > 0., "expected a positive value, got '{raw}'");
    Ok(n)
}

/// Produce short labels in native YACS units, also used in the schematic.
pub fn quantity(value: f64, unit: &str) -> String {
    for (scale, prefix) in [
        (1e9, "G"),
        (1e6, "M"),
        (1e3, "k"),
        (1., ""),
        (1e-3, "m"),
        (1e-6, "u"),
        (1e-9, "n"),
        (1e-12, "p"),
        (1e-15, "f"),
    ] {
        if value.abs() >= scale && value.abs() < scale * 1000. {
            let n = value / scale;
            let short = format!("{n:.10}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string();
            if short
                .parse::<f64>()
                .is_ok_and(|v| (v - n).abs() <= n.abs() * 1e-15)
            {
                return format!("{short} {prefix}{unit}");
            }
        }
    }
    format!("{value} {unit}")
}

pub fn params(fields: &[&str], allowed: &[&str]) -> Result<BTreeMap<String, f64>> {
    let mut out = BTreeMap::new();
    for pair in fields.chunks(2) {
        let key = pair[0].to_ascii_uppercase();
        ensure!(
            allowed.contains(&key.as_str()),
            crate::InputKind::Unsupported.detail(format!("unsupported parameter {key}"))
        );
        let Some(value) = pair.get(1) else {
            bail!("missing value for {key}")
        };
        ensure!(
            out.insert(key.clone(), number(value)?).is_none(),
            crate::InputKind::Duplicate.detail(format!("duplicate parameter {key}"))
        );
    }
    Ok(out)
}

/// Encode punctuation for the YACS identifier schema. Preserve case on first use.
pub fn identifier(raw: &str) -> String {
    let mut name = String::new();
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' && !name.is_empty() {
            name.push(b as char)
        } else {
            name.push_str(&format!("_{b:02x}_"))
        }
    }
    name
}
