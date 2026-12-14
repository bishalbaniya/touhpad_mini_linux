use barepad_core::{security, wire::*};
use proptest::prelude::*;
use tokio::io::AsyncWriteExt;
#[tokio::test]
async fn exchange() {
    let v: serde_json::Value =
        serde_json::from_str(include_str!("../protocol/test-vectors/vectors.json")).unwrap();
    for (name, hex) in v["frames"].as_object().unwrap() {
        let data = std::fs::read(format!("protocol/test-vectors/{name}.bin")).unwrap();
        assert_eq!(hex::encode(&data), hex.as_str().unwrap());
        let mut seq = u32::from_be_bytes(data[12..16].try_into().unwrap());
        let (kind, p) = read(&mut data.as_slice(), &mut seq).await.unwrap();
        assert_eq!(encode(kind, seq - 1, &p), data);
    }
    let raw = &include_bytes!("../protocol/test-vectors/hello.bin")[16..];
    let h = Hello::parse(raw).unwrap();
    assert_eq!(security::id(&h.key), v["device_id"]);
    let mut ch = include_bytes!("../protocol/test-vectors/challenge.bin")[16..].to_vec();
    let auth = &include_bytes!("../protocol/test-vectors/auth.bin")[16..];
    let token = security::verify(&h.key, raw, &ch, auth).unwrap();
    assert_eq!(
        hex::encode(security::signed(raw, &ch, &token)),
        v["signed_message"]
    );
    ch[3] ^= 1;
    assert!(security::verify(&h.key, raw, &ch, auth).is_err());
    let (t, c) = snapshot(
        &include_bytes!("../protocol/test-vectors/touch.bin")[16..],
        h.max,
        h.caps,
    )
    .unwrap();
    assert_eq!((t, c.len(), c[0].x, c[1].y), (1_000_000, 2, 32768, 4660));
}
#[tokio::test]
async fn fragmented_and_invalid() {
    let (mut a, mut b) = tokio::io::duplex(1);
    let bytes = encode(TOUCH, 0, &[0; 9]);
    let (w, r) = tokio::join!(a.write_all(&bytes), async { read(&mut b, &mut 0).await });
    w.unwrap();
    assert_eq!(r.unwrap(), (TOUCH, vec![0; 9]));
    for i in [0, 4, 5, 6, 7, 8, 15] {
        let mut bad = bytes.clone();
        bad[i] ^= 0xff;
        assert!(read(&mut bad.as_slice(), &mut 0).await.is_err())
    }
    assert!(read(&mut &bytes[..20], &mut 0).await.is_err());
    let mut p = [0; 19];
    p[8] = 2;
    assert!(snapshot(&p, 5, 0).is_err());
    p[14] = 1;
    assert!(snapshot(&p, 1, 0).is_err());
}
proptest! {
#[test]fn arbitrary_payloads(v in prop::collection::vec(any::<u8>(),0..300),cap in 0u8..4){
let _=Hello::parse(&v);
if let Ok((_,c))=snapshot(&v,5,cap){prop_assert!(c.len()<=5);prop_assert_eq!(v.len(),9+c.len()*(5+cap.count_ones() as usize));}
}
}
