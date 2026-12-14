# Barepad wire protocol 1.0

The client initiates TCP to the IP and port from DNS-SD service `_barepad._tcp.local.` or a manually entered address (default 47600). No TXT fields are required. Use TCP_NODELAY on both ends. One TLS 1.3 connection carries one session. No plaintext, ALPN requirement, TLS client certificate, early input or application resumption. All integers below are unsigned big-endian. Bytes and UTF-8 strings have no padding, length prefix or terminator unless shown.

## Bootstrap and identity

Linux displays a QR code containing exactly the ASCII text `BPAD1:<cert>:<token>`. Both fields are lowercase hex. Cert is the complete DER leaf certificate of the local server, token is 32 cryptographically random bytes. This is a secret for one approval, valid for 120 seconds. A new QR invalidates the old one. Keep the QR and token private. The QR contains no address. Use discovery or manual IP independently.

Before sending any protocol message validate the TLS leaf against the **exact scanned or previously pinned DER**. Use this certificate as the sole trust anchor, check validity and the fixed DNS name `barepad.local` independent of the transport IP. Use this name for SNI. Reject identity changes. Never learn a pin from discovery or the connection itself.

Create one persistent ECDSA P-256 signing key per pairing identity. The public point is SEC1 uncompressed, 04 followed by big-endian X and Y each left-padded to 32 bytes. The device ID shown on both devices is lowercase hex SHA-256 of those 65 bytes. The laptop stores this digest and approved display name. Always prove possession of the private key, including on first contact.

## Framing

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | 4 | ASCII BPAD (42 50 41 44 hex) |
| 4 | 1 | Major 1 |
| 5 | 1 | Minor 0 |
| 6 | 1 | Message ID below, decimal |
| 7 | 1 | Flags 0 |
| 8 | 4 | Payload byte count 0–256 excluding header |
| 12 | 4 | Sequence starting at 0 per direction per TLS connection, increment by one for every message modulo 2^32 |

Read exactly 16 bytes, validate before allocating, then read exactly the stated length. Reject unknown types, versions, nonzero flags, unexpected sequence, wrong lengths, invalid fields, truncation and out-of-state messages. Close on violation. TCP packet and TLS record boundaries have no meaning.

## Messages

| ID | Direction | Message | Payload in order |
|---|---|---|---|
| 1 | C → S | HELLO | widthPx u16, heightPx u16, widthTenthsMm u16, heightTenthsMm u16, maxContacts u8, capabilities u8, publicPoint 65 bytes, name remaining 1–48 bytes |
| 2 | S → C | CHALLENGE | random nonce 32 bytes, SHA-256 of pinned DER 32 bytes, accepted maxContacts u8, accepted capabilities u8 |
| 3 | C → S | AUTH | token 32 bytes, DER ECDSA signature remaining 8–72 bytes |
| 4 | S → C | ACTIVE | selected backend u8, 1 native or 2 mouse |
| 5 | C → S | TOUCH | timestampUs u64, count u8, count consecutive contact records |
| 6 | C → S | CANCEL | empty, abort session |
| 7 | either | PING | opaque 4 bytes |
| 8 | either | PONG | exact 4 bytes echoing outstanding PING |
| 9 | S → C | CONFIG | five u16 fields, target Hz 120, stationary interval ms 100, watchdog ms 500, ping ms 1000, timeout ms 3000 |
| 10 | S → C | ERROR | code u8, terminal |
| 11 | either | BYE | empty, session ended |
| 12 | S → C | PENDING | empty, waiting for local approval, connection ends |

HELLO requires widthPx ≥ heightPx ≥ 1. Physical height is 300–3000 tenths of a millimetre. Width must be between height and min(4000, 4 × height). The physical dimensions determine the aspect ratio. Supply the actual active area. Pixel dimensions describe the same area. Maximum contacts 1–5. Only bits 0 (pressure) and 1 (size) are defined, other bits must be zero. Linux currently echoes both negotiation fields. Name is nonblank UTF-8 consisting of letters, numbers, ASCII spaces and characters from `-_. '()`. Prefer ASCII. The name is display-only.

