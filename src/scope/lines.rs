//! Pair a file's lines when the map was collected with its lines at the base.

use std::collections::BTreeSet;

use similar::{Algorithm, DiffOp, capture_diff_slices};

use crate::schemata::coverage::map::line_hashes;

/// How a file's lines when the map was collected, at C, correspond to its lines at the
/// base B.
///
/// It diffs the line hashes the map recorded against B's lines, so it needs neither
/// the commit C nor `git` (design, Approach).
pub(crate) struct LineMap {
    /// C's line for each B line, by B's index from 0.
    map_of_base: Vec<Option<usize>>,
    /// B's line for each C line, by C's index from 0.
    // `allow`, not `expect`: rustc 1.88, the MSRV, counts the read in the dead
    // `base_line` as a use, so an expectation here is unfulfilled there.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "no run reads a map line's base line yet")
    )]
    base_of_map: Vec<Option<usize>>,
    changed: BTreeSet<usize>,
}

impl LineMap {
    /// Pair the lines whose hashes are `map_lines` with the lines of `base_text`.
    pub(crate) fn new(map_lines: &[String], base_text: &str) -> LineMap {
        let base_lines = line_hashes(base_text);
        let mut map_of_base = vec![None; base_lines.len()];
        let mut base_of_map = vec![None; map_lines.len()];
        let mut changed = BTreeSet::new();
        for op in capture_diff_slices(Algorithm::Myers, map_lines, &base_lines) {
            match op {
                DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                } => {
                    for offset in 0..len {
                        map_of_base[new_index + offset] = Some(old_index + offset + 1);
                        base_of_map[old_index + offset] = Some(new_index + offset + 1);
                    }
                }
                // A deletion sits between B's lines `new_index` and `new_index + 1`,
                // counted from 1.
                DiffOp::Delete { new_index, .. } => changed.extend(
                    [new_index, new_index + 1]
                        .into_iter()
                        .filter(|line| (1..=base_lines.len()).contains(line)),
                ),
                DiffOp::Insert {
                    new_index, new_len, ..
                }
                | DiffOp::Replace {
                    new_index, new_len, ..
                } => changed.extend(new_index + 1..=new_index + new_len),
            }
        }
        LineMap {
            map_of_base,
            base_of_map,
            changed,
        }
    }

    /// C's line for B's `base_line`, from 1, or `None` for a line inserted or changed
    /// since C.
    pub(crate) fn map_line(&self, base_line: usize) -> Option<usize> {
        *self.map_of_base.get(base_line.checked_sub(1)?)?
    }

    /// B's line for C's `map_line`, from 1, or `None` for a line deleted or changed since
    /// C.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no run reads a map line's base line yet")
    )]
    pub(crate) fn base_line(&self, map_line: usize) -> Option<usize> {
        *self.base_of_map.get(map_line.checked_sub(1)?)?
    }

    /// Every B line with no C counterpart, and both B lines around each deletion, so a
    /// span that held a deleted line counts as changed.
    pub(crate) fn changed_base_lines(&self) -> &BTreeSet<usize> {
        &self.changed
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn line_map_pairs_unchanged_lines_across_an_insertion_and_a_deletion() {
        let at_map = line_hashes("a\nb\nc\nd\ne\n");
        let map = LineMap::new(&at_map, "a\nX\nb\nc\ne\n");
        assert_eq!(map.map_line(1), Some(1));
        assert_eq!(map.map_line(2), None);
        assert_eq!(map.map_line(3), Some(2));
        assert_eq!(map.map_line(4), Some(3));
        assert_eq!(map.map_line(5), Some(5));
        assert_eq!(map.base_line(4), None);
        assert_eq!(map.base_line(5), Some(5));
        // The inserted line, and both neighbours of the deleted line `d`.
        assert_eq!(map.changed_base_lines(), &BTreeSet::from([2, 4, 5]));
    }
}
