use crate::{dir, save};
use anyhow::{Context, Result, ensure};
use aws_lc_rs::{
    digest,
    rand::{SecureRandom, SystemRandom},
    signature,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    },
};
pub fn random() -> Result<[u8; 32]> {
    let mut r = [0; 32];
    SystemRandom::new()
        .fill(&mut r)
        .ok()
        .context("randomness unavailable")?;
    Ok(r)
}
pub fn id(key: &[u8]) -> String {
    hex::encode(digest::digest(&digest::SHA256, key))
}
pub fn tls() -> Result<(TlsAcceptor, Vec<u8>)> {
    let path = dir("DATA")?.join("identity.json");
    if !path.try_exists()? {
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec!["barepad.local".into()])?;
        save(
            &path,
            serde_json::to_vec(&(cert.der().as_ref(), signing_key.serialize_der()))?,
        )?;
    }
    let (cert, key): (Vec<u8>, Vec<u8>) = serde_json::from_slice(&std::fs::read(path)?)?;
    let mut config = ServerConfig::builder_with_provider(
        tokio_rustls::rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_protocol_versions(&[&tokio_rustls::rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(cert.clone())],
        PrivatePkcs8KeyDer::from(key).into(),
    )?;
    config.send_tls13_tickets = 0;
    Ok((TlsAcceptor::from(std::sync::Arc::new(config)), cert))
}
pub fn signed(hello: &[u8], challenge: &[u8], token: &[u8]) -> Vec<u8> {
    [b"BPAD-AUTH-1\0".as_slice(), challenge, token, hello].concat()
}
pub fn verify(key: &[u8], hello: &[u8], challenge: &[u8], auth: &[u8]) -> Result<[u8; 32]> {
    ensure!((40..=104).contains(&auth.len()));
    let (token, sig) = auth.split_at(32);
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, key)
        .verify(&signed(hello, challenge, token), sig)
        .ok()
        .context("invalid proof")?;
    Ok(token.try_into()?)
}
