//! Signal conventions shared by simulation, result files and the desktop.
/// Physical or logical meaning of a signal, independent of its display label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quantity {
    #[default]
    Voltage,
    Current,
    Logic,
}

impl Quantity {
    /// Classify a channel at the file or display boundary, including derived voltages.
    pub fn from_signal(name: &str) -> Self {
        match name.as_bytes() {
            [b'V' | b'U', b'(', ..] => Self::Voltage,
            [b'I', b'(', ..] => Self::Current,
            _ => Self::Logic,
        }
    }

    /// Read the SI units supported by version 1 analog result columns.
    pub fn from_unit(unit: &str) -> Option<Self> {
        match unit {
            "V" => Some(Self::Voltage),
            "A" => Some(Self::Current),
            _ => None,
        }
    }

    /// Logic values have no physical unit.
    pub fn unit(self) -> &'static str {
        match self {
            Self::Voltage => "V",
            Self::Current => "A",
            Self::Logic => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Quantity::*;

    /// Only reserved probe prefixes identify analog channels.
    #[test]
    fn channel_names_and_metadata() {
        for (name, quantity) in [("V(a)", Voltage), ("U(R1)", Voltage), ("I(R1.p)", Current)] {
            assert_eq!(super::Quantity::from_signal(name), quantity);
            assert_eq!(super::Quantity::from_unit(quantity.unit()), Some(quantity));
        }
        for name in ["IN", "U1A.Y", "VCC", ""] {
            assert_eq!(super::Quantity::from_signal(name), Logic);
        }
        assert_eq!(super::Quantity::from_unit("mA"), None);
    }
}
