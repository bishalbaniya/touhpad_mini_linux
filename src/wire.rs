use anyhow::{Result, bail, ensure};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
pub const SERVICE: &str = "_barepad._tcp.local.";
pub const HELLO: u8 = 1;
pub const CHALLENGE: u8 = 2;
pub const AUTH: u8 = 3;
pub const ACTIVE: u8 = 4;
pub const TOUCH: u8 = 5;
pub const CANCEL: u8 = 6;
pub const PING: u8 = 7;
pub const PONG: u8 = 8;
pub const CONFIG: u8 = 9;
pub const ERROR: u8 = 10;
pub const BYE: u8 = 11;
pub const PENDING: u8 = 12;
pub const MAX: usize = 256;

pub fn encode(kind: u8, seq: u32, data: &[u8]) -> Vec<u8> {
    let mut b = b"BPAD\x01\x00".to_vec();
    b.extend([kind, 0]);
    b.extend((data.len() as u32).to_be_bytes());
    b.extend(seq.to_be_bytes());
    b.extend(data);
    b
}
pub async fn send(
    w: &mut (impl AsyncWrite + Unpin),
    seq: &mut u32,
    kind: u8,
    data: &[u8],
) -> Result<()> {
    ensure!(data.len() <= MAX);
    w.write_all(&encode(kind, *seq, data)).await?;
    *seq = seq.wrapping_add(1);
    Ok(())
}
pub async fn read(r: &mut (impl AsyncRead + Unpin), seq: &mut u32) -> Result<(u8, Vec<u8>)> {
    let mut b = [0; 16];
    r.read_exact(&mut b).await?;
    ensure!(
        &b[..6] == b"BPAD\x01\x00"
            && (1..=12).contains(&b[6])
            && b[7] == 0
            && b[12..] == seq.to_be_bytes(),
        "invalid header"
    );
    let len = u32::from_be_bytes(b[8..12].try_into()?) as usize;
    ensure!(len <= MAX, "oversize");
    let mut p = vec![0; len];
    r.read_exact(&mut p).await?;
    *seq = seq.wrapping_add(1);
    Ok((b[6], p))
}
pub async fn expect(r: &mut (impl AsyncRead + Unpin), seq: &mut u32, k: u8) -> Result<Vec<u8>> {
    let (t, p) = read(r, seq).await?;
    if t == ERROR {
        bail!("peer error {p:?}")
    }
    ensure!(t == k, "expected {k}, received {t}");
    Ok(p)
}
pub struct Hello {
    pub width: i32,
    pub height: i32,
    pub max: u8,
    pub caps: u8,
    pub key: Vec<u8>,
    pub name: String,
}
impl Hello {
    pub fn parse(p: &[u8]) -> Result<Self> {
        ensure!((76..=123).contains(&p.len()));
        let u = |i: usize| u16::from_be_bytes([p[i], p[i + 1]]) as i32;
        let (px, py, width, height) = (u(0), u(2), u(4) * 4, u(6) * 4);
        ensure!(
            px >= py
                && py > 0
                && (1200..=12000).contains(&height)
                && (height..=16000).contains(&width)
                && width <= height * 4
        );
        ensure!((1..=5).contains(&p[8]) && p[9] <= 3 && p[10] == 4);
        let name = std::str::from_utf8(&p[75..])?;
        ensure!(
            !name.trim().is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || " -_.'()".contains(c))
        );
        Ok(Self {
            width,
            height,
            max: p[8],
            caps: p[9],
            key: p[10..75].to_vec(),
            name: name.into(),
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub id: u8,
    pub x: u16,
    pub y: u16,
}
pub fn snapshot(p: &[u8], max: u8, caps: u8) -> Result<(u64, Vec<Contact>)> {
    ensure!(p.len() >= 9 && p[8] <= max && max <= 5 && caps <= 3);
    let stride = 5 + caps.count_ones() as usize;
    ensure!(p.len() == 9 + stride * p[8] as usize);
    let mut out = Vec::with_capacity(5);
    for c in p[9..].chunks_exact(stride) {
        ensure!(!out.iter().any(|v: &Contact| v.id == c[0]));
        out.push(Contact {
            id: c[0],
            x: u16::from_be_bytes([c[1], c[2]]),
            y: u16::from_be_bytes([c[3], c[4]]),
        })
    }
    Ok((u64::from_be_bytes(p[..8].try_into()?), out))
}
