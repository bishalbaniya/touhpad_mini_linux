use evdev::{AbsoluteAxisCode as A, KeyCode as K, RelativeAxisCode as R, uinput::VirtualDevice, *};
use std::io;
const TOOLS: [K; 5] = [
    K::BTN_TOOL_FINGER,
    K::BTN_TOOL_DOUBLETAP,
    K::BTN_TOOL_TRIPLETAP,
    K::BTN_TOOL_QUADTAP,
    K::BTN_TOOL_QUINTTAP,
];
pub fn pad(w: i32, h: i32) -> io::Result<VirtualDevice> {
    let keys = TOOLS
        .into_iter()
        .chain([K::BTN_LEFT, K::BTN_TOUCH])
        .collect::<AttributeSet<_>>();
    let mut b = VirtualDevice::builder()?
        .name(&"Barepad Touchpad")
        .input_id(InputId::new(BusType::BUS_VIRTUAL, 0x1234, 0xbad, 1))
        .with_properties(
            &[PropType::POINTER, PropType::BUTTONPAD]
                .into_iter()
                .collect::<AttributeSet<_>>(),
        )?
        .with_keys(&keys)?;
    for (axis, max, res) in [
        (A::ABS_X, w, 40),
        (A::ABS_Y, h, 40),
        (A::ABS_MT_POSITION_X, w, 40),
        (A::ABS_MT_POSITION_Y, h, 40),
        (A::ABS_MT_SLOT, 4, 0),
        (A::ABS_MT_TRACKING_ID, 65535, 0),
    ] {
        b = b.with_absolute_axis(&UinputAbsSetup::new(
            axis,
            AbsInfo::new(0, 0, max, 0, 0, res),
        ))?;
    }
    b.build()
}
use crate::{Config, wire::Contact};
use std::time::{Duration, Instant};
fn key(code: K, n: bool) -> InputEvent {
    InputEvent::new(EventType::KEY.0, code.0, n as i32)
}
fn abs(code: A, n: i32) -> InputEvent {
    InputEvent::new(EventType::ABSOLUTE.0, code.0, n)
}
#[derive(Default)]
pub struct Slots {
    slots: [Option<(u8, u16)>; 5],
    next: u16,
}
impl Slots {
    pub fn update(&mut self, c: &[Contact], w: i32, h: i32) -> Vec<InputEvent> {
        let mut e = vec![key(K::BTN_TOUCH, !c.is_empty())];
        for (i, s) in self.slots.iter_mut().enumerate() {
            if s.is_some_and(|(id, _)| !c.iter().any(|p| p.id == id)) {
                e.extend([
                    abs(A::ABS_MT_SLOT, i as i32),
                    abs(A::ABS_MT_TRACKING_ID, -1),
                ]);
                *s = None;
            }
        }
        for p in c {
            let old = self
                .slots
                .iter()
                .position(|s| s.is_some_and(|(id, _)| id == p.id));
            let Some(i) = old.or_else(|| self.slots.iter().position(Option::is_none)) else {
                continue;
            };
            e.push(abs(A::ABS_MT_SLOT, i as i32));
            if old.is_none() {
                while self.slots.iter().flatten().any(|s| s.1 == self.next) {
                    self.next = self.next.wrapping_add(1)
                }
                self.slots[i] = Some((p.id, self.next));
                e.push(abs(A::ABS_MT_TRACKING_ID, self.next.into()));
                self.next = self.next.wrapping_add(1);
            }
            let (x, y) = (p.x as i32 * w / 65535, p.y as i32 * h / 65535);
            e.extend([abs(A::ABS_MT_POSITION_X, x), abs(A::ABS_MT_POSITION_Y, y)]);
            if Some(i) == self.slots.iter().position(Option::is_some) {
                e.extend([abs(A::ABS_X, x), abs(A::ABS_Y, y)])
            }
        }
        for (i, k) in TOOLS.iter().enumerate() {
            e.push(key(*k, c.len() == i + 1))
        }
        e
    }
}
fn mouse() -> io::Result<VirtualDevice> {
    VirtualDevice::builder()?
        .name(&"Barepad Mouse")
        .with_keys(
            &[K::BTN_LEFT, K::BTN_RIGHT, K::BTN_MIDDLE]
                .into_iter()
                .collect::<AttributeSet<_>>(),
        )?
        .with_relative_axes(
            &[R::REL_X, R::REL_Y, R::REL_WHEEL, R::REL_HWHEEL]
                .into_iter()
                .collect::<AttributeSet<_>>(),
        )?
        .build()
}

