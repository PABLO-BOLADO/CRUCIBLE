//! The named cells of one row of B, kept compactly.
//!
//! A row of B carries its items and its shadow columns as maps from a name to
//! a text (`docs/04` §3.2, §3.3). On C_massive one pair alone has 1,101,816
//! rows of nine items and fourteen shadow columns: a `BTreeMap` spends a node
//! per map (space for eleven entries even when the map holds nine) and a
//! `String` header of 24 bytes per name and per value, which is more than the
//! texts themselves.
//!
//! This map is a sorted vector of `(Box<str>, Box<str>)`: one allocation per
//! map instead of a node, and eight bytes less per name and per value. The
//! order is the order of `BTreeMap<String, String>` (by the bytes of the
//! name), so the JSON of B and every digest over it are byte for byte the same
//! as before.

use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A map from a name to its text, in the order of its names.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RowMap {
    entries: Vec<(Box<str>, Box<str>)>,
}

impl RowMap {
    /// An empty map.
    pub fn new() -> Self {
        RowMap {
            entries: Vec::new(),
        }
    }

    /// The number of cells.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when the row has no cell in this map.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The position of a name: `Ok` when it is there, `Err` where it belongs.
    fn position(&self, name: &str) -> Result<usize, usize> {
        self.entries.binary_search_by(|(key, _)| (**key).cmp(name))
    }

    /// The text of a name.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.position(name)
            .ok()
            .map(|index| self.entries[index].1.as_ref())
    }

    /// `true` when the name is in the map.
    pub fn contains_key(&self, name: &str) -> bool {
        self.position(name).is_ok()
    }

    /// Writes a cell, replacing the text of a name that is already there.
    pub fn insert(
        &mut self,
        name: impl Into<Box<str>>,
        text: impl Into<Box<str>>,
    ) -> Option<Box<str>> {
        let name = name.into();
        let text = text.into();
        match self.position(&name) {
            Ok(index) => Some(std::mem::replace(&mut self.entries[index].1, text)),
            Err(index) => {
                self.entries.insert(index, (name, text));
                None
            }
        }
    }

    /// Takes a cell out of the map.
    pub fn remove(&mut self, name: &str) -> Option<Box<str>> {
        self.position(name)
            .ok()
            .map(|index| self.entries.remove(index).1)
    }

    /// The names, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.iter().map(|(name, _)| name.as_ref())
    }

    /// The texts, in the order of their names.
    pub fn values(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.iter().map(|(_, text)| text.as_ref())
    }

    /// The cells, in the order of their names.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.entries
            .iter()
            .map(|(name, text)| (name.as_ref(), text.as_ref()))
    }

    /// Gives back the room the map took while it grew: a row of B is read
    /// and never written again, and a vector that grew to sixteen entries for
    /// nine cells would keep the spare ones for the whole of GATE 3.
    pub fn shrink_to_fit(&mut self) {
        self.entries.shrink_to_fit();
        for (_, text) in &mut self.entries {
            let fitted: Box<str> = (**text).into();
            *text = fitted;
        }
    }
}

impl<K: Into<Box<str>>, V: Into<Box<str>>> FromIterator<(K, V)> for RowMap {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(cells: I) -> Self {
        let mut map = RowMap::new();
        for (name, text) in cells {
            map.insert(name, text);
        }
        map
    }
}

impl<K: Into<Box<str>>, V: Into<Box<str>>> Extend<(K, V)> for RowMap {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, cells: I) {
        for (name, text) in cells {
            self.insert(name, text);
        }
    }
}

impl fmt::Debug for RowMap {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.debug_map().entries(self.iter()).finish()
    }
}

impl<'a> IntoIterator for &'a RowMap {
    type Item = (&'a str, &'a str);
    type IntoIter = Box<dyn Iterator<Item = (&'a str, &'a str)> + 'a>;

    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

impl Serialize for RowMap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}

impl<'de> Deserialize<'de> for RowMap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RowsVisitor;

        impl<'de> Visitor<'de> for RowsVisitor {
            type Value = RowMap;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a map from a name to its text")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<RowMap, A::Error> {
                let mut map = RowMap::new();
                while let Some((name, text)) = access.next_entry::<String, String>()? {
                    map.insert(name, text);
                }
                Ok(map)
            }
        }

        deserializer.deserialize_map(RowsVisitor)
    }
}
