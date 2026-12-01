use crate::window::kept_space::{Keep, KeptSpace};
use std::time::{Duration, Instant};

#[test]
fn a_window_keeps_its_space_unless_it_asked_or_the_space_is_gone() {
    let now = Instant::now();
    let exists = |_: &str| true;
    let mut kept = KeptSpace::default();
    assert_eq!(kept.decide(("boot", "w1"), exists, now), Keep::Accept);
    kept.accept("boot", "w0");
    assert_eq!(kept.decide(("boot", "w0"), exists, now), Keep::Accept);
    assert_eq!(
        kept.decide(("boot", "w1"), exists, now),
        Keep::Restore("w0".into())
    );
    assert_eq!(kept.decide(("boot", "w1"), |_| false, now), Keep::Accept);
    assert_eq!(kept.decide(("other", "w1"), exists, now), Keep::Accept);
    kept.asked();
    assert_eq!(kept.decide(("boot", "w1"), exists, now), Keep::Accept);
    assert_eq!(
        kept.decide(("boot", "w1"), exists, now + Duration::from_secs(6)),
        Keep::Restore("w0".into())
    );
}

#[test]
fn a_restore_is_awaited_once_and_a_landed_request_clears_the_grace() {
    let now = Instant::now();
    let exists = |_: &str| true;
    let mut kept = KeptSpace::default();
    kept.accept("boot", "w0");
    kept.asked();
    // accept lands the asked request, so its grace must not cover the next
    // foreign space.
    kept.accept("boot", "w2");
    assert_eq!(
        kept.decide(("boot", "w1"), exists, now),
        Keep::Restore("w2".into())
    );
    assert_eq!(kept.decide(("boot", "w2"), exists, now), Keep::Accept);
}

#[test]
fn fenced_focus_request_waits_for_activation_resolution_before_starting_grace() {
    let start = Instant::now();
    let exists = |_: &str| true;
    let mut kept = KeptSpace::default();
    kept.accept("boot", "w0");
    kept.asked_fenced("boot".into(), "req-1".into());

    let pending = crate::state::SurfaceActivation {
        request: "req-1".into(),
        boot: "boot".into(),
        revision: None,
        failed: false,
        focus: None,
        active: true,
    };
    // Even 8 s after enqueue, an unresolved fenced request still accepts the move.
    let at_eight = start + Duration::from_secs(8);
    kept.observe_activation(Some(&pending), at_eight);
    assert_eq!(kept.decide(("boot", "w1"), exists, at_eight), Keep::Accept);

    // Once the activation resolves at t=8 s, grace runs for 5 s from resolution.
    let mut resolved = pending.clone();
    resolved.revision = Some(42);
    kept.observe_activation(Some(&resolved), at_eight);
    assert_eq!(
        kept.decide(("boot", "w1"), exists, at_eight + Duration::from_secs(4)),
        Keep::Accept
    );
    assert_eq!(
        kept.decide(("boot", "w1"), exists, at_eight + Duration::from_secs(6)),
        Keep::Restore("w0".into())
    );

    // A failed fenced activation drops the fence immediately instead of excusing moves.
    kept.asked_fenced("boot".into(), "req-2".into());
    let mut failed = pending;
    failed.request = "req-2".into();
    failed.failed = true;
    kept.observe_activation(Some(&failed), at_eight + Duration::from_secs(7));
    assert_eq!(
        kept.decide(("boot", "w1"), exists, at_eight + Duration::from_secs(7)),
        Keep::Restore("w0".into())
    );
}
