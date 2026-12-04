//! The automatic value axis scale.

use crate::chart::{nice_scale, nice_unit, Scale};

fn s(lo: f64, hi: f64) -> (f64, f64, f64) {
    let r = nice_scale(lo, hi, None, None, None);
    (r.min, r.max, r.major)
}

#[test]
fn units_are_one_two_or_five_times_a_power_of_ten() {
    assert_eq!(nice_unit(105.0), 20.0);
    assert_eq!(nice_unit(38.85), 5.0);
    assert_eq!(nice_unit(63.0), 10.0);
    assert_eq!(nice_unit(0.105), 0.02);
    assert_eq!(nice_unit(0.0), 1.0);
    assert_eq!(nice_unit(f64::NAN), 1.0);
}

#[test]
fn positive_data_starts_at_zero_with_headroom_like_excel() {
    assert_eq!(s(0.0, 100.0), (0.0, 120.0, 20.0));
    assert_eq!(s(2.1, 2.9), (0.0, 3.5, 0.5));
    assert_eq!(s(3.0, 37.0), (0.0, 40.0, 5.0));
    assert_eq!(s(10.0, 60.0), (0.0, 70.0, 10.0));
}

#[test]
fn close_values_do_not_start_at_zero() {
    // The spread (5) is less than a sixth of the maximum.
    assert_eq!(s(95.0, 100.0), (94.0, 101.0, 1.0));
}

#[test]
fn negative_and_mixed_data() {
    assert_eq!(s(-100.0, -10.0), (-120.0, 0.0, 20.0));
    assert_eq!(s(-20.0, 80.0), (-40.0, 100.0, 20.0));
}

#[test]
fn fixed_ends_and_unit_win() {
    let r = nice_scale(0.0, 100.0, Some(10.0), Some(90.0), Some(40.0));
    assert_eq!((r.min, r.max, r.major), (10.0, 90.0, 40.0));
    assert_eq!(r.ticks(), vec![10.0, 50.0, 90.0]);
    let r = nice_scale(0.0, 100.0, None, Some(1000.0), None);
    assert_eq!((r.min, r.max), (0.0, 1000.0));
}

#[test]
fn single_values_and_no_data() {
    assert_eq!(s(5.0, 5.0), (0.0, 6.0, 1.0));
    assert_eq!(s(0.0, 0.0), (0.0, 1.2, 0.2));
    assert_eq!(s(f64::INFINITY, f64::NEG_INFINITY), (0.0, 1.2, 0.2));
}

#[test]
fn ticks_print_cleanly() {
    let r = Scale {
        min: 0.0,
        max: 0.7,
        major: 0.1,
    };
    assert_eq!(r.ticks(), vec![0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]);
    assert!((r.frac(0.35) - 0.5).abs() < 1e-12);
}
