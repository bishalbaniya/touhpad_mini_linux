# Barepad Android client development guide

Build a Kotlin client for the existing Linux server. Start with manual IP, QR enrollment and an idle connection. Once the daemon reports a controller and a round-trip time, add touch events and then discovery. This sequence isolates transport issues from gesture issues.

## First connection

1. On Linux run `./install.sh --enable`, then `~/.local/bin/barepadctl doctor`. Confirm the server is running, uinput is writable and the session is wayland or x11. Use the Wi-Fi address reachable from the phone. Loopback, Docker and VPN addresses generally won't work for a phone.
2. Join the same LAN. Run `~/.local/bin/barepad` and select **Pair new device**. The QR contains a certificate and a single-use secret. It does **not** contain an IP address. Select the discovered host or enter the Linux IP and port 47600 separately.
3. Scan the QR locally within 120 seconds. Keep its token only in memory. Display the phone's full device ID while waiting for approval. Compare the ID with the pending device on Linux and approve it. Alternatively use `barepadctl status` then `barepadctl approve DEVICE_ID`.
4. On PENDING the socket closes. After one second reconnect with a new TLS session, the same signing key, pin and token, and a fresh signature. Continue until approved or expired. Enter the touch surface only after CONFIG followed by ACTIVE. Save the verified server certificate and the Android Keystore alias, then discard the token.
5. On later launches connect automatically using the pin and same private key. Sign with 32 zero token bytes. A changed certificate requires explicit re-pairing. A server may have multiple trusted devices and one active controller.

## Connection sequence

| Client sends | Expected server response | Next step |
|---|---|---|
| TLS 1.3 to the LAN IP with peer name barepad.local | Scanned DER certificate | Verify before sending HELLO |
| HELLO type 1, sequence 0 | CHALLENGE type 2, sequence 0 | Check digest and negotiation, sign |
| AUTH type 3, sequence 1 | PENDING type 12 or ERROR type 10, sequence 1 | Close and follow the retry policy |
| AUTH on approved connection | CONFIG type 9, sequence 1 then ACTIVE type 4, sequence 2 | Check timings and selected backend |
| TOUCH type 5 or PONG type 8 | Server PING type 7 once per second | Continue independent sequence counters |
| CANCEL type 6 or BYE type 11 | Session ends | Drop all pending events and close |

The [protocol specification](../protocol/specification.md) defines every field and validation rule. The [binary fixtures](../protocol/test-vectors/) and [Rust simulator](../examples/client.rs) are the interoperability references.

## Android project boundaries

Use a setup screen for discovery, manual address, scanning and approval. Keep the connected activity landscape-only, immersive and solid `#777777`. Keep the display awake only while using the pad. A session owner should manage one socket, reader, writer, heartbeat and pending snapshots. Keep Android views and MotionEvent objects out of the network layer.

Declare `android.permission.INTERNET`. Request camera permission for an in-app camera scanner. Handle any local network access permissions applicable to the target SDK and OS. Use an offline QR decoder. Discover `_barepad._tcp.` via NsdManager in the local domain and resolve its advertised port and addresses. Preserve the scope of link-local IPv6 addresses. Prefer the last working LAN endpoint, with discovery and manual address as alternatives. Never trust the name or advertisement as an identity.

## Kotlin reference implementation

The snippets below form one Kotlin file. They use blocking I/O and belong on a worker dispatcher. Use one reader and one serialized writer. The example negotiates five contacts and no optional fields. Android-specific key creation, UI, NSD and scheduling are the caller's responsibility.

### Pinned transport

Parse exactly `BPAD1:<lowercase DER hex>:<64 lowercase token hex digits>`. Reject malformed, odd-length or oversized fields. Never log or upload the QR. The TLS context below trusts only the scanned anchor and checks the exact peer leaf. Use the fixed hostname for verification even when the connection target is an IP.

```kotlin
import java.io.DataInputStream
import java.io.DataOutputStream
import java.math.BigInteger
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.security.KeyPair
import java.security.KeyStore
import java.security.MessageDigest
import java.security.Signature
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.interfaces.ECPublicKey
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManagerFactory

fun sha256(bytes: ByteArray): ByteArray =
    MessageDigest.getInstance("SHA-256").digest(bytes)

fun decodeHex(value: String): ByteArray {
    require(value.length in 2..16384 && value.length % 2 == 0)
    require(value.all { it in '0'..'9' || it in 'a'..'f' })
    return ByteArray(value.length / 2) { i ->
        value.substring(2*i, 2*i+2).toInt(16).toByte()
    }
}

fun connectPinned(endpoint: InetSocketAddress, der: ByteArray): SSLSocket {
    val cert = CertificateFactory.getInstance("X.509")
        .generateCertificate(der.inputStream()) as X509Certificate
    require(cert.encoded.contentEquals(der))
    cert.checkValidity()
    val store = KeyStore.getInstance(KeyStore.getDefaultType()).apply {
        load(null, null)
        setCertificateEntry("barepad", cert)
    }
    val tm = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
    tm.init(store)
    val context = SSLContext.getInstance("TLS").apply { init(null, tm.trustManagers, null) }
    val tcp = Socket()
    try {
        tcp.tcpNoDelay = true
        tcp.connect(endpoint, 3000)
        val tls = context.socketFactory.createSocket(
            tcp, "barepad.local", endpoint.port, true
        ) as SSLSocket
        tls.enabledProtocols = arrayOf("TLSv1.3")
        tls.soTimeout = 3000
        tls.sslParameters = tls.sslParameters.apply { endpointIdentificationAlgorithm = "HTTPS" }
        tls.startHandshake()
        require(MessageDigest.isEqual(tls.session.peerCertificates.first().encoded, der))
        return tls
    } catch (e: Exception) {
        tcp.close()
        throw e
    }
}
```

