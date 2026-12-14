# Android integration

Implement a client only. The Linux daemon owns settings, approval, gesture policy and the virtual device. Use the [normative wire contract](../protocol/specification.md), [binary fixtures](../protocol/test-vectors/) and [Rust client](../examples/client.rs) together.

## Setup

Keep connection and pairing controls outside the touch surface. Make the touch activity immersive, landscape-only and solid `#777777`. Use Android NSD to browse `_barepad._tcp.` in the local domain. Resolve addresses and port, including the scope of link-local IPv6 addresses. Offer manual IP and port. Request networking, local discovery and camera permissions as appropriate to the target Android release. Stop browsing when connected. Discovery is untrusted.

1. Scan the QR from the Linux window or terminal. Decode DER with CertificateFactory. Scope a TLS 1.3 client context and trust manager to this server. Install only the scanned anchor, require the exact leaf bytes, check validity and verify the fixed hostname barepad.local. When connecting to an IP, layer the TLS socket with peer host barepad.local. Never install global trust overrides or silently replace a saved pin.
2. Generate an EC key using AndroidKeyStore, PURPOSE_SIGN, ECGenParameterSpec("secp256r1") and DIGEST_SHA256. Keep it non-exportable. Convert the ECPublicKey affine coordinates to unsigned 32-byte fields, stripping a BigInteger sign padding byte if present. Prefix 04. Do not send SubjectPublicKeyInfo. Show SHA-256 of the point as 64 lowercase hex digits for approval.
3. Set TCP_NODELAY. Use one reader and a single serialized writer on background dispatchers. DataInputStream.readFully and big-endian ByteBuffer work for the fixed header. Mask signed Java bytes with 255, shorts with 65535 and sequence integers with 0xffffffffL. Validate length before allocation. Flush each frame immediately.
4. Retain the exact HELLO bytes. Start with capabilities 0 and maximum 5. If the phone reports unreliable physical metrics, estimate width as 150 mm and derive height from the active pixel aspect ratio, within protocol bounds. For example, a 2400 × 1080 surface is 1500 × 675 in tenths of mm. Preserve the same coordinate space for every frame. Use a short ASCII model label.
5. Validate CHALLENGE and sign exactly the bytes below. Use the QR token through PENDING retries, then zero bytes on new connections. Keep the same key on retries. Clear the secret after success or expiry and save the pin and signing key alias privately. Never log a QR, private key or token.

```kotlin
val signer = Signature.getInstance("SHA256withECDSA")
signer.initSign(privateKey)
signer.update("BPAD-AUTH-1\u0000".toByteArray(Charsets.US_ASCII))
signer.update(challengePayload)
signer.update(token32)
signer.update(helloPayload)
val authPayload = token32 + signer.sign()
```

## Touch loop

After CONFIG and ACTIVE, start fresh with all fingers up. Use getPointerId(index), never the pointer index as identity. Transform to the visible landscape surface before normalizing. For each axis use `round(65535 * clamp(local / (extent - 1), 0, 1))` with a positive denominator. Do not invert Y. Use elapsedRealtimeNanos divided by 1000 and at least previous timestamp + 1. Snapshot immutable values before returning from the event callback.

- DOWN, POINTER_DOWN and MOVE include every active pointer. On POINTER_UP exclude actionIndex, which is still present in MotionEvent. UP produces count zero. Preserve IDs across index changes.
- Handle CANCEL, activity pause, lost focus, orientation or surface size change, queue overflow and excess fingers by cancelling and closing. Discard unsent input. Wait for all fingers up before restarting. Never synthesize a normal UP on cancellation.
- Send down/up transitions immediately. For movement aim at 120 Hz. Coalesce only adjacent moves with identical ID sets. Use a small bounded queue. While stationary resend the full snapshot every 100 ms with a new timestamp. Send no empty snapshots while idle.
- Prioritize matching PONGs even during touch activity. If the stream fails or server heartbeats stop, discard queued snapshots, reconnect after a short jittered delay (for example 250 ms, 500 ms, then 1 s), and repeat TLS and authentication. Stop automatic retries on explicit BYE, revocation or pin mismatch. Use bounded backoff while locked or busy. Never send input before ACTIVE.
- Linux handles button and gesture recognition. Do not send key events, gesture commands or screen contents.

For interoperability testing, parse each fixture independently with its recorded sequence. Verify the supplied DER signature with SHA256withECDSA against the public point, then change one byte and require failure. ECDSA signatures may differ between runs. Compare the signed message and decoded fields, not newly generated signature bytes.
