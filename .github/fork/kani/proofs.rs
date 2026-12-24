//! RC2 clock burst obligations. The SDK and this crate compile the same decision code.
#![cfg(kani)]
#![forbid(unsafe_code)]

#[path = "../../../src/protocol/clock_burst.rs"]
mod clock_burst;

use clock_burst::{Burst, Next};

// Keep the specification's eight slots independent of the production constant.
#[kani::proof]
#[kani::unwind(9)]
fn complete_burst() {
    let errors: [i64; 8] = kani::any();
    let mut burst = Burst::new();
    let mut selected = None;
    for slot in 0..8 {
        let step = burst.observe(1, Some((1, slot)), |&index| errors[index]);
        if slot < 7 {
            assert_eq!(step, Next::Send);
        } else if let Next::Finish(sample) = step {
            selected = sample;
        } else {
            panic!("the eighth matching reply must finish the burst");
        }
    }

    // Characterize the minimum by its relation to every input, independently
    // of how the SDK accumulates candidates. Earlier slots win positive ties.
    if let Some(index) = selected {
        assert!(errors[index] > 0);
        for other in 0..8 {
            if errors[other] > 0 {
                assert!((errors[index], index) <= (errors[other], other));
            }
        }
    } else {
        for error in errors {
            assert!(error <= 0);
        }
    }
    assert_eq!(burst.observe(1, Some((1, 0)), |_| 1), Next::Finish(None));
    kani::cover!(selected == Some(7), "last wins");
    kani::cover!(
        selected == Some(0) && errors[0] == errors[1],
        "positive tie"
    );
    kani::cover!(
        selected.is_none() && errors[0] == 0 && errors[1] < 0,
        "no candidate"
    );
}

#[kani::proof]
#[kani::unwind(9)]
fn timeout_discards_prefix() {
    let errors: [i64; 8] = kani::any();
    let lost = usize::from(kani::any::<u8>() % 8);
    let mut burst = Burst::new();
    for slot in 0..lost {
        assert_eq!(
            burst.observe(1, Some((1, slot)), |&i| errors[i]),
            Next::Send
        );
    }
    let result = burst.observe(1, None, |&i| errors[i]);
    assert_eq!(result, Next::Finish(None));
    assert_eq!(burst.observe(1, Some((1, lost)), |_| 1), Next::Finish(None));
    kani::cover!(lost == 0, "first timeout");
    kani::cover!(lost == 7 && errors[0] > 0, "timeout after candidate");
}

#[kani::proof]
#[kani::unwind(9)]
fn stale_replies_do_not_count() {
    let sent: i64 = kani::any();
    let stale: i64 = kani::any();
    let mut previous = Burst::new();
    assert_eq!(previous.observe(stale, Some((stale, 0)), |_| 1), Next::Send);
    assert_eq!(previous.observe(stale, None, |_| 1), Next::Finish(None));

    let mut fresh = Burst::new();
    for slot in 0..8 {
        if stale != sent {
            // A late sample would win if it were allowed to compete.
            assert_eq!(fresh.observe(sent, Some((stale, 9)), |_| 1), Next::Wait);
        }
        let step = fresh.observe(sent, Some((sent, slot)), |_| 2);
        assert_eq!(
            step,
            if slot == 7 {
                Next::Finish(Some(0))
            } else {
                Next::Send
            }
        );
    }
    kani::cover!(stale < sent, "late reply");
    kani::cover!(stale > sent, "other mismatch");
}
