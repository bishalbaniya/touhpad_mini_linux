fn main() -> anyhow::Result<()> {
    let mut d = barepad_core::input::pad(6000, 2800)?;
    for p in d.enumerate_dev_nodes_blocking()? {
        println!("{}", p?.display());
    }
    std::thread::sleep(std::time::Duration::from_secs(20));
    Ok(())
}
