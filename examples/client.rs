use anyhow::{Context, Result, bail, ensure};
use aws_lc_rs::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING as ALG, EcdsaKeyPair, KeyPair},
};
use barepad_core::{security::*, wire::*, *};
use clap::Parser;
use std::{fs, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    net::TcpStream,
    time::{sleep, timeout},
};
use tokio_rustls::{
    TlsConnector,
    rustls::{self, ClientConfig, RootCertStore},
};
#[derive(Parser)]
struct Args {
    /// Read BPAD1 string from stdin
    #[arg(long)]
    pair: bool,
    /// IP:port, otherwise browse mDNS
    #[arg(long)]
    addr: Option<SocketAddr>,
    /// idle, move, tap, drag, scroll, five, stationary, stall, cancel, stress
    #[arg(long, default_value = "idle")]
    gesture: String,
    #[arg(long, default_value_t = 3)]
    seconds: u32,
}
async fn discover() -> Result<SocketAddr> {
    let md = mdns_sd::ServiceDaemon::new()?;
    let events = md.browse(SERVICE)?;
    loop {
        if let mdns_sd::ServiceEvent::ServiceResolved(s) = events.recv_async().await?
            && let Some(ip) = s
                .addresses
                .iter()
                .map(|a| a.to_ip_addr())
                .min_by_key(|a| !a.is_ipv4())
        {
            md.shutdown()?;
            return Ok(SocketAddr::new(ip, s.port));
        }
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    let path = dir("DATA")?.join("simulator.key");
    if !path.try_exists()? {
        save(
            &path,
            EcdsaKeyPair::generate_pkcs8(&ALG, &SystemRandom::new())
                .ok()
                .context("generate key")?
                .as_ref(),
        )?
    }
    let key = EcdsaKeyPair::from_pkcs8(&ALG, &fs::read(path)?)
        .ok()
        .context("read key")?;
    println!("Device {}", id(key.public_key().as_ref()));
    let pin = dir("DATA")?.join("simulator.der");
    let (cert, token) = if args.pair {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        let parts = line.trim().split(':').collect::<Vec<_>>();
        ensure!(parts.len() == 3 && parts[0] == "BPAD1");
        (hex::decode(parts[1])?, hex::decode(parts[2])?)
    } else {
        (fs::read(&pin).context("use --pair first")?, vec![0; 32])
    };
    ensure!(token.len() == 32);
    let mut roots = RootCertStore::empty();
    roots.add(cert.clone().into())?;
    let config =
        ClientConfig::builder_with_provider(rustls::crypto::aws_lc_rs::default_provider().into())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(roots)
            .with_no_client_auth();
    let tls = TlsConnector::from(Arc::new(config));
    let addr = match args.addr {
        Some(a) => a,
        None => timeout(Duration::from_secs(6), discover()).await??,
    };
    println!("Connecting to {addr}");
    let mut hello = vec![0x09, 0x60, 0x04, 0x38, 0x05, 0xdc, 0x02, 0xbc, 5, 0];
    hello.extend(key.public_key().as_ref());
    hello.extend(b"Simulator");
    let (io, tx, rx) = loop {
        let mut tx = 0;
        let mut rx = 0;
        let s = timeout(Duration::from_secs(3), TcpStream::connect(addr)).await??;
        s.set_nodelay(true)?;
        let mut io = timeout(
            Duration::from_secs(3),
            tls.connect("barepad.local".try_into()?, s),
        )
        .await??;
        ensure!(io.get_ref().1.peer_certificates().unwrap()[0].as_ref() == cert);
        send(&mut io, &mut tx, HELLO, &hello).await?;
        let ch = timeout(Duration::from_secs(3), expect(&mut io, &mut rx, CHALLENGE)).await??;
        ensure!(ch.len() == 66 && ch[32..64] == hex::decode(id(&cert))? && ch[64..] == [5, 0]);
        let t = token.clone();
        let sig = key
            .sign(&SystemRandom::new(), &signed(&hello, &ch, &t))
            .ok()
            .context("sign")?;
        send(
            &mut io,
            &mut tx,
            AUTH,
            &[t.as_slice(), sig.as_ref()].concat(),
        )
        .await?;
        let (k, p) = timeout(Duration::from_secs(3), read(&mut io, &mut rx)).await??;
        if k == PENDING {
            println!("Approve locally within the pairing window");
            sleep(Duration::from_secs(1)).await;
            continue;
        }
        ensure!(k == CONFIG, "server response {k} {p:?}");
        let backend = expect(&mut io, &mut rx, ACTIVE).await?;
        println!("Active backend {backend:?}");
        save(&pin, &cert)?;
        break (io, tx, rx);
    };
    simulate(io, tx, rx, args).await
}
async fn simulate(
    io: tokio_rustls::client::TlsStream<TcpStream>,
    mut tx: u32,
    mut rx: u32,
    args: Args,
) -> Result<()> {
    let (mut r, mut w) = tokio::io::split(io);
    let mut tick = tokio::time::interval(Duration::from_nanos(8_333_333));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut i = 0u64;
    loop {
        let reading = read(&mut r, &mut rx);
        tokio::pin!(reading);
        loop {
            tokio::select! {
                res = &mut reading => {
                    let (k,p) = res?;
                    if k == BYE && p.is_empty() {return Ok(())}
                    ensure!(k == PING && p.len()==4);
                    send(&mut w,&mut tx,PONG,&p).await?;
                    break
                },
                _ = tick.tick() => {
                    let end = i >= args.seconds as u64 * 120;
                    if args.gesture == "cancel" && i == 12 {
                        return send(&mut w,&mut tx,CANCEL,&[]).await
                    }
                    if let Some(p) = sample(&args.gesture,i,end)? {
                        send(&mut w,&mut tx,TOUCH,&p).await?;
                    }
                    if end {return send(&mut w,&mut tx,BYE,&[]).await}
                    i += 1;
                }
            }
        }
    }
}

fn sample(g: &str, i: u64, end: bool) -> Result<Option<Vec<u8>>> {
    let n = match g {
        "idle" => 0,
        "move" | "stationary" | "cancel" | "stall" | "stress" => 1,
        "five" => 5,
        "scroll" => 2,
        "tap" => u8::from(i < 8),
        "drag" => u8::from(!(6..15).contains(&i)),
        _ => bail!("invalid gesture"),
    };
    if !end
        && (g == "idle" || (g == "stall" && i != 0) || (g == "stationary" && !i.is_multiple_of(12)))
    {
        return Ok(None);
    }
    let count = if end { 0 } else { n };
    let mut p = (i * 8333).to_be_bytes().to_vec();
    p.push(count);
    let delta = (i % 240).min(240 - i % 240) as u16 * 120;
    for j in 0..count {
        p.push(j);
        let x = 12000
            + j as u16 * 8000
            + if matches!(g, "move" | "stress") || g == "drag" && i >= 15 {
                delta
            } else {
                0
            };
        let y = 20000u16 + if g == "scroll" { delta } else { 0 };
        p.extend(x.to_be_bytes());
        p.extend(y.to_be_bytes())
    }
    Ok(Some(p))
}