### Frame codec

Use a new Wire for each TLS connection. Java streams use big-endian integers. Signed Int preserves all 32 sequence bits including wraparound. Each direction starts at zero and counts every frame, including PING and PONG. Validate state-specific payloads after reading the header. Discard the socket on any failure, including partial reads.

```kotlin
class Wire(socket: Socket) {
    private val input = DataInputStream(socket.getInputStream())
    private val output = DataOutputStream(socket.getOutputStream())
    private var tx = 0
    private var rx = 0

    fun send(type: Int, payload: ByteArray = byteArrayOf()) {
        require(type in 1..12 && payload.size <= 256)
        val frame = ByteBuffer.allocate(16 + payload.size)
            .putInt(0x42504144).putShort(0x0100).put(type.toByte()).put(0)
            .putInt(payload.size).putInt(tx++).put(payload).array()
        output.write(frame)
        output.flush()
    }

    fun read(): Pair<Int, ByteArray> {
        require(input.readInt() == 0x42504144 && input.readUnsignedShort() == 0x0100)
        val type = input.readUnsignedByte()
        require(type in 1..12 && input.readUnsignedByte() == 0)
        val length = input.readInt()
        require(length in 0..256 && input.readInt() == rx++)
        return type to ByteArray(length).also { input.readFully(it) }
    }
}
```

### Identity and handshake

Create a persistent EC key in AndroidKeyStore per paired server. Use PURPOSE_SIGN, ECGenParameterSpec("secp256r1") and DIGEST_SHA256. Use the certificate public key and non-exportable private key to construct a KeyPair. Prepare the key **before** TCP connect. The server allows three seconds total for TLS through AUTH.

Encode the public point as 04 followed by X and Y, each 32 bytes. Display SHA-256 of this 65-byte point as 64 lowercase hex digits. Android's encoded public key includes extra ASN.1 structure and cannot be sent directly. Keep the HELLO payload unchanged through signing. SHA256withECDSA produces the DER signature the server verifies.

```kotlin
fun point(key: KeyPair): ByteArray {
    val p = (key.public as ECPublicKey).w
    fun field(n: BigInteger): ByteArray {
        require(n.signum() >= 0 && n.bitLength() <= 256)
        return (ByteArray(32) + n.toByteArray()).takeLast(32).toByteArray()
    }
    return byteArrayOf(4) + field(p.affineX) + field(p.affineY)
}

fun hello(key: KeyPair, widthPx: Int, heightPx: Int, width10: Int, height10: Int): ByteArray {
    require(heightPx in 1..widthPx && widthPx <= 65535)
    require(height10 in 300..3000 && width10 in height10..minOf(4000, 4 * height10))
    val name = "Android Phone".toByteArray(Charsets.UTF_8)
    return ByteBuffer.allocate(75 + name.size)
        .putShort(widthPx.toShort()).putShort(heightPx.toShort())
        .putShort(width10.toShort()).putShort(height10.toShort())
        .put(5).put(0).put(point(key)).put(name).array()
}

// Return 0 for pending approval, 1 for native, 2 for mouse.
fun activate(w: Wire, key: KeyPair, der: ByteArray, token: ByteArray, hello: ByteArray): Int {
    require(token.size == 32)
    w.send(1, hello)
    val (type, challenge) = w.read()
    require(type == 2 && challenge.size == 66)
    require(MessageDigest.isEqual(challenge.copyOfRange(32, 64), sha256(der)))
    require(challenge[64].toInt() == 5 && challenge[65].toInt() == 0)
    val signer = Signature.getInstance("SHA256withECDSA")
    signer.initSign(key.private)
    signer.update("BPAD-AUTH-1\u0000".toByteArray(Charsets.US_ASCII))
    signer.update(challenge)
    signer.update(token)
    signer.update(hello)
    w.send(3, token + signer.sign())
    val (reply, data) = w.read()
    if (reply == 12 && data.isEmpty()) return 0
    if (reply == 10 && data.size == 1) error("Server error ${data[0]}")
    require(reply == 9 && data.size == 10)
    val config = ByteBuffer.wrap(data)
    require(List(5) { config.short.toInt() and 65535 } == listOf(120,100,500,1000,3000))
    val (active, backend) = w.read()
    require(active == 4 && backend.size == 1 && backend[0].toInt() in 1..2)
    return backend[0].toInt()
}
```

