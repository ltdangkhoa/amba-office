//! Writes a synthetic .xls and its re-containered copy (compound file read, then written again
//! with every stream copied) into a directory, for `pnpm run bin:excel-reopen -- --cfb-noop`.
//!
//! ```text
//! cargo run -p amba-office --features test-support --example cfb_noop -- OUT_DIR
//! ```

use amba_office::cfb::{Compound, Limits, Writer};

fn main() {
    let dir = std::env::args().nth(1).expect("usage: cfb_noop OUT_DIR");
    std::fs::create_dir_all(&dir).expect("create the output directory");
    let original = amba_office::xls::test_writer::sample_book();
    let file = Compound::open(&original, &Limits::default()).expect("open the synthetic book");
    let copy = Writer::copy_of(&file)
        .and_then(|w| w.finish())
        .expect("write the copy");
    assert!(
        amba_office::cfb::validate(&copy).is_clean(),
        "the copy is a clean compound file"
    );
    std::fs::write(format!("{dir}/sample.xls"), &original).expect("write the original");
    std::fs::write(format!("{dir}/sample.recontained.xls"), &copy).expect("write the copy");
    println!("wrote {dir}/sample.xls and sample.recontained.xls");
}
