//! Group and sort borrowed sidebar rows while retaining their data indices.
use super::*;
/// Sort borrowed rows only. The source retains its original plot index and color.
pub struct Row<'a, T> {
    pub name: &'a str,
    pub active: bool,
    pub available: bool,
    pub source: T,
}

/// Draw matching rows under collapsible headings and report bus creation.
pub fn grouped<'a, T>(
    ui: &mut Ui,
    lang: Language,
    channels: &Channels,
    collapsed: &mut BTreeSet<String>,
    rows: impl Iterator<Item = Row<'a, T>>,
    mut draw: impl FnMut(&mut Ui, &mut Row<'a, T>),
) -> bool {
    let query = channels.filter();
    let mut add_bus = false;
    let mut groups = [
        ("voltage_channels", Vec::new()),
        ("current_channels", Vec::new()),
        ("digital_channels", Vec::new()),
    ];
    for row in rows {
        let group = if row.name.starts_with("V(") || row.name.starts_with("U(") {
            0
        } else if row.name.starts_with("I(") {
            1
        } else {
            2
        };
        groups[group].1.push(row);
    }
    let searching = !query.is_empty();
    let mut any = false;
    for (key, mut items) in groups {
        let allow_bus = key == "digital_channels"
            && items
                .iter()
                .filter(|r| r.available && channels.is_bit(r.name))
                .take(2)
                .count()
                == 2;
        let available = items.iter().filter(|r| r.available).count();
        let active = items.iter().filter(|r| r.available && r.active).count();
        if searching {
            items.retain(|r| r.name.to_lowercase().contains(&query));
        }
        if items.is_empty() {
            continue;
        }
        any = true;
        let id = ui.make_persistent_id(("channel_group", key, searching));
        let mut state =
            collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
        state.set_open(searching || !collapsed.contains(key));
        let mut toggle = false;
        let mut header = state.show_header(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let title = format!("{}    {active}/{available}", lang.t(key));
                let label = if allow_bus {
                    RichText::new(title).small()
                } else {
                    RichText::new(title)
                };
                toggle = ui.add(Label::new(label).sense(Sense::click())).clicked();
                if allow_bus {
                    add_bus = ui
                        .small_button("+ Bus")
                        .on_hover_text(lang.t("bus_create"))
                        .clicked();
                }
            });
        });
        if searching {
            header.set_open(true);
        } else {
            if toggle {
                header.toggle();
            }
            if header.is_open() {
                collapsed.remove(key);
            } else if !collapsed.contains(key) {
                collapsed.insert(key.to_owned());
            }
        }
        header.body(|ui| {
            items.sort_unstable_by(|a, b| natural_cmp(a.name, b.name));
            for row in &mut items {
                draw(ui, row);
            }
        });
    }
    if !any
        && !channels
            .buses
            .iter()
            .any(|b| b.name.to_lowercase().contains(&query))
    {
        ui.weak(lang.t("no_channels"));
    }
    add_bus
}

/// Compare digit runs by magnitude without parsing integers or allocating sort keys.
pub(crate) fn natural_cmp(left: &str, right: &str) -> Ordering {
    fn number<'a>(s: &mut &'a [u8]) -> &'a [u8] {
        let end = s
            .iter()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(s.len());
        let (digits, rest) = s.split_at(end);
        *s = rest;
        let zeros = digits.iter().take_while(|&&d| d == b'0').count();
        &digits[zeros..]
    }
    let (mut a, mut b) = (left.as_bytes(), right.as_bytes());
    while let (Some(x), Some(y)) = (a.first(), b.first()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (x, y) = (number(&mut a), number(&mut b));
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
            a = &a[1..];
            b = &b[1..];
            order
        };
        if !order.is_eq() {
            return order;
        }
    }
    a.len().cmp(&b.len()).then_with(|| left.cmp(right))
}
