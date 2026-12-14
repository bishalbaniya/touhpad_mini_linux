use barepad_core::{
    Config,
    input::{Gesture, Slots},
    wire::Contact,
};
use evdev::{AbsoluteAxisCode as A, EventType, InputEvent, KeyCode as K, RelativeAxisCode as R};
use std::time::{Duration, Instant};
fn c(id: u8, x: u16) -> Contact {
    Contact { id, x, y: 10000 }
}
fn gesture(frames: &[&[Contact]]) -> Vec<(u16, i32)> {
    let start = Instant::now();
    let mut g = Gesture::default();
    frames
        .iter()
        .enumerate()
        .flat_map(|(i, v)| {
            g.update(
                v,
                start + Duration::from_millis(20 * i as u64),
                [6000, 2800],
                &Config::default(),
            )
        })
        .flatten()
        .map(|e| (e.code(), e.value()))
        .collect()
}
#[test]
fn tap() {
    let a = c(1, 0);
    let b = c(2, 0);
    let d = c(3, 0);
    assert!(gesture(&[&[a]]).is_empty());
    assert_eq!(
        gesture(&[&[a], &[], &[a], &[]]),
        [(272, 1), (272, 0), (272, 1), (272, 0)]
    );
    assert_eq!(gesture(&[&[a], &[a, b], &[b], &[]]), [(273, 1), (273, 0)]);
    assert_eq!(gesture(&[&[a, b, d], &[]]), [(274, 1), (274, 0)]);
    assert!(gesture(&[&[a], &[b], &[]]).is_empty())
}
#[test]
fn scroll_and_lock() {
    let a = c(1, 0);
    let b = c(2, 0);
    let e = gesture(&[&[a, b], &[c(1, 5000), c(2, 5000)], &[b], &[c(2, 6000)], &[]]);
    assert_eq!(e, [(R::REL_HWHEEL.0, 3)]);
    let mut a2 = a;
    let mut b2 = b;
    a2.y += 6000;
    b2.y += 6000;
    assert_eq!(gesture(&[&[a, b], &[a2, b2], &[]]), [(R::REL_WHEEL.0, -1)]);
    assert_eq!(
        gesture(&[&[a], &[c(1, 1000)], &[a, b], &[]]),
        [(R::REL_X.0, 27)]
    );
}
#[test]
fn drag_cancel() {
    let mut g = Gesture::default();
    let mut out = vec![];
    let now = Instant::now();
    for f in [vec![c(1, 0)], vec![], vec![c(2, 0)], vec![c(2, 1000)]] {
        out.extend(g.update(&f, now, [6000, 2800], &Config::default()))
    }
    assert_eq!(out[2][0].code(), K::BTN_LEFT.0);
    assert_eq!(out[2][0].value(), 1);
    assert_eq!(g.cancel()[0].value(), 0);
    assert!(g.cancel().is_empty())
}
#[test]
fn slots() {
    let mut s = Slots::default();
    let mut points = (0..5).map(|i| c(i, 100)).collect::<Vec<_>>();
    let ids = |events: Vec<InputEvent>| {
        events
            .iter()
            .filter(|e| {
                e.event_type() == EventType::ABSOLUTE && e.code() == A::ABS_MT_TRACKING_ID.0
            })
            .map(|e| e.value())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(s.update(&points, 6000, 2800)), [0, 1, 2, 3, 4]);
    points.reverse();
    assert!(ids(s.update(&points, 6000, 2800)).is_empty());
    points[2] = c(30, 200);
    assert_eq!(ids(s.update(&points, 6000, 2800)), [-1, 5]);
    assert_eq!(ids(s.update(&[], 6000, 2800)), [-1; 5]);
}

#[test]
fn fractional_motion_and_natural_scroll() {
    let mut g = Gesture::default();
    let now = Instant::now();
    let cfg = Config {
        pointer: 0.5,
        natural: true,
        ..Default::default()
    };
    let mut events = vec![];
    for i in 0..=10 {
        events.extend(g.update(&[c(1, i * 500)], now, [6000, 2800], &cfg));
    }
    assert_eq!(events.iter().flatten().map(|e| e.value()).sum::<i32>(), 5);
    g.cancel();
    let points = [c(1, 0), c(2, 0)];
    g.update(&points, now, [6000, 2800], &cfg);
    let steps = g.update(&[c(1, 5000), c(2, 5000)], now, [6000, 2800], &cfg);
    assert_eq!(steps[0][0].value(), -3);
}
#[test]
fn invalid_config_and_timeout() {
    let cfg = Config::default();
    for (k, v) in [
        ("port", "0"),
        ("backend", "both"),
        ("pointer", "-1"),
        ("bind", "example.org"),
        ("unknown", "1"),
    ] {
        assert!(cfg.change(k, v).is_err())
    }
    let mut g = Gesture::default();
    let now = Instant::now();
    g.update(&[c(2, 400)], now, [6000, 2800], &cfg);
    assert!(
        g.update(&[], now + Duration::from_millis(300), [6000, 2800], &cfg)
            .is_empty()
    );
}
