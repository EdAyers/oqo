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
