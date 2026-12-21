//! The compact cell store against a reference `Vec<Cell>` on seeded random sheets.

use super::cell_store::CellStore;
use super::{Cell, Raw, NO_FORMULA, SHARED_BIT};

/// xorshift64*: a small seeded generator, so a failure names its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u32 {
        (self.next() % n.max(1)) as u32
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

fn random_cell(g: &mut Rng, row: u32, col: u32) -> Cell {
    let value = match g.below(8) {
        0 | 1 => Raw::Empty,
        2 | 3 => Raw::Number(g.next() as i64 as f64 / 1e6),
        4 => Raw::Shared(g.below(1 << 20)),
        5 => Raw::Local(g.below(1 << 16)),
        6 => Raw::Bool(g.chance(50)),
        _ => Raw::Error(g.below(100)),
    };
    let style = match g.below(20) {
        0 => u32::from(u16::MAX) + g.below(3) - 1, // 65534, 65535, 65536
        1 => u32::MAX,
        n => n % 6,
    };
    let formula = match g.below(10) {
        0 => g.below(1000),
        1 => SHARED_BIT | g.below(50),
        _ => NO_FORMULA,
    };
    Cell {
        row,
        col,
        style,
        formula,
        value,
    }
}

/// Cells of a random sheet in file order: dense rows, sparse rows, wide columns.
fn random_sheet(g: &mut Rng) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut row = g.below(5);
    for _ in 0..g.below(60) {
        match g.below(4) {
            // Dense: consecutive columns from anywhere.
            0 | 1 => {
                let first = if g.chance(10) {
                    u32::from(u16::MAX) - 2
                } else {
                    g.below(30)
                };
                for c in first..first + 1 + g.below(25) {
                    cells.push(random_cell(g, row, c));
                }
            }
            // Sparse, increasing, some columns past u16.
            2 => {
                let mut c = g.below(10);
                for _ in 0..1 + g.below(12) {
                    cells.push(random_cell(g, row, c));
                    c += 1 + if g.chance(15) { 70_000 } else { g.below(40) };
                }
            }
            // Dense, then a gap: a row that stops being dense.
            _ => {
                for c in [0, 1, 2, 9, 10, 16_383] {
                    cells.push(random_cell(g, row, c));
                }
            }
        }
        row += 1 + if g.chance(20) { g.below(100_000) } else { 0 };
    }
    if g.chance(10) {
        cells.push(random_cell(g, u32::MAX, u32::MAX));
    }
    cells
}

/// What the parse kept before the store: sorted, the last cell written at a place wins.
fn reference(mut cells: Vec<Cell>) -> Vec<Cell> {
    cells.reverse();
    cells.sort_by_key(|c| (c.row, c.col));
    cells.dedup_by_key(|c| (c.row, c.col));
    cells
}

fn store_of(cells: &[Cell], reserve: usize) -> CellStore {
    let mut s = CellStore::default();
    s.reserve(reserve);
    for &c in cells {
        s.push(c);
    }
    s
}

fn check(seed: u64, cells: Vec<Cell>) {
    let mut g = Rng(seed ^ 0x9E37_79B9_7F4A_7C15);
    let mut s = store_of(&cells, cells.len());
    let in_order = cells
        .windows(2)
        .all(|w| (w[0].row, w[0].col) < (w[1].row, w[1].col));
    if in_order {
        assert_eq!(
            s.iter().collect::<Vec<_>>(),
            cells,
            "seed {seed}: before finish"
        );
    }
    assert_eq!(s.finish(), !in_order, "seed {seed}");
    let want = reference(cells);
    assert_eq!(s.len(), want.len(), "seed {seed}");
    assert_eq!(s.iter().collect::<Vec<_>>(), want, "seed {seed}");
    for c in &want {
        assert_eq!(s.get(c.row, c.col).as_ref(), Some(c), "seed {seed}");
    }
    let max_row = want
        .last()
        .map_or(10, |c| c.row.saturating_add(2))
        .min(1 << 24);
    for _ in 0..200 {
        let (r, c) = match want.get(g.below(want.len() as u64) as usize) {
            Some(x) if g.chance(70) => (x.row, x.col.wrapping_add(g.below(3)).wrapping_sub(1)),
            _ => (g.below(u64::from(max_row)), g.below(80)),
        };
        let hit = want.iter().find(|x| (x.row, x.col) == (r, c));
        assert_eq!(s.get(r, c).as_ref(), hit, "seed {seed}: get({r}, {c})");
    }
    for _ in 0..100 {
        let r0 = match want.get(g.below(want.len() as u64) as usize) {
            Some(x) if g.chance(70) => x.row.saturating_sub(g.below(3)),
            _ => g.below(u64::from(max_row)),
        };
        let rows = r0..r0.saturating_add(g.below(50));
        let c0 = if g.chance(10) { 70_000 } else { g.below(40) };
        let cols = c0..c0 + g.below(30);
        let cols = if g.chance(5) { 0..u32::MAX } else { cols };
        let inside: Vec<Cell> = want
            .iter()
            .filter(|x| rows.contains(&x.row) && cols.contains(&x.col))
            .copied()
            .collect();
        assert_eq!(
            s.window(rows.clone(), cols.clone()).collect::<Vec<_>>(),
            inside,
            "seed {seed}: window {rows:?} x {cols:?}"
        );
    }
}

#[test]
fn compact_store_matches_a_cell_vector_on_random_sheets() {
    for seed in 1..400u64 {
        let mut g = Rng(seed);
        check(seed, random_sheet(&mut g));
    }
}

#[test]
fn compact_store_sorts_and_dedups_like_the_cell_vector() {
    for seed in 1..300u64 {
        let mut g = Rng(seed);
        let mut cells = random_sheet(&mut g);
        // Swap some cells and write some places twice.
        for _ in 0..g.below(10) {
            let n = cells.len() as u64;
            if n < 2 {
                break;
            }
            let (a, b) = (g.below(n) as usize, g.below(n) as usize);
            cells.swap(a, b);
            if g.chance(50) {
                let mut again = random_cell(&mut g, cells[a].row, cells[a].col);
                again.style = 7;
                cells.push(again);
            }
        }
        check(seed, cells);
    }
}

/// A numeric row of 20 columns takes about 12 bytes a cell; a sparse sheet still fits
/// within the struct per cell it replaces.
#[test]
fn compact_store_size_per_cell() {
    let mut s = CellStore::default();
    s.reserve(20_000);
    for r in 0..1_000 {
        for c in 0..20 {
            s.push(Cell {
                row: r,
                col: c,
                style: c % 3,
                formula: NO_FORMULA,
                value: Raw::Number(f64::from(r * c)),
            });
        }
    }
    s.finish();
    let per_cell = s.heap_bytes() as f64 / 20_000.0;
    assert!(per_cell <= 12.1, "{per_cell} B a cell");

    let mut s = CellStore::default();
    for r in 0..1_000 {
        for c in [0, 7, 40] {
            s.push(Cell {
                row: r * 3,
                col: c,
                style: 1,
                formula: NO_FORMULA,
                value: Raw::Shared(r),
            });
        }
    }
    s.finish();
    let per_cell = s.heap_bytes() as f64 / 3_000.0;
    assert!(per_cell <= 16.0, "{per_cell} B a cell");
}
