use super::*;
use barepad_core::{input::Output, wire::*};
use std::net::IpAddr;
use tokio::{
    net::TcpStream,
    process::Command,
    time::{sleep, sleep_until},
};
use tokio_rustls::TlsAcceptor;
pub fn on_link(remote: IpAddr) -> bool {
    use if_addrs::IfAddr::*;
    let ip = remote.to_canonical();
    ip.is_loopback()
        || if_addrs::get_if_addrs()
            .unwrap_or_default()
            .iter()
            .any(|i| match (&i.addr, ip) {
                (V4(a), IpAddr::V4(b)) => {
                    a.netmask.to_bits() != 0
                        && (a.ip.to_bits() ^ b.to_bits()) & a.netmask.to_bits() == 0
                }
                (V6(a), IpAddr::V6(b)) => {
                    a.netmask.to_bits() != 0
                        && (a.ip.to_bits() ^ b.to_bits()) & a.netmask.to_bits() == 0
                }
                _ => false,
            })
}
pub struct Limit {
    start: Instant,
    n: u32,
    max: u32,
}
impl Limit {
    pub fn new(max: u32) -> Self {
        Self {
            start: Instant::now(),
            n: 0,
            max,
        }
    }
    pub fn allow(&mut self) -> bool {
        if self.start.elapsed() >= Duration::from_secs(1) {
            self.start = Instant::now();
            self.n = 0
        }
        self.n += 1;
        self.n <= self.max
    }
}
async fn display() -> Result<String> {
    let uid = unsafe { libc::geteuid() }.to_string();
    let o = Command::new("loginctl")
        .kill_on_drop(true)
        .args([
            "show-session",
            "auto",
            "-p",
            "User",
            "-p",
            "Active",
            "-p",
            "LockedHint",
            "-p",
            "Type",
            "-p",
            "Remote",
        ])
        .output()
        .await?;
    let s = std::str::from_utf8(&o.stdout)?;
    for line in [
        "Active=yes",
        "LockedHint=no",
        "Remote=no",
        &format!("User={uid}"),
    ] {
        ensure!(s.lines().any(|l| l == line))
    }
    let kind = s
        .lines()
        .find_map(|l| l.strip_prefix("Type="))
        .context("no graphical session")?;
    ensure!(matches!(kind, "wayland" | "x11"));
    let lock = Command::new("pgrep")
        .kill_on_drop(true)
        .args(["-u", &uid, "-x", "hyprlock|swaylock|i3lock|xsecurelock"])
        .output()
        .await?;
    ensure!(lock.status.code() == Some(1));
    Ok(kind.into())
}
async fn check() -> String {
    timeout(Duration::from_millis(350), display())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| "locked/inactive/unknown".into())
}
pub async fn monitor(state: Shared) {
    let wake = state.lock().unwrap().wake.clone();
    loop {
        let kind = check().await;
        let interval = {
            let mut st = state.lock().unwrap();
            st.expire();
            if kind.contains('/') {
                st.stop();
                st.pair = None
            }
            st.display = kind;
            if st.session.is_some() {
                100
            } else if st.pair.is_some() {
                1000
            } else {
                10000
            }
        };
        tokio::select! {
            _ = wake.notified() => {},
            _ = sleep(Duration::from_millis(interval)) => {},
        }
    }
}
fn authenticate(st: &mut State, hello: &Hello, token: [u8; 32]) -> u8 {
    st.expire();
    let dev = id(&hello.key);
    if st.trusted.contains_key(&dev) {
        return ACTIVE;
    }
    if let Some(pair) = &mut st.pair
        && id(&token) == id(&pair.token)
        && pair.pending.as_ref().is_none_or(|p| p.0 == dev)
    {
        pair.pending = Some((dev, hello.name.clone()));
        return PENDING;
    }
    ERROR
}
pub async fn serve(s: TcpStream, tls: TlsAcceptor, state: Shared) -> Result<()> {
    s.set_nodelay(true)?;
    let (mut tx, mut rx) = (0, 0);
    let (mut io, h, token) = timeout(Duration::from_secs(3), async {
        let mut io = tls.accept(s).await?;
        let raw = expect(&mut io, &mut rx, HELLO).await?;
        let h = Hello::parse(&raw)?;
        let mut challenge = random()?.to_vec();
        challenge.extend(hex::decode(id(&state.lock().unwrap().cert))?);
        challenge.extend([h.max, h.caps]);
        send(&mut io, &mut tx, CHALLENGE, &challenge).await?;
        let proof = expect(&mut io, &mut rx, AUTH).await?;
        let token = verify(&h.key, &raw, &challenge, &proof)?;
        Ok::<_, anyhow::Error>((io, h, token))
    })
    .await??;
    let kind = check().await;
    let dev = id(&h.key);
    let (stop, mut stopped) = oneshot::channel();
    let decision = {
        let mut st = state.lock().unwrap();
        if kind.contains('/') {
            Err((ERROR, 3))
        } else {
            match authenticate(&mut st, &h, token) {
                PENDING => Err((PENDING, 0)),
                ACTIVE if st.session.is_some() => Err((ERROR, 2)),
                ACTIVE => {
                    st.wake.notify_one();
                    st.session = Some(Session {
                        id: dev.clone(),
                        backend: "starting".into(),
                        rtt: None,
                        stop: Some(stop),
                    });
                    Ok(st.cfg.clone())
                }
                _ => Err((ERROR, 1)),
            }
        }
    };
    let cfg = match decision {
        Ok(c) => c,
        Err((k, n)) => {
            let code = [n];
            send(&mut io, &mut tx, k, if n == 0 { &[] } else { &code[..] }).await?;
            return Ok(());
        }
    };
    let active = async {
        let mut output = match Output::open(&cfg, [h.width, h.height]).await {
            Ok(d) => d,
            Err(e) => {
                send(&mut io, &mut tx, ERROR, &[4]).await?;
                return Err(e);
            }
        };
        ensure!(!check().await.contains('/'), "desktop no longer active");
        state.lock().unwrap().session.as_mut().unwrap().backend = output.name().into();
        let parameters: Vec<_> = [120u16, 100, 500, 1000, 3000]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect();
        send(&mut io, &mut tx, CONFIG, &parameters).await?;
        send(
            &mut io,
            &mut tx,
            ACTIVE,
            &[if output.name() == "native" { 1 } else { 2 }],
        )
        .await?;
        tracing::info!(device=%dev,backend=output.name(),"activated");
        run(
            &mut io,
            rx,
            &mut tx,
            (h.max, h.caps),
            |c| Ok(output.frame(c, &cfg)?),
            |ms| state.lock().unwrap().session.as_mut().unwrap().rtt = Some(ms),
        )
        .await
    };
    // Dropping the active future releases the device before the socket is closed.
    let result = tokio::select! {
        biased;
        _ = &mut stopped => Ok(()),
        res = active => res,
    };
    state.lock().unwrap().session = None;
    if result.is_ok() {
        let _ = timeout(Duration::from_millis(100), send(&mut io, &mut tx, BYE, &[])).await;
    }
    use tokio::io::AsyncWriteExt;
    let _ = timeout(Duration::from_millis(100), io.shutdown()).await;
    result
}
fn boot_ms() -> i64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) };
    (i128::from(t.tv_sec) * 1000 + i128::from(t.tv_nsec) / 1_000_000) as i64
}
async fn run(
    io: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    mut rx: u32,
    tx: &mut u32,
    format: (u8, u8),
    mut frame: impl FnMut(&[Contact]) -> Result<()>,
    mut rtt: impl FnMut(f64),
) -> Result<()> {
    let (mut reader, mut writer) = tokio::io::split(io);
    let mut rate = Limit::new(360);
    let mut last = None;
    let mut input = None;
    let mut ping = None;
    let mut next = Instant::now() + Duration::from_secs(1);
    let mut alive = Instant::now();
    let mut boot = boot_ms();
    loop {
        let reading = read(&mut reader, &mut rx);
        tokio::pin!(reading);
        let (kind, p) = loop {
            let deadline = input
                .unwrap_or(alive + Duration::from_secs(3))
                .min(alive + Duration::from_secs(3));
            ensure!(Instant::now() < deadline, "watchdog timeout");
            // Keep the partial frame read alive across heartbeat ticks.
            tokio::select! {
                biased;
                _ = sleep_until(deadline.into()) => bail!("watchdog timeout"),
                _ = sleep_until(next.into()) => {
                    next = Instant::now() + Duration::from_secs(1);
                    if ping.is_none() {
                        let nonce = tx.to_be_bytes();
                        ping = Some((Instant::now(),nonce));
                        timeout(Duration::from_millis(100),send(&mut writer,tx,PING,&nonce)).await??;
                    }
                },
                v = &mut reading => break v?
            }
        };
        let now = boot_ms();
        ensure!(
            now - boot < 3000 && (input.is_none() || now - boot < 500),
            "suspended"
        );
        boot = now;
        ensure!(rate.allow(), "rate limit");
        match kind {
            TOUCH => {
                let (stamp, c) = snapshot(&p, format.0, format.1)?;
                ensure!(last.is_none_or(|l| stamp > l), "stale timestamp");
                last = Some(stamp);
                frame(&c)?;
                input = (!c.is_empty()).then(|| Instant::now() + Duration::from_millis(500));
            }
            PONG => {
                let (t, n) = ping.take().context("unexpected pong")?;
                ensure!(p == n);
                rtt(t.elapsed().as_secs_f64() * 1000.);
                alive = Instant::now()
            }
            PING if p.len() == 4 => {
                timeout(Duration::from_millis(100), send(&mut writer, tx, PONG, &p)).await??
            }
            CANCEL | BYE if p.is_empty() => return Ok(()),
            _ => bail!("invalid active frame"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use tokio::io::{DuplexStream, duplex};
    fn mock() -> (
        DuplexStream,
        Arc<AtomicUsize>,
        tokio::task::JoinHandle<Result<()>>,
    ) {
        let (client, server) = duplex(2048);
        let seen = Arc::new(AtomicUsize::default());
        let n = seen.clone();
        let task = tokio::spawn(async move {
            run(
                server,
                0,
                &mut 0,
                (5, 0),
                |_| {
                    n.fetch_add(1, SeqCst);
                    Ok(())
                },
                |_| {},
            )
            .await
        });
        (client, seen, task)
    }
    async fn touch(c: &mut DuplexStream, seq: &mut u32, stamp: u64) {
        let mut p = stamp.to_be_bytes().to_vec();
        p.extend([1, 1, 0, 0, 0, 0]);
        send(c, seq, TOUCH, &p).await.unwrap()
    }
    #[tokio::test]
    async fn stationary_stall() {
        let (mut c, n, t) = mock();
        let mut seq = 0;
        for i in 0..5 {
            touch(&mut c, &mut seq, i).await;
            sleep(Duration::from_millis(75)).await
        }
        assert!(!t.is_finished());
        assert!(
            timeout(Duration::from_millis(700), t)
                .await
                .unwrap()
                .unwrap()
                .is_err()
        );
        assert_eq!(n.load(SeqCst), 5)
    }
    #[tokio::test]
    async fn stale_after_cancel() {
        let (mut c, n, t) = mock();
        let mut seq = 0;
        touch(&mut c, &mut seq, 2).await;
        send(&mut c, &mut seq, CANCEL, &[]).await.unwrap();
        touch(&mut c, &mut seq, 3).await;
        t.await.unwrap().unwrap();
        assert_eq!(n.load(SeqCst), 1);
        let (mut c, n, t) = mock();
        let mut seq = 0;
        touch(&mut c, &mut seq, 2).await;
        touch(&mut c, &mut seq, 2).await;
        assert!(t.await.unwrap().is_err());
        assert_eq!(n.load(SeqCst), 1)
    }
    #[tokio::test]
    async fn sustained() {
        let (mut c, n, t) = mock();
        let mut seq = 0;
        let mut rx = 0;
        let mut tick = tokio::time::interval(Duration::from_nanos(8_333_333));
        for i in 0..260 {
            tick.tick().await;
            touch(&mut c, &mut seq, i).await;
            if i == 130 || i == 250 {
                let p = expect(&mut c, &mut rx, PING).await.unwrap();
                send(&mut c, &mut seq, PONG, &p).await.unwrap()
            }
        }
        drop(c);
        assert!(t.await.unwrap().is_err());
        assert_eq!(n.load(SeqCst), 260)
    }
}
