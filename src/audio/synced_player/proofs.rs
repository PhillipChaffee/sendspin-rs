//! Kani proof of the correction countdown, built only by `cargo kani`. See tools/kani.

use super::replanned_countdown;

// The player plans again on every callback. However the interval changes, two corrections are
// never closer than 222 frames, the shortest one the planner gives.
#[kani::proof]
fn a_new_plan_keeps_the_spacing() {
    let (countdown, previous, every): (u32, u32, u32) = (kani::any(), kani::any(), kani::any());
    let since_last: u32 = kani::any();
    // What the callback keeps true between plans.
    kani::assume(previous == 0 || previous >= 222);
    kani::assume(every == 0 || every >= 222);
    kani::assume(previous == 0 || (countdown > 0 && countdown.saturating_add(since_last) >= 222));

    let next = replanned_countdown(countdown, previous, every);
    assert!(every == 0 || (next > 0 && next.saturating_add(since_last) >= 222));
    assert!(next <= every);
    kani::cover!(previous > every && next == every && every > 0);
    kani::cover!(previous > 0 && next == countdown && next < every);
}
