//! Parse and evaluate expressions with bus slices and unknown inputs.
use super::{Words, number};
use anyhow::{Result, ensure};

/// Match a bit or descending subrange against a declared bus port.
fn selection(name: &str, port: &str) -> Option<std::ops::Range<usize>> {
    let (base, range) = port.split_once('[')?;
    let (hi, lo) = range.strip_suffix(']')?.split_once(':')?;
    let (hi, lo) = (hi.parse::<usize>().ok()?, lo.parse::<usize>().ok()?);
    if hi < lo || hi - lo >= 64 {
        return None;
    }
    if name == base {
        return Some(0..hi - lo + 1);
    }
    let (key, slice) = name.split_once('[')?;
    if key != base {
        return None;
    }
    let slice = slice.strip_suffix(']')?;
    let (a, b) = slice.split_once(':').unwrap_or((slice, slice));
    let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
    if a > hi || b < lo || a < b {
        return None;
    }
    Some(hi - a..hi - b + 1)
}
/// Compiled expression tree, evaluated without parsing during simulation.
#[derive(Clone)]
pub(super) enum Expr {
    Pin(String),
    Constant(u64),
    Not(Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Select(Box<Expr>, Box<Expr>, Box<Expr>),
}
impl Expr {
    /// Reject misspelled ports before simulation.
    pub(super) fn validate(&self, inputs: &[String]) -> Result<()> {
        match self {
            Self::Pin(p) => ensure!(
                inputs
                    .iter()
                    .any(|key| key == p || selection(p, key).is_some()),
                "unknown expression input {p}"
            ),
            Self::Not(x) => x.validate(inputs)?,
            Self::Binary(_, a, b) => {
                a.validate(inputs)?;
                b.validate(inputs)?;
            }
            Self::Select(c, a, b) => {
                c.validate(inputs)?;
                a.validate(inputs)?;
                b.validate(inputs)?;
            }
            Self::Constant(_) => {}
        }
        Ok(())
    }
    /// Split at the lowest-precedence outer operator.
    pub(super) fn parse(src: &str) -> Result<Self> {
        let s = src.trim();
        ensure!(!s.is_empty() && s.is_ascii(), "invalid expression {s}");
        let mut depth = 0;
        let mut best = None;
        let mut rank = usize::MAX;
        let ops = ["?", "|", "^", "&", "==", "<<", ">>", "+", "-"];
        let mut question = None;
        let mut nested = 0;
        for (i, c) in s.char_indices() {
            if c == '(' || c == '[' {
                depth += 1
            }
            if c == ')' || c == ']' {
                depth -= 1;
                ensure!(depth >= 0, "unbalanced expression")
            }
            if depth != 0 {
                continue;
            }
            if c == '?' {
                if question.is_some() {
                    nested += 1;
                } else {
                    question = Some(i);
                }
            }
            if c == ':' && nested > 0 {
                nested -= 1;
                continue;
            }
            if c == ':'
                && let Some(q) = question
            {
                return Ok(Self::Select(
                    Box::new(Self::parse(&s[..q])?),
                    Box::new(Self::parse(&s[q + 1..i])?),
                    Box::new(Self::parse(&s[i + 1..])?),
                ));
            }
            for (j, op) in ops.iter().enumerate() {
                let precedence = match *op {
                    "-" => 7,
                    ">>" => 5,
                    _ => j,
                };
                if s[i..].starts_with(op) && precedence <= rank {
                    best = Some((i, *op));
                    rank = precedence;
                }
            }
        }
        ensure!(depth == 0 && question.is_none(), "invalid expression {s}");
        if let Some((i, op)) = best {
            return Ok(Self::Binary(
                op.into(),
                Box::new(Self::parse(&s[..i])?),
                Box::new(Self::parse(&s[i + op.len()..])?),
            ));
        }
        if s.starts_with('(') && s.ends_with(')') {
            return Self::parse(&s[1..s.len() - 1]);
        }
        if let Some(rest) = s.strip_prefix('!') {
            return Ok(Self::Not(Box::new(Self::parse(rest)?)));
        }
        if let Ok(v) = s.parse() {
            return Ok(Self::Constant(v));
        }
        ensure!(
            s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_[]:.".contains(c)),
            "unknown operator in {s}"
        );
        Ok(Self::Pin(s.into()))
    }
    /// Compute a word using controlling values for AND, OR and conditional selection.
    pub(super) fn eval(&self, p: &Words) -> Option<u64> {
        match self {
            Self::Pin(name) => {
                if let Some(v) = p.get(name) {
                    return number(v);
                }
                p.iter()
                    .find_map(|(port, value)| number(value.get(selection(name, port)?)?))
            }
            Self::Constant(v) => Some(*v),
            Self::Not(a) => Some((a.eval(p)? == 0) as u64),
            Self::Select(c, a, b) => match c.eval(p) {
                Some(0) => b.eval(p),
                Some(_) => a.eval(p),
                None if a.eval(p) == b.eval(p) => a.eval(p),
                _ => None,
            },
            Self::Binary(op, a, b) => {
                let (x, y) = (a.eval(p), b.eval(p));
                match op.as_str() {
                    "&" if x == Some(0) || y == Some(0) => Some(0),
                    "|" if x == Some(1) && y.is_none() || y == Some(1) && x.is_none() => Some(1),
                    "&" => Some(x? & y?),
                    "|" => Some(x? | y?),
                    "^" => Some(x? ^ y?),
                    "==" => Some((x? == y?) as u64),
                    "+" => Some(x?.wrapping_add(y?)),
                    "-" => Some(x?.wrapping_sub(y?)),
                    "<<" => x?.checked_shl(y?.try_into().ok()?),
                    ">>" => x?.checked_shr(y?.try_into().ok()?),
                    _ => None,
                }
            }
        }
    }
}
