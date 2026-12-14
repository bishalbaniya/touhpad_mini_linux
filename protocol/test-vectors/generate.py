"""Generate a fresh disposable authentication exchange and snapshot fixtures."""
import hashlib
import json
from pathlib import Path
import struct
import subprocess

def openssl(*args, data=b""):
    return subprocess.check_output(["openssl", *args], input=data)

def frame(kind, seq, payload):
    return struct.pack(">4sBBBBII", b"BPAD", 1, 0, kind, 0, len(payload), seq) + payload

key = openssl("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256")
pub = openssl("pkey", "-pubout", "-outform", "DER", data=key)[-65:]
hello = struct.pack(">HHHHBB", 2400, 1080, 1500, 700, 5, 3) + pub + b"Pixel"
challenge = bytes(range(64)) + bytes([5, 3])
token = bytes(range(64, 96))
message = b"BPAD-AUTH-1\0" + challenge + token + hello
import tempfile
with tempfile.NamedTemporaryFile() as f:
    f.write(key)
    f.flush()
    auth = token + openssl("dgst", "-sha256", "-sign", f.name, data=message)
frames = {
    "hello": frame(1, 0, hello),
    "challenge": frame(2, 0, challenge),
    "auth": frame(3, 1, auth),
    "config": frame(9, 1, struct.pack(">5H", 120, 100, 500, 1000, 3000)),
    "active": frame(4, 2, b"\x01"),
    "touch": frame(5, 2, struct.pack(">QB", 1000000, 2) + bytes.fromhex("07 8000 ffff 40 20 09 0000 1234 ff 00")),
    "release": frame(5, 3, struct.pack(">QB", 1008333, 0)),
    "cancel": frame(6, 4, b""),
    "basic": frame(5, 2, struct.pack(">QBBHH", 123, 1, 1, 0, 65535)),
}
root = Path(__file__).parent
for name, data in frames.items():
    (root / (name + ".bin")).write_bytes(data)
(root / "vectors.json").write_text(json.dumps(dict(device_id=hashlib.sha256(pub).hexdigest(),
    signed_message=message.hex(), frames={k:v.hex() for k,v in frames.items()}), indent=2) + "\n")