#[derive(Default, PartialEq)]
enum Mode {
    #[default]
    Tap,
    Move,
    Scroll,
    Drag,
    Blocked,
}
#[derive(Default)]
pub struct Gesture {
    start: Option<Instant>,
    last_tap: Option<Instant>,
    peak: usize,
    mode: Mode,
    prev: Vec<Contact>,
    base: Vec<Contact>,
    fraction: [f64; 2],
    drag_candidate: bool,
}
impl Gesture {
    pub fn cancel(&mut self) -> Vec<InputEvent> {
        let pressed = self.mode == Mode::Drag;
        *self = Self::default();
        if pressed {
            vec![key(K::BTN_LEFT, false)]
        } else {
            vec![]
        }
    }
    pub fn update(
        &mut self,
        c: &[Contact],
        now: Instant,
        size: [i32; 2],
        cfg: &Config,
    ) -> Vec<Vec<InputEvent>> {
        let mut out = vec![];
        if c.is_empty() {
            if self.mode == Mode::Tap
                && self
                    .start
                    .is_some_and(|s| now.duration_since(s).as_millis() <= cfg.tap_ms as u128)
                && (1..=3).contains(&self.peak)
            {
                let button = [K::BTN_LEFT, K::BTN_RIGHT, K::BTN_MIDDLE][self.peak - 1];
                out.extend([vec![key(button, true)], vec![key(button, false)]]);
                self.last_tap = (self.peak == 1).then_some(now);
            } else if self.mode == Mode::Drag {
                out.push(vec![key(K::BTN_LEFT, false)])
            }
            self.start = None;
            self.prev.clear();
            self.peak = 0;
            self.mode = Mode::Tap;
            self.fraction = [0.; 2];
            return out;
        }
        if self.start.is_none() {
            self.start = Some(now);
            self.drag_candidate = self
                .last_tap
                .take()
                .is_some_and(|t| now.duration_since(t) <= Duration::from_millis(cfg.double_ms));
        }
        let same = |a: &Contact, b: &Contact| a.id == b.id;
        let joined = c.iter().any(|p| !self.prev.iter().any(|q| same(p, q)));
        let left = self.prev.iter().any(|p| !c.iter().any(|q| same(p, q)));
        if joined || left {
            if self.mode == Mode::Drag {
                out.push(vec![key(K::BTN_LEFT, false)])
            }
            if self.mode != Mode::Tap
                || c.len() > 3
                || (joined && (left || self.peak > self.prev.len()))
            {
                self.mode = Mode::Blocked
            }
            self.peak = self.peak.max(c.len());
            self.base = c.to_vec();
            self.prev = c.to_vec();
            return out;
        }
        if self.mode == Mode::Blocked {
            return out;
        }
        let delta = |p: &Contact, q: &Contact| {
            [
                (p.x as f64 - q.x as f64) * size[0] as f64 / (40. * 65535.),
                (p.y as f64 - q.y as f64) * size[1] as f64 / (40. * 65535.),
            ]
        };
        let mut motion = [0.; 2];
        let mut max: f64 = 0.;
        for p in c {
            let d = delta(p, self.base.iter().find(|q| same(p, q)).unwrap());
            max = max.max(d[0].hypot(d[1]));
            let v = delta(p, self.prev.iter().find(|q| same(p, q)).unwrap());
            for i in 0..2 {
                motion[i] += v[i] / c.len() as f64
            }
        }
        self.prev = c.to_vec();
        if self.mode == Mode::Tap {
            if max < cfg.threshold_mm {
                return out;
            }
            self.mode = match (self.peak, c.len()) {
                (1, 1) if self.drag_candidate => {
                    out.push(vec![key(K::BTN_LEFT, true)]);
                    Mode::Drag
                }
                (1, 1) => Mode::Move,
                (2, 2) => Mode::Scroll,
                _ => Mode::Blocked,
            };
        }
        if self.mode == Mode::Blocked {
            return out;
        }
        let scroll = self.mode == Mode::Scroll;
        let axes = if scroll {
            [R::REL_HWHEEL, R::REL_WHEEL]
        } else {
            [R::REL_X, R::REL_Y]
        };
        let mut events = vec![];
        for i in 0..2 {
            let gain = if scroll {
                cfg.scroll * if cfg.natural ^ (i == 1) { -1. } else { 1. }
            } else {
                cfg.pointer
            };
            self.fraction[i] += motion[i] * gain;
            let n = self.fraction[i].trunc() as i32;
            self.fraction[i] -= n as f64;
            if n != 0 {
                events.push(InputEvent::new(EventType::RELATIVE.0, axes[i].0, n))
            }
        }
        if !events.is_empty() {
            out.push(events)
        }
        out
    }
}
pub struct Output {
    dev: VirtualDevice,
    native: bool,
    size: [i32; 2],
    slots: Slots,
    gesture: Gesture,
}
impl Output {
    pub async fn open(cfg: &Config, size: [i32; 2]) -> anyhow::Result<Self> {
        let mut native = cfg.backend != "mouse";
        let mut dev = if native {
            match pad(size[0], size[1]) {
                Ok(d) => d,
                Err(e) if cfg.backend == "auto" => {
                    tracing::warn!(error=%e, "touchpad creation failed, trying virtual mouse");
                    native = false;
                    mouse()?
                }
                Err(e) => return Err(e.into()),
            }
        } else {
            mouse()?
        };
        tokio::time::sleep(Duration::from_millis(200)).await;
        if native && cfg.backend == "auto" {
            use std::os::unix::fs::MetadataExt;
            let node = dev
                .enumerate_dev_nodes_blocking()
                .ok()
                .and_then(|mut nodes| nodes.next()?.ok());
            let ok = node
                .and_then(|n| n.metadata().ok())
                .and_then(|m| {
                    std::fs::read_to_string(format!(
                        "/run/udev/data/c{}:{}",
                        libc::major(m.rdev()),
                        libc::minor(m.rdev())
                    ))
                    .ok()
                })
                .is_some_and(|s| s.lines().any(|l| l == "E:ID_INPUT_TOUCHPAD=1"));
            if !ok {
                drop(dev);
                dev = mouse()?;
                native = false;
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
        Ok(Self {
            dev,
            native,
            size,
            slots: Slots::default(),
            gesture: Gesture::default(),
        })
    }
    pub fn name(&self) -> &'static str {
        if self.native { "native" } else { "mouse" }
    }
    pub fn frame(&mut self, c: &[Contact], cfg: &Config) -> io::Result<()> {
        if self.native {
            self.dev
                .emit(&self.slots.update(c, self.size[0], self.size[1]))
        } else {
            for events in self.gesture.update(c, Instant::now(), self.size, cfg) {
                self.dev.emit(&events)?
            }
            Ok(())
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        let events = if self.native {
            self.slots.update(&[], self.size[0], self.size[1])
        } else {
            self.gesture.cancel()
        };
        let _ = self.dev.emit(&events);
    }
}
