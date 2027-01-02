//! Convert parsed LTspice records to an electrical deck and a matching probe layout.
use super::{Layout, Placement, Point, Sheet, Symbol, nets};
use crate::{
    SourceLine,
    spice::{
        Deck, Project, Transient,
        syntax::{Card, identifier},
    },
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Interpret transient settings and normalize requested probe names.
fn directives(cards: &[Card]) -> Result<(Deck, Vec<Card>, bool)> {
    let mut deck = Deck::default();
    let mut outputs = Vec::new();
    let mut has_tran = false;
    let mut startup = false;
    for card in cards {
        let mut fields = card.fields();
        let cmd = fields
            .next()
            .context("empty directive")?
            .to_ascii_lowercase();
        match cmd.as_str() {
            ".tran" if !has_tran => {
                has_tran = true;
                let mut args = fields.collect::<Vec<_>>();
                if args
                    .last()
                    .is_some_and(|s| s.eq_ignore_ascii_case("startup"))
                {
                    startup = true;
                    args.pop();
                }
                deck.analysis = Transient::parse(&args).with_context(|| card.context())?;
                ensure!(
                    !startup || !deck.analysis.uic,
                    card.context().issue(
                        crate::InputKind::Initial,
                        "startup and UIC cannot be combined"
                    )
                );
            }
            ".print" | ".save" => {
                let tokens = card
                    .text
                    .split_whitespace()
                    .map(|s| {
                        if (s.starts_with("V(") || s.starts_with("v("))
                            && s.ends_with(')')
                            && !s.contains(',')
                        {
                            format!("V({})", identifier(&s[2..s.len() - 1]))
                        } else {
                            s.to_owned()
                        }
                    })
                    .collect::<Vec<_>>();
                outputs.push(Card {
                    line: card.line,
                    text: tokens.join(" "),
                });
            }
            _ => bail!(card.context().issue(
                crate::InputKind::Unsupported,
                format!("unsupported or duplicate LTspice directive {cmd}")
            )),
        }
    }
    Ok((deck, outputs, startup))
}

/// Only these built-in models may be substituted for manufacturer labels.
struct Models {
    active: Value,
    analog: Value,
}

impl Models {
    /// Prepare the board-level approximations once per sheet.
    fn load() -> Result<Self> {
        // Use the board-level models, never a manufacturer library referenced
        // by a value label. A finite C_BE gives regenerative NPN stages a state.
        let mut active: Value =
            serde_json::from_str(include_str!("../../../examples/models/active.yacs_lib"))?;
        active["models"]["NPN_demo"]["base_emitter_capacitance"] = json!("20 pF");
        let analog: Value =
            serde_json::from_str(include_str!("../../../examples/models/analog.yacs_lib"))?;
        Ok(Self { active, analog })
    }
}

impl Symbol {
    /// Normalize source syntax and preserve the order of continuation fields.
    fn primitive(&self, name: &str, context: &SourceLine) -> Result<String> {
        ensure!(
            !name.is_empty(),
            context
                .clone()
                .issue(crate::InputKind::Syntax, "missing Value")
        );
        let mut value = name.to_owned();
        if name
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("SINE("))
            || name
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("SINE "))
        {
            value.replace_range(..4, "SIN");
        }
        for key in ["VALUE2", "SPICELINE", "SPICELINE2"] {
            if let Some(extra) = self.attrs.get(key) {
                value.push(' ');
                value.push_str(extra);
            }
        }
        Ok(value)
    }

    /// Return the electrical value and an optional original label for the drawing.
    fn value(
        &self,
        models: &Models,
        deck: &mut Deck,
        layout: &mut Layout,
        context: &SourceLine,
    ) -> Result<(String, Option<String>)> {
        let name = self.attrs.get("VALUE").unwrap_or(&self.default);
        let model = match self.kind {
            b'D' if self.name == "led" => Some("LED_demo"),
            b'D' => Some("D_demo"),
            b'Q' => Some("NPN_demo"),
            b'M' => Some("NMOS_demo"),
            _ => None,
        };
        let Some(model) = model else {
            return Ok((self.primitive(name, context)?, None));
        };
        ensure!(
            self.attrs.len() == usize::from(self.attrs.contains_key("VALUE")),
            context.clone().issue(
                crate::InputKind::Unsupported,
                "unsupported semiconductor parameters"
            )
        );
        let library = if model == "D_demo" {
            &models.analog
        } else {
            &models.active
        };
        layout.mappings.push(format!(
            "{} ({}) → {model}{}",
            self.id,
            if name.is_empty() { &self.name } else { name },
            if model == "NPN_demo" {
                " (C_BE = 20 pF)"
            } else {
                ""
            }
        ));
        let key = model.to_ascii_lowercase();
        deck.models
            .entry(key.clone())
            .or_insert_with(|| library["models"][model].clone());
        Ok((key, Some(name.clone())))
    }

    /// Convert supported startup sources to their initial linear ramp.
    fn startup(&self, component: &mut Value, context: &SourceLine) -> Result<()> {
        if let Some(wave) = component.get_mut("waveform") {
            ensure!(
                wave["kind"] == "dc",
                context.clone().issue(
                    crate::InputKind::Syntax,
                    "startup requires constant sources"
                )
            );
            let unit = if self.kind == b'V' { "V" } else { "A" };
            let target = crate::input::si(&wave["value"], unit)?;
            *wave = json!({"kind":"pwl","units":["s",unit],"points":[[0.,0.],[20e-6,target]]});
        }
        Ok(())
    }

    /// Keep terminal order identical in the deck and the graphical probe map.
    fn append(
        self,
        names: &BTreeMap<Point, String>,
        models: &Models,
        deck: &mut Deck,
        layout: &mut Layout,
        startup: bool,
    ) -> Result<()> {
        let context = SourceLine::lt(self.line, format!("{} {}", self.id, self.name));
        let (value, label) = self.value(models, deck, layout, &context)?;
        let mut nodes: Vec<_> = self.pins.iter().map(|p| names[p].clone()).collect();
        if self.kind == b'M' && nodes.len() == 3 {
            nodes.push(nodes[2].clone())
        }
        ensure!(
            value.matches('(').count() == value.matches(')').count(),
            context
                .clone()
                .issue(crate::InputKind::Syntax, "unbalanced parentheses")
        );
        let card = Card {
            line: self.line,
            text: format!("{} {} {value}", self.id, nodes.join(" ")),
        };
        deck.component(&card, Some(self.kind))
            .with_context(|| context.clone())?;
        let component = deck.parts.last_mut().unwrap();
        if startup {
            self.startup(component, &context)?;
        }
        let keys: &[&str] = match self.kind {
            b'Q' => &["C", "B", "E"],
            b'M' => &["D", "G", "S", "S"],
            b'D' => &["A", "K"],
            _ => &["p", "n"],
        };
        let pins = self
            .pins
            .into_iter()
            .zip(keys)
            .zip(nodes)
            .map(|((p, key), net)| ((*key).to_string(), p, net))
            .collect();

        layout.parts.push(Placement {
            id: self.id,
            value: label.unwrap_or(value),
            pins,
            kind: component
                .get("kind")
                .unwrap_or(&component["model"])
                .as_str()
                .unwrap()
                .into(),
        });
        Ok(())
    }
}

