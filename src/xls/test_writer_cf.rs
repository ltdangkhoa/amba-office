//! Synthetic books with conditional formats the grid draws (X2P-F3).

use super::*;

/// A DXFN with only a solid fill of palette colour `icv` ([MS-XLS] 2.5.82): the pattern
/// block, the foreground colour left unset.
pub fn dxfn_fill(icv: u16) -> Vec<u8> {
    B::new()
        .u32((1 << 29) | (1 << 17))
        .u16(0)
        .u16(1 << 10)
        .u16(64 | (icv << 7))
        .0
}

/// A cell-value rule `cp` (5 greater than, …) against `rgce`, formatted by `dxfn`.
pub fn cf_cell_is(cp: u8, rgce: &[u8], dxfn: &[u8]) -> Vec<u8> {
    rec(
        0x01B1,
        &B::new()
            .u8(1)
            .u8(cp)
            .u16(rgce.len() as u16)
            .u16(0)
            .raw(dxfn)
            .raw(rgce)
            .0,
    )
}

/// A blue data bar from the lowest to the highest value.
pub fn plain_data_bar() -> Vec<u8> {
    let b = B::new()
        .u16(0)
        .u8(0)
        .u8(2)
        .u8(10)
        .u8(90)
        .u32(2)
        .raw(&[0x63, 0x8E, 0xC6, 0xFF])
        .f64(0.0)
        .raw(&cfvo(2, &[]))
        .raw(&cfvo(3, &[]));
    cf12(4, &b.0)
}

/// Sheet `Màu`: A1:A3 = 3, 7, 9 under a rule "greater than 5" with a red fill, and
/// B1:B3 = 1, 2, 4 under a data bar.
pub fn cf_book() -> Vec<u8> {
    let mut recs: Vec<Vec<u8>> = [3.0, 7.0, 9.0]
        .iter()
        .zip([1.0, 2.0, 4.0])
        .enumerate()
        .flat_map(|(r, (a, b))| [number(r as u16, 0, 15, *a), number(r as u16, 1, 15, b)])
        .collect();
    recs.extend([
        rec(
            0x01B0,
            &B::new()
                .u16(1)
                .u16(2)
                .u16(0)
                .u16(2)
                .u16(0)
                .u16(0)
                .raw(&sqref1([0, 2, 0, 0]))
                .0,
        ),
        cf_cell_is(5, &[0x1E, 5, 0], &dxfn_fill(10)),
        condfmt12([0, 2, 1, 1], 1),
        plain_data_bar(),
    ]);
    ole(
        &stream(&standard_globals(), &[sheet("Màu", recs)]),
        "Workbook",
        &[],
    )
}
