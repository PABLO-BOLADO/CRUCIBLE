"""An age v1 decryptor, written for the verifier (docs/14 4.2 and 10, H-136).

age encrypts as a stream; the verifier decrypts **one stream per Parquet row
group** to memory and never writes plaintext to disk. This module implements
the primitives it needs:

| Primitive | Reference |
| --- | --- |
| X25519 | RFC 7748 |
| ChaCha20-Poly1305 (AEAD) | RFC 8439 |
| HKDF-SHA256, HMAC-SHA256 | RFC 5869, RFC 2104 |
| scrypt | RFC 7914 (`hashlib.scrypt`) |
| Bech32 (the `age1...` / `AGE-SECRET-KEY-1...` forms) | BIP-173 |

> **What the vectors of this module prove.** `tests/vectors/age.jsonl` is
> written by the **reference `age` crate** from the engine
> (`cargo run -p crucible-core --example emit_age_vectors`) and pinned in the
> repository. This module decrypts those files: the header and its X25519
> stanza, the header MAC, the STREAM payload and its chunking, and it refuses a
> tampered header, a tampered payload and a wrong identity. That is
> **interoperability with the reference implementation**, not a round trip
> against this module's own encryptor.
>
> What is still **not** covered: this module's *encryptor* (CRUCIBLE never
> writes age from Python) and its **scrypt** path, for which no reference file
> is pinned. `IMPLEMENTATION_NOTES.md` D-139 says so.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import struct

__all__ = [
    "AgeError",
    "decrypt",
    "encrypt",
    "parse_identity",
    "parse_recipient",
    "x25519",
    "x25519_base",
    "chacha20_poly1305_encrypt",
    "chacha20_poly1305_decrypt",
    "hkdf_sha256",
    "bech32_decode",
    "bech32_encode",
    "CHUNK_SIZE",
]

INTRO = b"age-encryption.org/v1\n"
MAC_PREFIX = b"---"
X25519_LABEL = b"age-encryption.org/v1/X25519"
SCRYPT_LABEL = b"age-encryption.org/v1/scrypt"
HEADER_INFO = b"header"
PAYLOAD_INFO = b"payload"
CHUNK_SIZE = 64 * 1024


class AgeError(ValueError):
    """The file is not a valid age v1 file, or it does not open with this key."""


# ---------------------------------------------------------------------------
# X25519 (RFC 7748)
# ---------------------------------------------------------------------------

_P25519 = (1 << 255) - 19
_A24 = 121665
_BASE9 = (9).to_bytes(32, "little")


def _clamp(k: bytes) -> int:
    b = bytearray(k)
    b[0] &= 248
    b[31] &= 127
    b[31] |= 64
    return int.from_bytes(b, "little")


def _decode_u(u: bytes) -> int:
    b = bytearray(u)
    b[31] &= 127
    return int.from_bytes(b, "little")


def x25519(scalar: bytes, point: bytes) -> bytes:
    """The X25519 function of RFC 7748."""
    if len(scalar) != 32 or len(point) != 32:
        raise AgeError("an X25519 scalar and point are 32 bytes")
    k = _clamp(scalar)
    x1 = _decode_u(point)
    x2, z2, x3, z3, swap = 1, 0, x1, 1, 0
    for t in range(254, -1, -1):
        kt = (k >> t) & 1
        swap ^= kt
        if swap:
            x2, x3 = x3, x2
            z2, z3 = z3, z2
        swap = kt
        a = (x2 + z2) % _P25519
        aa = a * a % _P25519
        b = (x2 - z2) % _P25519
        bb = b * b % _P25519
        e = (aa - bb) % _P25519
        c = (x3 + z3) % _P25519
        d = (x3 - z3) % _P25519
        da = d * a % _P25519
        cb = c * b % _P25519
        x3 = pow(da + cb, 2, _P25519)
        z3 = x1 * pow(da - cb, 2, _P25519) % _P25519
        x2 = aa * bb % _P25519
        z2 = e * (aa + _A24 * e) % _P25519
    if swap:
        x2, x3 = x3, x2
        z2, z3 = z3, z2
    return (x2 * pow(z2, _P25519 - 2, _P25519) % _P25519).to_bytes(32, "little")


def x25519_base(scalar: bytes) -> bytes:
    return x25519(scalar, _BASE9)


# ---------------------------------------------------------------------------
# ChaCha20-Poly1305 (RFC 8439)
# ---------------------------------------------------------------------------

_MASK32 = 0xFFFFFFFF
_CONSTANTS = (0x61707865, 0x3320646E, 0x79622D32, 0x6B206574)


def _rotl(value: int, count: int) -> int:
    return ((value << count) & _MASK32) | (value >> (32 - count))


def _quarter_round(s, a, b, c, d) -> None:
    s[a] = (s[a] + s[b]) & _MASK32
    s[d] = _rotl(s[d] ^ s[a], 16)
    s[c] = (s[c] + s[d]) & _MASK32
    s[b] = _rotl(s[b] ^ s[c], 12)
    s[a] = (s[a] + s[b]) & _MASK32
    s[d] = _rotl(s[d] ^ s[a], 8)
    s[c] = (s[c] + s[d]) & _MASK32
    s[b] = _rotl(s[b] ^ s[c], 7)


def _chacha20_block(key_words, counter: int, nonce_words):
    state = list(_CONSTANTS) + list(key_words) + [counter & _MASK32] + list(nonce_words)
    working = list(state)
    for _ in range(10):
        _quarter_round(working, 0, 4, 8, 12)
        _quarter_round(working, 1, 5, 9, 13)
        _quarter_round(working, 2, 6, 10, 14)
        _quarter_round(working, 3, 7, 11, 15)
        _quarter_round(working, 0, 5, 10, 15)
        _quarter_round(working, 1, 6, 11, 12)
        _quarter_round(working, 2, 7, 8, 13)
        _quarter_round(working, 3, 4, 9, 14)
    return [(working[i] + state[i]) & _MASK32 for i in range(16)]


def _chacha20_xor(key: bytes, counter: int, nonce: bytes, data: bytes) -> bytes:
    key_words = struct.unpack("<8I", key)
    nonce_words = struct.unpack("<3I", nonce)
    out = bytearray()
    for offset in range(0, len(data), 64):
        block = _chacha20_block(key_words, counter + offset // 64, nonce_words)
        stream = struct.pack("<16I", *block)
        chunk = data[offset : offset + 64]
        out.extend(bytes(a ^ b for a, b in zip(chunk, stream)))
    return bytes(out)


_P1305 = (1 << 130) - 5


def _poly1305(message: bytes, key: bytes) -> bytes:
    r = int.from_bytes(key[:16], "little") & 0x0FFFFFFC0FFFFFFC0FFFFFFC0FFFFFFF
    s = int.from_bytes(key[16:32], "little")
    accumulator = 0
    for offset in range(0, len(message), 16):
        block = message[offset : offset + 16]
        number = int.from_bytes(block + b"\x01", "little")
        accumulator = ((accumulator + number) * r) % _P1305
    accumulator = (accumulator + s) & ((1 << 128) - 1)
    return accumulator.to_bytes(16, "little")


def _pad16(data: bytes) -> bytes:
    return b"\x00" * (-len(data) % 16)


def _aead_tag(key: bytes, nonce: bytes, aad: bytes, ciphertext: bytes) -> bytes:
    otk = _chacha20_block(struct.unpack("<8I", key), 0, struct.unpack("<3I", nonce))
    poly_key = struct.pack("<8I", *otk[:8])
    mac_data = (
        aad
        + _pad16(aad)
        + ciphertext
        + _pad16(ciphertext)
        + struct.pack("<Q", len(aad))
        + struct.pack("<Q", len(ciphertext))
    )
    return _poly1305(mac_data, poly_key)


def chacha20_poly1305_encrypt(key: bytes, nonce: bytes, plaintext: bytes, aad: bytes = b"") -> bytes:
    """`AEAD_CHACHA20_POLY1305` of RFC 8439: ciphertext followed by the tag."""
    if len(key) != 32 or len(nonce) != 12:
        raise AgeError("the AEAD key is 32 bytes and the nonce is 12")
    ciphertext = _chacha20_xor(key, 1, nonce, plaintext)
    return ciphertext + _aead_tag(key, nonce, aad, ciphertext)


def chacha20_poly1305_decrypt(key: bytes, nonce: bytes, data: bytes, aad: bytes = b"") -> bytes:
    if len(key) != 32 or len(nonce) != 12:
        raise AgeError("the AEAD key is 32 bytes and the nonce is 12")
    if len(data) < 16:
        raise AgeError("the ciphertext is shorter than its tag")
    ciphertext, tag = data[:-16], data[-16:]
    if not hmac.compare_digest(_aead_tag(key, nonce, aad, ciphertext), tag):
        raise AgeError("the AEAD tag does not verify")
    return _chacha20_xor(key, 1, nonce, ciphertext)


# ---------------------------------------------------------------------------
# HKDF-SHA256 (RFC 5869) and Bech32 (BIP-173)
# ---------------------------------------------------------------------------


def hkdf_sha256(ikm: bytes, salt: bytes | None, info: bytes, length: int = 32) -> bytes:
    if salt is None:
        salt = b"\x00" * 32
    prk = hmac.new(salt, ikm, hashlib.sha256).digest()
    okm = b""
    block = b""
    counter = 1
    while len(okm) < length:
        block = hmac.new(prk, block + info + bytes((counter,)), hashlib.sha256).digest()
        okm += block
        counter += 1
    return okm[:length]


_BECH32_CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"


def _bech32_polymod(values):
    generator = (0x3B6A57B2, 0x26508E6D, 0x1EA119FA, 0x3D4233DD, 0x2A1462B3)
    checksum = 1
    for value in values:
        top = checksum >> 25
        checksum = ((checksum & 0x1FFFFFF) << 5) ^ value
        for index in range(5):
            if (top >> index) & 1:
                checksum ^= generator[index]
    return checksum


def _bech32_hrp_expand(hrp: str):
    return [ord(ch) >> 5 for ch in hrp] + [0] + [ord(ch) & 31 for ch in hrp]


def _convert_bits(data, from_bits: int, to_bits: int, pad: bool):
    accumulator = 0
    bits = 0
    out = []
    max_value = (1 << to_bits) - 1
    for value in data:
        if value < 0 or (value >> from_bits):
            return None
        accumulator = (accumulator << from_bits) | value
        bits += from_bits
        while bits >= to_bits:
            bits -= to_bits
            out.append((accumulator >> bits) & max_value)
    if pad:
        if bits:
            out.append((accumulator << (to_bits - bits)) & max_value)
    elif bits >= from_bits or ((accumulator << (to_bits - bits)) & max_value):
        return None
    return out


def bech32_encode(hrp: str, data: bytes) -> str:
    # Bech32 computes the checksum over the **lower-case** human-readable
    # part, so an identity is encoded lower case and upper-cased by the
    # caller (age writes `AGE-SECRET-KEY-1...`).
    hrp = hrp.lower()
    values = _convert_bits(list(data), 8, 5, True)
    checksum_input = _bech32_hrp_expand(hrp) + values
    polymod = _bech32_polymod(checksum_input + [0, 0, 0, 0, 0, 0]) ^ 1
    checksum = [(polymod >> 5 * (5 - index)) & 31 for index in range(6)]
    return hrp + "1" + "".join(_BECH32_CHARSET[v] for v in values + checksum)


def bech32_decode(text: str):
    """`(hrp, payload)` of a Bech32 string, or `None` when it does not verify."""
    if any(ord(ch) < 33 or ord(ch) > 126 for ch in text):
        return None
    lowered = text.lower()
    if text != lowered and text != text.upper():
        return None
    position = lowered.rfind("1")
    if position < 1 or position + 7 > len(lowered):
        return None
    hrp = lowered[:position]
    data = []
    for ch in lowered[position + 1 :]:
        index = _BECH32_CHARSET.find(ch)
        if index < 0:
            return None
        data.append(index)
    if _bech32_polymod(_bech32_hrp_expand(hrp) + data) != 1:
        return None
    payload = _convert_bits(data[:-6], 5, 8, False)
    if payload is None:
        return None
    return hrp, bytes(payload)


# ---------------------------------------------------------------------------
# The age v1 format
# ---------------------------------------------------------------------------


def parse_identity(text: str) -> bytes:
    """The 32 secret bytes of an `AGE-SECRET-KEY-1...` identity."""
    decoded = bech32_decode(text.strip())
    # Bech32 lowercases the human-readable part; age writes it in upper case.
    if decoded is None or decoded[0].upper() != "AGE-SECRET-KEY-":
        raise AgeError("an age identity is AGE-SECRET-KEY-1...")
    if len(decoded[1]) != 32:
        raise AgeError("an age identity carries 32 bytes")
    return decoded[1]


def parse_recipient(text: str) -> bytes:
    """The 32 public bytes of an `age1...` recipient."""
    decoded = bech32_decode(text.strip())
    if decoded is None or decoded[0] != "age":
        raise AgeError("an age recipient is age1...")
    if len(decoded[1]) != 32:
        raise AgeError("an age recipient carries 32 bytes")
    return decoded[1]


def _scrypt_maxmem(work_factor: int) -> int:
    """The memory scrypt needs for `N = 2^work_factor`, plus a margin. A fixed
    constant overflows a C `long` on Windows."""
    return 128 * (1 << work_factor) * 8 + (1 << 24)


def _b64(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii").rstrip("=")


def _unb64(text: str) -> bytes:
    try:
        return base64.b64decode(text + "=" * (-len(text) % 4))
    except Exception as err:  # noqa: BLE001 - a malformed file is refused, not raised
        raise AgeError("the file holds a base64 field that does not decode") from err


def _wrap_body(data: bytes) -> bytes:
    encoded = _b64(data)
    lines = [encoded[i : i + 64] for i in range(0, len(encoded), 64)]
    if not lines or len(lines[-1]) == 64:
        lines.append("")
    return ("\n".join(lines) + "\n").encode("ascii")


def _stanza(kind: str, args, body: bytes) -> bytes:
    head = "-> " + " ".join([kind] + list(args)) + "\n"
    return head.encode("ascii") + _wrap_body(body)


def _parse_header(data: bytes):
    """The stanzas, the MAC line and where the payload starts."""
    try:
        return _parse_header_inner(data)
    except AgeError:
        raise
    except (IndexError, ValueError, UnicodeDecodeError) as err:
        raise AgeError("the header is malformed") from err


def _parse_header_inner(data: bytes):
    if not data.startswith(INTRO):
        raise AgeError("the file does not start with the age v1 intro")
    position = len(INTRO)
    stanzas = []
    while True:
        if data[position : position + 3] == b"---":
            break
        end = data.index(b"\n", position)
        line = data[position:end].decode("ascii")
        if not line.startswith("-> "):
            raise AgeError("a header line is neither a stanza nor the MAC line")
        parts = line[3:].split(" ")
        kind, args = parts[0], parts[1:]
        position = end + 1
        body_lines = []
        while True:
            end = data.index(b"\n", position)
            body_lines.append(data[position:end].decode("ascii"))
            position = end + 1
            if len(body_lines[-1]) < 64:
                break
        stanzas.append((kind, args, _unb64("".join(body_lines))))
    end = data.index(b"\n", position)
    mac_line = data[position:end].decode("ascii")
    if not mac_line.startswith("--- "):
        raise AgeError("the MAC line is not `--- <mac>`")
    mac = _unb64(mac_line[4:])
    header_without_mac = data[: position + 3]  # up to and including `---`
    return stanzas, mac, header_without_mac, end + 1


def _unwrap_file_key(stanzas, identity_secret: bytes, passphrase: bytes | None):
    recipient_public = x25519_base(identity_secret) if identity_secret is not None else None
    for kind, args, body in stanzas:
        if kind == "X25519" and identity_secret is not None:
            if len(args) != 1:
                continue
            ephemeral = _unb64(args[0])
            # The file key is 128 bits, so the wrapped body is 16 + 16 bytes.
            if len(ephemeral) != 32 or len(body) != 16 + 16:
                continue
            shared = x25519(identity_secret, ephemeral)
            salt = ephemeral + recipient_public
            wrapping_key = hkdf_sha256(shared, salt, X25519_LABEL, 32)
            try:
                return chacha20_poly1305_decrypt(wrapping_key, b"\x00" * 12, body)
            except AgeError:
                continue
        if kind == "scrypt" and passphrase is not None:
            if len(args) != 2:
                continue
            salt = _unb64(args[0])
            work_factor = int(args[1])
            key = hashlib.scrypt(
                passphrase,
                salt=SCRYPT_LABEL + salt,
                n=1 << work_factor,
                r=8,
                p=1,
                dklen=32,
                maxmem=_scrypt_maxmem(work_factor),
            )
            try:
                return chacha20_poly1305_decrypt(key, b"\x00" * 12, body)
            except AgeError:
                continue
    raise AgeError("no stanza of this file opens with the key given")


def decrypt(data: bytes, identity_secret: bytes | None = None, passphrase: bytes | None = None) -> bytes:
    """Decrypts a whole age v1 file to memory (docs/14 4.2)."""
    stanzas, mac, header_without_mac, payload_start = _parse_header(data)
    file_key = _unwrap_file_key(stanzas, identity_secret, passphrase)
    mac_key = hkdf_sha256(file_key, None, HEADER_INFO, 32)
    if not hmac.compare_digest(hmac.new(mac_key, header_without_mac, hashlib.sha256).digest(), mac):
        raise AgeError("the header MAC does not verify")
    payload = data[payload_start:]
    if len(payload) < 16:
        raise AgeError("the payload is shorter than its nonce")
    nonce = payload[:16]
    body = payload[16:]
    payload_key = hkdf_sha256(file_key, nonce, PAYLOAD_INFO, 32)
    out = bytearray()
    counter = 0
    step = CHUNK_SIZE + 16
    while True:
        chunk = body[:step]
        body = body[step:]
        last = 1 if not body else 0
        chunk_nonce = counter.to_bytes(11, "big") + bytes((last,))
        try:
            out.extend(chacha20_poly1305_decrypt(payload_key, chunk_nonce, chunk))
        except AgeError:
            raise AgeError("the payload chunk %d does not verify" % counter) from None
        counter += 1
        if last:
            break
    return bytes(out)


def encrypt(
    plaintext: bytes,
    recipient_public: bytes | None = None,
    passphrase: bytes | None = None,
    ephemeral_secret: bytes | None = None,
    nonce: bytes | None = None,
    file_key: bytes | None = None,
) -> bytes:
    """Writes an age v1 file; the vectors of this module are generated with it."""
    import os

    if file_key is None:
        file_key = os.urandom(16)
    if nonce is None:
        nonce = os.urandom(16)
    if ephemeral_secret is None:
        ephemeral_secret = os.urandom(32)
    header = bytearray(INTRO)
    if recipient_public is not None:
        ephemeral_public = x25519_base(ephemeral_secret)
        shared = x25519(ephemeral_secret, recipient_public)
        wrapping_key = hkdf_sha256(shared, ephemeral_public + recipient_public, X25519_LABEL, 32)
        body = chacha20_poly1305_encrypt(wrapping_key, b"\x00" * 12, file_key)
        header += _stanza("X25519", [_b64(ephemeral_public)], body)
    if passphrase is not None:
        salt = os.urandom(16)
        work_factor = 10
        key = hashlib.scrypt(
            passphrase,
            salt=SCRYPT_LABEL + salt,
            n=1 << work_factor,
            r=8,
            p=1,
            dklen=32,
            maxmem=_scrypt_maxmem(work_factor),
        )
        body = chacha20_poly1305_encrypt(key, b"\x00" * 12, file_key)
        header += _stanza("scrypt", [_b64(salt), str(work_factor)], body)
    header += MAC_PREFIX
    mac_key = hkdf_sha256(file_key, None, HEADER_INFO, 32)
    mac = hmac.new(mac_key, bytes(header), hashlib.sha256).digest()
    header += b" " + _b64(mac).encode("ascii") + b"\n"

    payload_key = hkdf_sha256(file_key, nonce, PAYLOAD_INFO, 32)
    out = bytearray(nonce)
    chunks = [plaintext[i : i + CHUNK_SIZE] for i in range(0, len(plaintext), CHUNK_SIZE)]
    if not chunks:
        chunks = [b""]
    for index, chunk in enumerate(chunks):
        last = 1 if index == len(chunks) - 1 else 0
        chunk_nonce = index.to_bytes(11, "big") + bytes((last,))
        out.extend(chacha20_poly1305_encrypt(payload_key, chunk_nonce, chunk))
    return bytes(header) + bytes(out)
