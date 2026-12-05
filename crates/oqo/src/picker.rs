//! The target picker's geometry, shared by the session (hit-testing a finger) and the
//! screen (drawing the map): pure functions of the track's target table.
//!
//! The *map*: one column per module in signal order, one row per modulatable param,
//! the trackpad absolute over it (finger x = column, finger y from the top = row).
//! Columns are as wide as the pad is, rows as tall; a short column clamps to its last
//! row, so there are no dead zones.

use oqo_engine::targets::Target;

/// One module's column: its label and the table indices of its params, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub label: String,
    pub entries: Vec<usize>,
}

/// Groups the table entries `visible` says to show into columns (consecutive entries
/// of one module).
pub fn columns(table: &[Target], visible: impl Fn(&Target) -> bool) -> Vec<Column> {
    let mut cols: Vec<Column> = Vec::new();
    for (i, t) in table.iter().enumerate().filter(|(_, t)| visible(t)) {
        match cols.last_mut() {
            Some(c) if c.label == t.module => c.entries.push(i),
            _ => cols.push(Column {
                label: t.module.clone(),
                entries: vec![i],
            }),
        }
    }
    cols
}

/// Rows the map needs (the tallest column).
pub fn rows(cols: &[Column]) -> usize {
    cols.iter().map(|c| c.entries.len()).max().unwrap_or(0)
}

/// The table index under a finger at pad position `(x, y)` (`y` up, `0..1`).
pub fn hit(cols: &[Column], x: f32, y: f32) -> Option<usize> {
    if cols.is_empty() {
        return None;
    }
    let c = &cols[((x.clamp(0.0, 1.0) * cols.len() as f32) as usize).min(cols.len() - 1)];
    let r = rows(cols);
    let row = (((1.0 - y.clamp(0.0, 1.0)) * r as f32) as usize).min(r - 1);
    c.entries.get(row.min(c.entries.len() - 1)).copied()
}

/// The module picker's layout: `n` cards in a grid, at most [`GRID_COLS`] across, filled
/// row by row. Returns `(cols, rows)`.
pub fn grid(n: usize) -> (usize, usize) {
    let cols = n.clamp(1, GRID_COLS);
    (cols, n.max(1).div_ceil(cols))
}

/// Most cards across (a card is 23 cells wide on the 92-cell stage).
pub const GRID_COLS: usize = 4;

/// The card under a finger at pad position `(x, y)` (`y` up) among `n` laid out by [`grid`]:
/// absolute over the whole pad, so there are no dead zones (cells past the last card of a
/// short final row belong to that last card).
pub fn grid_hit(n: usize, x: f32, y: f32) -> usize {
    if n == 0 {
        return 0;
    }
    let (cols, rows) = grid(n);
    let c = ((x.clamp(0.0, 1.0) * cols as f32) as usize).min(cols - 1);
    let r = (((1.0 - y.clamp(0.0, 1.0)) * rows as f32) as usize).min(rows - 1);
    (r * cols + c).min(n - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_module::Slot;

    fn t(module: &str, param: u16) -> Target {
        Target {
            slot: Slot::Instrument,
            param,
            module: module.into(),
            name: "P",
        }
    }

    #[test]
    fn the_card_grid_has_no_dead_zones() {
        assert_eq!(grid(1), (1, 1));
        assert_eq!(grid(3), (3, 1));
        assert_eq!(grid(6), (4, 2));
        // two cards: the pad splits in halves, whatever y
        assert_eq!(grid_hit(2, 0.2, 0.5), 0);
        assert_eq!(grid_hit(2, 0.8, 0.9), 1);
        // six cards in 4x2: top row 0..4, bottom 4..6, the empty cells go to the last card
        assert_eq!(grid_hit(6, 0.1, 0.9), 0);
        assert_eq!(grid_hit(6, 0.9, 0.9), 3);
        assert_eq!(grid_hit(6, 0.1, 0.1), 4);
        assert_eq!(grid_hit(6, 0.9, 0.1), 5);
        assert_eq!(grid_hit(0, 0.5, 0.5), 0);
        for n in 1..=9 {
            for i in 0..=20 {
                for j in 0..=20 {
                    assert!(grid_hit(n, i as f32 / 20.0, j as f32 / 20.0) < n);
                }
            }
        }
    }

    #[test]
    fn columns_group_by_module_and_a_finger_always_hits_something() {
        let table = [
            t("A", 0),
            t("A", 1),
            t("A", 2),
            t("B", 0),
            t("C", 0),
            t("C", 1),
        ];
        let cols = columns(&table, |_| true);
        assert_eq!(cols.len(), 3);
        assert_eq!(rows(&cols), 3);
        // x picks the column, y from the top picks the row; short columns clamp
        assert_eq!(hit(&cols, 0.1, 0.99), Some(0));
        assert_eq!(hit(&cols, 0.1, 0.01), Some(2));
        assert_eq!(hit(&cols, 0.5, 0.01), Some(3));
        assert_eq!(hit(&cols, 0.9, 0.01), Some(5));
        assert_eq!(hit(&cols, 0.9, 0.99), Some(4));
        assert_eq!(hit(&[], 0.5, 0.5), None);
        let some = columns(&table, |t| t.module != "B");
        assert_eq!(some.len(), 2);
    }
}
