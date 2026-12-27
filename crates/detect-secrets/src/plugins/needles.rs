//! Finds which of a few hundred short texts occur in a line, with an Aho-Corasick automaton that is quick to build.

use std::collections::VecDeque;

/// One bit per plugin, in plugin order.
pub type Mask = u32;

/// What ends at a state of the automaton.
#[derive(Clone, Default)]
struct Hit {
    /// Plugins with a needle here whose case does not matter.
    any_case: Mask,
    exact: Vec<(&'static str, Mask)>,
}

pub struct Needles {
    /// Column per byte, the same for both cases of a letter. Bytes that are in no needle share column 0.
    columns: [u8; 256],
    /// One row per state. A state is the index at which its row starts; the last column is an index into `hits`.
    table: Vec<u16>,
    width: usize,
    hits: Vec<Hit>,
}

impl Needles {
    pub fn new(any_case: &[(String, Mask)], exact: &[(&'static str, Mask)]) -> Self {
        let mut columns = [0; 256];
        let mut count = 1;
        for byte in
            any_case.iter().flat_map(|(text, _)| text.bytes()).chain(exact.iter().flat_map(|(text, _)| text.bytes()))
        {
            if columns[usize::from(byte)] == 0 {
                columns[usize::from(byte.to_ascii_lowercase())] = count;
                columns[usize::from(byte.to_ascii_uppercase())] = count;
                count += 1;
            }
        }
        let width = usize::from(count) + 1;
        let mut out = Needles { columns, table: vec![0; width], width, hits: vec![Hit::default()] };
        for (text, plugins) in any_case {
            out.add(text).any_case |= plugins;
        }
        for &(text, plugins) in exact {
            out.add(text).exact.push((text, plugins));
        }
        out.link();
        out
    }

    fn add(&mut self, text: &str) -> &mut Hit {
        let mut state = 0;
        for byte in text.bytes() {
            let edge = state + usize::from(self.columns[usize::from(byte)]);
            if self.table[edge] == 0 {
                self.table[edge] = self.table.len().try_into().expect("needles are few and short");
                self.table.resize(self.table.len() + self.width, 0);
            }
            state = usize::from(self.table[edge]);
        }
        self.hit_mut(state)
    }

    fn hit_mut(&mut self, state: usize) -> &mut Hit {
        let slot = &mut self.table[state + self.width - 1];
        if *slot == 0 {
            *slot = self.hits.len() as u16;
            self.hits.push(Hit::default());
        }
        &mut self.hits[usize::from(*slot)]
    }

    /// Fills in where to go when no needle continues: to the state for the longest suffix that some needle starts with.
    fn link(&mut self) {
        let mut pending = VecDeque::from([(0, 0)]);
        while let Some((state, suffix)) = pending.pop_front() {
            for column in 0..self.width - 1 {
                let fallback = if state == 0 { 0 } else { self.table[suffix + column] };
                let next = &mut self.table[state + column];
                if *next == 0 {
                    *next = fallback;
                    continue;
                }
                let (next, fallback) = (usize::from(*next), usize::from(fallback));
                pending.push_back((next, fallback));
                let inherited = self.table[fallback + self.width - 1];
                if inherited != 0 {
                    let Hit { any_case, exact } = self.hits[usize::from(inherited)].clone();
                    let hit = self.hit_mut(next);
                    hit.any_case |= any_case;
                    hit.exact.extend(exact);
                }
            }
        }
    }

    /// The plugins with a needle in `line`.
    pub fn plugins(&self, line: &[u8]) -> Mask {
        let mut found = 0;
        let mut state = 0;
        for (i, &byte) in line.iter().enumerate() {
            state = usize::from(self.table[state + usize::from(self.columns[usize::from(byte)])]);
            let hit = self.table[state + self.width - 1];
            if hit != 0 {
                let hit = &self.hits[usize::from(hit)];
                found |= hit.any_case;
                for (text, plugins) in &hit.exact {
                    if line[..=i].ends_with(text.as_bytes()) {
                        found |= plugins;
                    }
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrees_with_substring_search() {
        let any_case = ["ab", "abab", "bc", "b_c", "cab"].iter().enumerate().map(|(i, t)| (t.to_string(), 1 << i));
        let any_case: Vec<(String, Mask)> = any_case.collect();
        let exact = [("Ab", 1 << 8), ("BA", 1 << 9), ("aBc", 1 << 10), ("c", 1 << 11), ("bc", 1 << 12)];
        let needles = Needles::new(&any_case, &exact);
        const BYTES: &[u8] = b"abcABC_x";
        for seed in 0..BYTES.len().pow(6) {
            let line: Vec<u8> = (0..6).map(|i| BYTES[seed / BYTES.len().pow(i) % BYTES.len()]).collect();
            let text = std::str::from_utf8(&line).unwrap();
            let lower = text.to_lowercase();
            let mut expected = 0;
            any_case.iter().filter(|(t, _)| lower.contains(t.as_str())).for_each(|(_, plugins)| expected |= plugins);
            exact.iter().filter(|(t, _)| text.contains(t)).for_each(|(_, plugins)| expected |= plugins);
            assert_eq!(needles.plugins(&line), expected, "{text}");
        }
    }
}