impl Sheet {
    /// Resolve connections before translating any component.
    pub(super) fn convert(self) -> Result<Project> {
        ensure!(
            self.header && self.sheet && !self.parts.is_empty(),
            "expected LTspice Version 4 sheet with components"
        );
        let (mut deck, outputs, startup) = directives(&self.controls)?;
        for part in &self.parts {
            ensure!(
                !part.id.is_empty(),
                crate::SourceLine::lt(part.line, &part.name)
                    .issue(crate::InputKind::Syntax, "missing InstName")
            );
        }
        let nets = nets::connect(&self.parts, &self.wires, &self.flags)?;
        let mut layout = Layout {
            dots: nets.dots,
            wires: self
                .wires
                .into_iter()
                .map(|w| (w, nets.names[&w[0]].clone()))
                .collect(),
            labels: self
                .flags
                .into_iter()
                .map(|(p, label)| (p, label, nets.names[&p].clone()))
                .collect(),
            notes: self.notes,
            ..Default::default()
        };
        let models = Models::load()?;
        for part in self.parts {
            part.append(&nets.names, &models, &mut deck, &mut layout, startup)?;
        }
        let npn = deck.models.contains_key("npn_demo");
        let mut project = Project::finish(deck, &outputs.iter().collect::<Vec<_>>(), Some(layout))?;
        if npn {
            project.simulation["analysis"]["solver"] =
                json!({"atol_i":"10 nA","rtol":0.0001,"max_newton":60});
        }
        Ok(project)
    }
}