Physical dimensions use tenths of a millimetre. For unreliable device metrics, estimate 150 mm wide and derive height from the active pixel aspect ratio. For example, a 2400 × 1080 surface is 1500 × 675. Use a short ASCII name if replacing the sample label. Save the chosen alias and certificate only on success. Use `connectPinned(endpoint, der).use { ... }` around the whole session, including the active reader and writer. Close on cancellation to unblock a worker waiting in readFully.

### Snapshot encoder

```kotlin
data class Finger(val id: Int, val x: Int, val y: Int)

fun snapshot(micros: Long, fingers: List<Finger>): ByteArray {
    require(micros >= 0 && fingers.size <= 5)
    require(fingers.map { it.id }.distinct().size == fingers.size)
    val buf = ByteBuffer.allocate(9 + fingers.size * 5)
        .putLong(micros).put(fingers.size.toByte())
    for (f in fingers) {
        require(f.id in 0..255 && f.x in 0..65535 && f.y in 0..65535)
        buf.put(f.id.toByte()).putShort(f.x.toShort()).putShort(f.y.toShort())
    }
    return buf.array()
}
```

Send with `w.send(5, snapshot(micros, fingers))`. An empty list is a normal release. For cancellation call `w.send(6)` if writable and close. Never send a normal release as a substitute for cancellation.

## Touch loop

After CONFIG and ACTIVE, start fresh with all fingers up. Use getPointerId(index), never the pointer index as identity. Transform to the visible landscape surface before normalizing. For each axis use `round(65535 * clamp(local / (extent - 1), 0, 1))` with a positive denominator. Do not invert Y. Use elapsedRealtimeNanos divided by 1000 and at least previous timestamp + 1. Snapshot immutable values before returning from the event callback.

- DOWN, POINTER_DOWN and MOVE include every active pointer. On POINTER_UP exclude actionIndex, which is still present in MotionEvent. UP produces count zero. Preserve IDs across index changes.
- Handle CANCEL, activity pause, lost focus, orientation or surface size change, queue overflow and excess fingers by cancelling and closing. Discard unsent input. Wait for all fingers up before restarting. Never synthesize a normal UP on cancellation.
- Send down/up transitions immediately. For movement aim at 120 Hz. Coalesce only adjacent moves with identical ID sets. Use a small bounded queue. While stationary resend the full snapshot every 100 ms with a new timestamp. Send no empty snapshots while idle.
- Prioritize matching PONGs even during touch activity. If the stream fails or server heartbeats stop, discard queued snapshots, reconnect after a short jittered delay (for example 250 ms, 500 ms, then 1 s), and repeat TLS and authentication. Stop automatic retries on explicit BYE, revocation or pin mismatch. Use bounded backoff while locked or busy. Never send input before ACTIVE.
- Linux handles button and gesture recognition. Do not send key events, gesture commands or screen contents.

For interoperability testing, parse each fixture independently with its recorded sequence. Verify the supplied DER signature with SHA256withECDSA against the public point, then change one byte and require failure. ECDSA signatures may differ between runs. Compare the signed message and decoded fields, not newly generated signature bytes.

## Failure handling and acceptance checks

| Symptom | Action |
|---|---|
| NSD finds nothing | Try the Wi-Fi IP from doctor. Check LAN isolation, multicast UDP 5353 and local TCP 47600. |
| TLS identity mismatch | Stop. Verify the selected computer. Only a new explicit scan can replace the pin. |
| ERROR 1 | Unknown or revoked key, invalid or expired pairing. Request a new QR. |
| ERROR 2 | Another controller is active. Ask the owner to disconnect it or retry with backoff. |
| ERROR 3 | Unlock the local Linux desktop and check session status. |
| ERROR 4 | Check the Linux user's /dev/uinput access. |
| Disconnect during handshake | Verify the signature preimage, lengths, sequence numbers and three-second budget. |
| Disconnect around 500 ms into a hold | Resend stationary snapshots at 100 ms intervals with increasing timestamps. |
| Disconnect around three seconds | Reply to every PING type 7 with PONG type 8 containing the identical four bytes. |
| Unexpected clicks or jumps | Check pointer IDs, UP exclusion, normalization and cancellation. Test the mouse backend separately. |

Validate the basic fixture by comparing `snapshot(123, listOf(Finger(1, 0, 65535)))` to basic.bin without its first 16 bytes. The full exchange fixtures use capabilities 3. The sample implementation requests 0, so test the optional pressure and size bytes separately.

Before shipping, confirm an idle connection survives 10 seconds, a stationary hold survives two seconds, two fingers can exchange pointer indices, and a lifted finger disappears in the next snapshot. Test backgrounding during a drag, disabling Wi-Fi, reconnecting with fingers already down, locking Linux and revoking the phone. Old touches must never reappear. After revocation a fresh connection must return ERROR 1.
