//! Small, bounded S-expression reader for KiCad's schematic grammar.
use anyhow::{Context, Result, bail, ensure};
use eframe::egui::{Pos2, pos2};

/// A list holds its tag in position zero. Atoms preserve quoted UTF-8 strings.
#[derive(Default, Debug)]
pub struct Node {
    atom: String,
    pub children: Vec<Node>,
}

impl Node {
    /// Reject incomplete files and multiple roots before presenting any geometry.
    pub fn parse(source: &str) -> Result<Self> {
        let mut rest = source.trim_start_matches('\u{feff}');
        let root = Self::read(&mut rest, 0)?;
        ensure!(
            rest.trim().is_empty() && root.at(0) == "kicad_sch",
            "invalid schematic"
        );
        Ok(root)
    }
    /// Consume one list or atom, including KiCad's escaped string characters.
    fn read(rest: &mut &str, depth: usize) -> Result<Self> {
        ensure!(depth < 96, "schematic too deeply nested");
        *rest = rest.trim_start();
        let mut node = Node::default();
        if let Some(after) = rest.strip_prefix('(') {
            *rest = after;
            loop {
                *rest = rest.trim_start();
                if let Some(after) = rest.strip_prefix(')') {
                    *rest = after;
                    return Ok(node);
                }
                node.children.push(Self::read(rest, depth + 1)?);
            }
        }
        if let Some(after) = rest.strip_prefix('"') {
            let mut chars = after.chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => {
                        *rest = chars.as_str();
                        return Ok(node);
                    }
                    '\\' => node
                        .atom
                        .push(match chars.next().context("missing escape")? {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            other => other,
                        }),
                    _ => node.atom.push(c),
                }
            }
            bail!("unterminated KiCad string")
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '(' || c == ')')
            .unwrap_or(rest.len());
        ensure!(end > 0, "unexpected end of schematic");
        node.atom = rest[..end].into();
        *rest = &rest[end..];
        Ok(node)
    }
    /// Return an optional positional field as an empty string when absent.
    pub fn at(&self, i: usize) -> &str {
        self.children.get(i).map_or("", |n| &n.atom)
    }
    /// Read millimetres or angles, using zero for omitted coordinates or rotation.
    pub fn num(&self, i: usize) -> f32 {
        self.at(i)
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite() && x.abs() < 1e6)
            .unwrap_or_default()
    }
    /// Extract an XY pair from a tagged record.
    pub fn point(&self) -> Pos2 {
        pos2(self.num(1), self.num(2))
    }
    /// Iterate over children with a given tag in source order.
    pub fn all<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |n| n.at(0) == tag)
    }
    /// Look up the first matching attribute or an empty node for optional fields.
    pub fn get(&self, tag: &str) -> &Node {
        static EMPTY: Node = Node {
            atom: String::new(),
            children: Vec::new(),
        };
        self.children
            .iter()
            .find(|n| n.at(0) == tag)
            .unwrap_or(&EMPTY)
    }
    /// Return the first value of an attribute.
    pub fn field(&self, tag: &str) -> &str {
        self.get(tag).at(1)
    }
    /// Look up a symbol or sheet property.
    pub fn property(&self, name: &str) -> &str {
        self.children
            .iter()
            .find(|n| n.at(0) == "property" && n.at(1).eq_ignore_ascii_case(name))
            .map_or("", |n| n.at(2))
    }
    /// Both the field and the text effects may suppress a label.
    pub fn hidden(&self) -> bool {
        self.field("hide") == "yes" || self.get("effects").field("hide") == "yes"
    }
}
