//! Kani proofs of the clock conversions, built only by `cargo kani`. See tools/kani.

use super::TimeFilter;

// The filter keeps its offset as an `f64`, which is exact to 2^53 microseconds, or 285 years.
// The first sample sets the offset directly, so nothing here depends on the filter's estimate.
#[kani::proof]
fn conversions_keep_every_microsecond() {
    let offset: i64 = kani::any();
    let time: i64 = kani::any();
    kani::assume(offset.unsigned_abs() <= 1 << 53 && time.unsigned_abs() <= 1 << 53);
    let mut filter = TimeFilter::new();
    assert!(filter.compute_server_time(time) == time);
    assert!(filter.compute_client_time(time) == time);

    assert!(filter.update(offset, 1, 1));
    assert!(filter.compute_server_time(0) == offset);
    assert!(filter.compute_client_time(offset) == 0);
    kani::cover!(offset > 1 << 40 && time < 0);
}

// Two samples in, the first state the player converts in. The second sample sets the offset, and
// there is no drift yet.
#[kani::proof]
#[kani::solver(kissat)]
fn the_second_sample_sets_the_offset() {
    let (first, offset, time): (i64, i64, i64) = (kani::any(), kani::any(), kani::any());
    for value in [first, offset, time] {
        kani::assume(value.unsigned_abs() <= 1 << 52);
    }
    let mut filter = TimeFilter::new();
    assert!(filter.update(first, 1, 1));
    assert!(filter.update(offset, 1, 2));
    assert!(filter.is_synchronized());
    assert!(filter.compute_server_time(time) == time + offset);
    kani::cover!(offset > 1 << 40 && time < 0 && first != offset);
}

// Later samples leave an offset between two microseconds.
#[kani::proof]
#[kani::solver(kissat)]
fn to_server_time_is_the_nearest_microsecond() {
    let (offset, time): (f64, i64) = (kani::any(), kani::any());
    kani::assume((-4_503_599_627_370_496.0..=4_503_599_627_370_496.0).contains(&offset));
    kani::assume(time.unsigned_abs() <= 1 << 52);
    let mut filter = TimeFilter::new();
    filter.offset = offset;
    let server = filter.compute_server_time(time);
    assert!(((server - time) as f64 - offset).abs() <= 0.5);
    kani::cover!(offset == 0.5 && server == time + 1);
    kani::cover!(offset == -0.5 && server == time - 1);
}
