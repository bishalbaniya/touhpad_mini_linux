mod network;
use anyhow::{Context, Result, bail, ensure};
use barepad_core::{security::*, *};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, UnixListener, UnixStream},
    sync::oneshot,
    time::timeout,
};
type Shared = Arc<Mutex<State>>;
type Devices = BTreeMap<String, String>;
struct Pair {
    until: Instant,
    token: [u8; 32],
    pending: Option<(String, String)>,
}
struct Session {
    id: String,
    backend: String,
    rtt: Option<f64>,
    stop: Option<oneshot::Sender<()>>,
}
struct State {
    cfg: Config,
    live: Config,
    cert: Vec<u8>,
    trusted: Devices,
    pair: Option<Pair>,
    session: Option<Session>,
    display: String,
    discovery: bool,
    wake: Arc<tokio::sync::Notify>,
}
fn addresses(c: &Config) -> Vec<std::net::IpAddr> {
    let ip = c.bind.parse::<std::net::IpAddr>().unwrap();
    if !ip.is_unspecified() {
        return vec![ip];
    }
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .iter()
        .map(|i| i.ip())
        .filter(|a| !a.is_loopback() && (ip.is_ipv6() || a.is_ipv4()))
        .collect()
}
impl State {
    fn expire(&mut self) {
        if self
            .pair
            .as_ref()
            .is_some_and(|p| Instant::now() >= p.until)
        {
            self.pair = None
        }
    }
    fn trust(&mut self, map: Devices) -> Result<()> {
        save(
            &dir("DATA")?.join("trusted.json"),
            serde_json::to_vec(&map)?,
        )?;
        self.trusted = map;
        Ok(())
    }
    fn stop(&mut self) {
        if let Some(s) = &mut self.session {
            s.stop.take();
        }
    }
    fn control(&mut self, args: &[&str]) -> Result<Value> {
        self.expire();
        match args {
            ["status"] | ["doctor"] => {
                let mut v = json!({
                    "server": "running", "addresses": addresses(&self.live),
                    "bind": self.live.bind, "port": self.live.port, "session": self.display,
                    "discovery": self.discovery, "config": self.cfg,
                    "restart_required": self.live.bind != self.cfg.bind || self.live.port != self.cfg.port,
                    "connected": self.session.as_ref().map(|s| json!({
                        "id": s.id, "name": self.trusted.get(&s.id),
                        "backend": s.backend, "rtt_ms": s.rtt
                    })),
                    "trusted": self.trusted, "pairing": self.pair.is_some(),
                    "pending": self.pair.as_ref().and_then(|p|p.pending.as_ref())
                        .map(|(id,name)|json!({"id":id,"name":name}))
                });
                if args == ["doctor"] {
                    v["uinput"] = json!(
                        fs::OpenOptions::new()
                            .write(true)
                            .open("/dev/uinput")
                            .map(|_| "writable".to_string())
                            .unwrap_or_else(|e| e.to_string())
                    );
                    v["certificate_sha256"] = json!(id(&self.cert));
                }
                return Ok(v);
            }
            ["devices"] => return Ok(json!(self.trusted)),
            ["config", "get"] => return Ok(json!(self.cfg)),
            ["config", "set", k, v] => {
                let cfg = self.cfg.change(k, v)?;
                save(
                    &dir("CONFIG")?.join("config.toml"),
                    toml::to_string_pretty(&cfg)?,
                )?;
                self.stop();
                self.cfg = cfg;
                return Ok(
                    json!({"config":self.cfg,"restart_required":self.live.bind!=self.cfg.bind||self.live.port!=self.cfg.port}),
                );
            }
            ["pair"] => {
                let token = random()?;
                self.wake.notify_one();
                self.pair = Some(Pair {
                    token,
                    until: Instant::now() + Duration::from_secs(120),
                    pending: None,
                });
                return Ok(json!(format!(
                    "BPAD1:{}:{}",
                    hex::encode(&self.cert),
                    hex::encode(token)
                )));
            }
            ["approve", dev] => {
                let (id, name) = self
                    .pair
                    .as_ref()
                    .and_then(|p| p.pending.clone())
                    .context("no pending pairing")?;
                ensure!(id == *dev, "wrong device");
                let mut t = self.trusted.clone();
                t.insert(id, name);
                self.trust(t)?;
                self.pair = None;
            }
            ["forget", dev] => {
                let mut t = self.trusted.clone();
                ensure!(t.remove(*dev).is_some(), "unknown device");
                self.trust(t)?;
                self.pair = None;
                if self.session.as_ref().is_some_and(|s| s.id == *dev) {
                    self.stop()
                }
            }
            ["disconnect", dev] => {
                ensure!(
                    self.session.as_ref().is_some_and(|s| s.id == *dev),
                    "not connected"
                );
                self.stop()
            }
            ["cancel-pair"] => self.pair = None,
            _ => bail!("unknown command"),
        }
        Ok(json!("ok"))
    }
}
async fn control(mut sock: UnixStream, state: Shared) -> Result<()> {
    ensure!(sock.peer_cred()?.uid() == unsafe { libc::geteuid() });
    let mut b = vec![];
    (&mut sock).take(4097).read_to_end(&mut b).await?;
    ensure!(b.len() <= 4096);
    let args: Vec<&str> = serde_json::from_slice(&b)?;
    let reply = state
        .lock()
        .unwrap()
        .control(&args)
        .unwrap_or_else(|e| json!({"error":e.to_string()}));
    sock.write_all(&serde_json::to_vec(&reply)?).await?;
    Ok(())
}
fn advertise(cfg: &Config, cert: &[u8]) -> Result<mdns_sd::ServiceDaemon> {
    use mdns_sd::*;
    let name = format!("Barepad-{}", &id(cert)[..10]);
    let mut info = ServiceInfo::new(
        wire::SERVICE,
        &name,
        &format!("{name}.local."),
        addresses(cfg).as_slice(),
        cfg.port,
        None,
    )?;
    let ip = cfg.bind.parse::<std::net::IpAddr>()?;
    if !ip.is_unspecified() {
        info.set_interfaces(vec![IfKind::Addr(ip)])
    } else if ip.is_ipv4() {
        info.set_interfaces(vec![IfKind::IPv4])
    } else {
        info = info.enable_addr_auto()
    }
    let md = ServiceDaemon::new()?;
    md.register(info)?;
    Ok(md)
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    ensure!(
        unsafe { libc::geteuid() } != 0,
        "run as your graphical user"
    );
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir("RUNTIME")?.join("lock"))?;
    lock.try_lock().context("daemon already running")?;
    let path = socket()?;
    if path.try_exists()? {
        fs::remove_file(&path)?
    }
    let local = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let file = dir("CONFIG")?.join("config.toml");
    if !file.try_exists()? {
        save(&file, toml::to_string_pretty(&Config::default())?)?
    }
    let cfg: Config = toml::from_str(&fs::read_to_string(&file)?)?;
    cfg.validate()?;
    let file = dir("DATA")?.join("trusted.json");
    let trusted = if file.try_exists()? {
        serde_json::from_slice(&fs::read(file)?)?
    } else {
        Devices::new()
    };
    let (tls, cert) = tls()?;
    let addr = std::net::SocketAddr::new(cfg.bind.parse()?, cfg.port);
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    let md = advertise(&cfg, &cert)
        .map_err(|e| tracing::warn!(%e,"mDNS unavailable"))
        .ok();
    let state = Arc::new(Mutex::new(State {
        live: cfg.clone(),
        cfg,
        cert,
        trusted,
        pair: None,
        session: None,
        display: "unknown".into(),
        discovery: md.is_some(),
        wake: Arc::default(),
    }));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut jobs = tokio::task::JoinSet::new();
    let mut limiter = network::Limit::new(16);
    tracing::info!(%addr,"listening");
    let mut guard = tokio::spawn(network::monitor(state.clone()));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = term.recv() => break,
            _ = &mut guard => break,
            Ok((s,_)) = local.accept(), if jobs.len() < 48 => {
                let st = state.clone();
                jobs.spawn(async move {
                    let _ = timeout(Duration::from_secs(2),control(s,st)).await;
                });
            },
            Ok((s,peer)) = listener.accept() => {
                if jobs.len() < 32 && limiter.allow() && network::on_link(peer.ip()) {
                    let (st,t) = (state.clone(),tls.clone());
                    jobs.spawn(async move {
                        if let Err(e) = network::serve(s,t,st).await {
                            tracing::warn!(%peer,error=%e,"connection ended")
                        }
                    });
                }
            },
            Some(_) = jobs.join_next() => {}
        }
    }
    jobs.shutdown().await;
    if let Some(m) = md {
        let _ = m.shutdown();
    }
    fs::remove_file(path)?;
    Ok(())
}
