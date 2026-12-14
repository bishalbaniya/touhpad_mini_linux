use anyhow::Result;
use barepad_core::*;
use clap::{Parser, Subcommand};
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}
#[derive(Subcommand)]
enum Cmd {
    Status,
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
    Doctor,
    Devices,
    /// Print a QR code or pipe the raw pairing string to the test client.
    Pair {
        #[arg(long)]
        raw: bool,
    },
    CancelPair,
    Approve {
        id: String,
    },
    Forget {
        id: String,
    },
    Disconnect {
        id: String,
    },
    Config {
        #[command(subcommand)]
        command: Setting,
    },
}
#[derive(Subcommand)]
enum Setting {
    Get,
    Set { key: String, value: String },
}
fn main() -> Result<()> {
    use Cmd::*;
    let cmd = Cli::parse().command;
    let args = match &cmd {
        Start => return service("start"),
        Stop => return service("stop"),
        Restart => return service("restart"),
        Enable => return service("enable"),
        Disable => return service("disable"),
        Status => vec!["status"],
        Doctor => vec!["doctor"],
        Devices => vec!["devices"],
        Pair { raw } => {
            let v = request(&["pair"])?;
            let s = v.as_str().unwrap();
            if *raw {
                println!("{s}")
            } else {
                let q = qrcode::QrCode::new(s.as_bytes())?;
                println!(
                    "{}",
                    q.render::<qrcode::render::unicode::Dense1x2>()
                        .dark_color(qrcode::render::unicode::Dense1x2::Light)
                        .light_color(qrcode::render::unicode::Dense1x2::Dark)
                        .build()
                );
                eprintln!(
                    "Scan within 120 seconds. Check barepadctl status, then barepadctl approve <id>."
                )
            }
            return Ok(());
        }
        CancelPair => vec!["cancel-pair"],
        Approve { id } => vec!["approve", id],
        Disconnect { id } => vec!["disconnect", id],
        Forget { id } => vec!["forget", id],
        Config {
            command: Setting::Get,
        } => vec!["config", "get"],
        Config {
            command: Setting::Set { key, value },
        } => vec!["config", "set", key, value],
    };
    println!("{}", serde_json::to_string_pretty(&request(&args)?)?);
    Ok(())
}
