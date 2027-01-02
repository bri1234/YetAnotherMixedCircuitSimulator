//! Lookup tables for compilation. Matrix and probe order always follows insertion order.
use super::{Branch, Quantity};
use std::{collections::HashMap, ops::Deref};

/// The only insertion path assigns one name and one quantity per matrix column.
/// Separate contiguous slices let the solver scan tolerances without touching strings.
#[derive(Default)]
pub struct Unknowns {
    names: Vec<String>,
    quantities: Vec<Quantity>,
    indices: HashMap<String, usize>,
}

impl Unknowns {
    /// Register the reference equation before allocating any component columns.
    pub(super) fn with_ground(ground: &str) -> Self {
        let mut table = Self::default();
        table.intern(ground, Quantity::Voltage);
        table
    }

    /// Reuse an existing column for every occurrence of the same unknown.
    pub(super) fn intern(&mut self, name: &str, quantity: Quantity) -> usize {
        if let Some(index) = self.position(name) {
            debug_assert_eq!(self.quantities[index], quantity);
            return index;
        }
        let index = self.names.len();
        self.indices.insert(name.to_owned(), index);
        self.names.push(name.to_owned());
        self.quantities.push(quantity);
        index
    }

    /// Resolve a probe without inserting a missing node.
    pub fn position(&self, name: &str) -> Option<usize> {
        self.indices.get(name).copied()
    }

    /// Physical quantities in exactly the order used by the matrix.
    pub fn quantities(&self) -> &[Quantity] {
        &self.quantities
    }
}

impl Deref for Unknowns {
    type Target = [String];
    /// Allow read-only use of names by the solver and callers inspecting the netlist.
    fn deref(&self) -> &Self::Target {
        &self.names
    }
}

/// A device may own one ordinary branch or several terminal and driver branches.
#[derive(Default)]
pub struct Branches {
    entries: Vec<Branch>,
    direct: HashMap<String, usize>,
    terminals: HashMap<String, Vec<usize>>,
}

impl Branches {
    /// Index branch identities at insertion, retaining device-local stamp order.
    pub(crate) fn push(&mut self, branch: Branch) {
        let index = self.entries.len();
        if let Some((device, _)) = branch.id.split_once('.') {
            self.terminals.entry(device.into()).or_default().push(index);
        } else {
            self.direct.insert(branch.id.clone(), index);
        }
        self.entries.push(branch);
    }

    /// Direct branches include sources, passives and active devices.
    pub(crate) fn direct(&self, id: &str) -> Option<(usize, &Branch)> {
        self.direct.get(id).map(|&i| (i, &self.entries[i]))
    }

    /// Limit terminal-current sums to branches belonging to the requested package.
    pub(crate) fn terminals(&self, id: &str) -> impl Iterator<Item = &Branch> {
        self.terminals
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| &self.entries[i])
    }

    /// Only driver state changes during a run. Branch identities remain fixed.
    pub(crate) fn laws_mut(&mut self) -> impl Iterator<Item = &mut super::Law> {
        self.entries.iter_mut().map(|branch| &mut branch.law)
    }
}

impl Deref for Branches {
    type Target = [Branch];
    /// Expose branches in the original netlist order for matrix stamping.
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Repeated nodes, lookups and map growth must never renumber earlier columns.
    #[test]
    fn stable_column_order() {
        let mut columns = Unknowns::with_ground("ref");
        assert_eq!(columns.intern("I(V)", Quantity::Current), 1);
        for i in 0..1024 {
            assert_eq!(columns.intern(&format!("v{i}"), Quantity::Voltage), i + 2);
        }
        assert_eq!(columns.intern("ref", Quantity::Voltage), 0);
        assert_eq!(columns.position("I(V)"), Some(1));
        assert_eq!(columns.quantities()[1], Quantity::Current);
        assert_eq!(columns.position("missing"), None);
        assert_eq!(columns.len(), 1026);
    }
}
