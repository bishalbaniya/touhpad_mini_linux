pub mod input;
pub mod wire;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    time::Duration,
};
pub mod security;
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub bind: String,
    pub port: u16,
    pub backend: String,
    pub pointer: f64,
    pub scroll: f64,
    pub natural: bool,
    pub threshold_mm: f64,
    pub tap_ms: u64,
    pub double_ms: u64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            bind: "::".into(),
            port: 47600,
            backend: "auto".into(),
            pointer: 12.,
            scroll: 0.3,
            natural: false,
            threshold_mm: 0.8,
            tap_ms: 200,
            double_ms: 280,
        }
    }
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        self.bind
            .parse::<std::net::IpAddr>()
            .context("bind must be a local IP address")?;
        ensure!(
            self.port >= 1024 && matches!(self.backend.as_str(), "auto" | "native" | "mouse"),
            "invalid port or backend"
        );
        ensure!(
            (0.1..=100.).contains(&self.pointer)
                && (0.01..=10.).contains(&self.scroll)
                && (0.1..=5.).contains(&self.threshold_mm)
                && (50..=600).contains(&self.tap_ms)
                && (50..=800).contains(&self.double_ms),
            "setting out of bounds"
        );
        Ok(())
    }
    pub fn change(&self, key: &str, value: &str) -> Result<Self> {
        let mut v = serde_json::to_value(self)?;
        let entry = v.get_mut(key).context("unknown key")?;
        *entry = if entry.is_string() {
            value.into()
        } else {
            serde_json::from_str(value)?
        };
        let c: Config = serde_json::from_value(v)?;
        c.validate()?;
        Ok(c)
    }
}
pub fn dir(kind: &str) -> Result<PathBuf> {
    let root = match env::var_os(format!(
        "XDG_{kind}_{}",
        if kind == "RUNTIME" { "DIR" } else { "HOME" }
    )) {
        Some(v) => PathBuf::from(v),
        None => {
            ensure!(kind != "RUNTIME", "XDG_RUNTIME_DIR required");
            PathBuf::from(env::var("HOME")?).join(if kind == "CONFIG" {
                ".config"
            } else {
                ".local/share"
            })
        }
    };
    ensure!(root.is_absolute());
    let p = root.join("barepad");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&p)?;
    ensure!(p.symlink_metadata()?.is_dir());
    fs::set_permissions(&p, fs::Permissions::from_mode(0o700))?;
    Ok(p)
}
pub fn save(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    let tmp = path.with_extension(format!("tmp-{}", hex::encode(security::random()?)));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(data.as_ref())?;
    f.sync_all()?;
    fs::rename(tmp, path)?;
    fs::File::open(path.parent().unwrap())?.sync_all()?;
    Ok(())
}
pub fn socket() -> Result<PathBuf> {
    Ok(dir("RUNTIME")?.join("control.sock"))
}
pub fn request(args: &[&str]) -> Result<serde_json::Value> {
    let mut s = UnixStream::connect(socket()?).context("cannot reach barepadd, start it first")?;
    s.set_read_timeout(Some(Duration::from_secs(4)))?;
    s.write_all(&serde_json::to_vec(args)?)?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut b = vec![];
    s.take(1024 * 1024).read_to_end(&mut b)?;
    let v: serde_json::Value = serde_json::from_slice(&b)?;
    if let Some(msg) = v["error"].as_str() {
        anyhow::bail!("{msg}")
    }
    Ok(v)
}
pub fn service(action: &str) -> Result<()> {
    let o = std::process::Command::new("systemctl")
        .args(["--user", action, "barepadd.service"])
        .output()?;
    ensure!(
        o.status.success(),
        "systemctl {action}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    Ok(())
}