CHALLENGE must be 66 bytes. Check the server digest against the TLS pin and the selected values against the offer before signing. AUTH uses the QR token during enrollment and 32 zero bytes thereafter. The signature input is the following concatenation, with raw payloads excluding headers.

```text
ASCII("BPAD-AUTH-1") || 00 hex || CHALLENGE payload || token || HELLO payload
```

Use SHA256withECDSA once on this input. The signature is an ASN.1 DER SEQUENCE of positive INTEGER r and s, not a 64-byte concatenation. The server verifies against HELLO's public point. A trusted key still needs a valid fresh signature. Its token field is ignored after signature verification so approval can complete between retries.

Each TOUCH record starts with stable contact ID u8, X u16 and Y u16. Append pressure u8 if bit 0 was accepted, then size u8 if bit 1 was accepted. Pressure and size are normalized 0–255 from minimum to maximum, parsed but unused by current input backends. Record length is 5 plus the number of accepted bits. IDs may use all 256 values, must be unique within the snapshot and stable until lift. Record order is irrelevant. Count must not exceed the accepted maximum. X and Y independently span 0–65535 inclusive, origin top left, positive right and down.

Timestamp is monotonically increasing microseconds from any fixed client monotonic origin. First value may be zero. Each subsequent snapshot must increase strictly, including stationary and empty frames. This field orders snapshots and does not synchronize clocks. Each frame replaces the full active set. Missing IDs are up. Empty means normal release and can complete a tap. CANCEL aborts and closes, without a fallback tap. A lift and reuse of an ID requires an intervening snapshot without that ID.

## State machine and failure handling

1. Complete TLS, HELLO, CHALLENGE and AUTH within three seconds total. No other messages are legal during this exchange.
2. On valid proof and matching unexpired QR secret the first unknown key occupies the pending slot. Server returns PENDING and closes. Display the key ID for comparison. Reconnect with the same key and token about once a second until local approval or expiry. Only the local Unix socket can approve. Only one pending key per QR. Approval consumes the token. A trusted key skips this step.
3. Server can send ERROR instead of activating. Codes are 1 unknown key or invalid/expired enrollment, 2 controller busy, 3 inactive/locked/unavailable desktop, 4 input creation failed. Invalid signatures, malformed frames, timeouts and transport errors can close without a response. Treat any close as terminal for the stream.
4. Successful response is CONFIG followed by ACTIVE. No client input until ACTIVE. Only TOUCH, CANCEL, PING, PONG and BYE are legal from the active client. Server sends PING, PONG or BYE. Stop on BYE, including an explicit local disconnect. Do not automatically defeat a user disconnect.
5. Server sends PING every second with at most one outstanding. Echo immediately even while sending touches. Only a matching PONG resets the three-second liveness timer. Client may also ping with one outstanding. A nonempty TOUCH arms a separate 500 ms deadline refreshed only by a new snapshot. Send stationary snapshots every 100 ms. Empty TOUCH disarms this deadline. No idle touch traffic is needed.
6. Server allows up to 360 active messages per second, 16 new TCP attempts per second globally and at most 32 concurrent jobs for network admission. Overload may close the connection. It processes frames serially without a movement queue. Preserve all transitions when coalescing on Android.
7. On CANCEL, loss, watchdog, shutdown, configuration change, session suspension or revocation Linux drops the virtual device and ends the session. Never replay a queue across connections. For unexpected loss retry with fresh TLS, sequence numbers, challenge and signature. Wait until all old fingers lift before starting a new gesture.

## Fixtures

Each file in [test-vectors](test-vectors/) is a complete frame. [vectors.json](test-vectors/vectors.json) has hex encodings, device ID and exact signature input. The challenge uses bytes 00–1f for the nonce and a synthetic digest 20–3f. The token is 40–5f. Verify the signature offline. No TLS private key is provided. The main sequence negotiates both optional fields and sends contacts 7 and 9 followed by release and cancellation. The separate basic fixture uses capabilities zero. Run `python3 protocol/test-vectors/generate.py` with OpenSSL to replace the fixtures with a new disposable signing key and signature.
