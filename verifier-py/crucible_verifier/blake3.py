"""BLAKE3, implemented from the specification (docs/02 A.6, docs/20 section 0).

The verifier must not share the engine's implementation: this module is a
second, independent one, written against the BLAKE3 specification and checked
against `tests/vectors/merkle.jsonl`, `digest.jsonl` and `keymap.jsonl`.

Only what the verifier needs is implemented: `hash`, `keyed_hash` and
`derive_key`, each with a 32-byte output. No XOF beyond 32 bytes, no
multi-threaded tree.
"""

from __future__ import annotations

import struct

__all__ = ["hash", "keyed_hash", "derive_key", "Hasher", "OUT_LEN", "KEY_LEN"]

OUT_LEN = 32
_WORDS = struct.Struct("<16I")
KEY_LEN = 32
BLOCK_LEN = 64
CHUNK_LEN = 1024

CHUNK_START = 1 << 0
CHUNK_END = 1 << 1
PARENT = 1 << 2
ROOT = 1 << 3
KEYED_HASH = 1 << 4
DERIVE_KEY_CONTEXT = 1 << 5
DERIVE_KEY_MATERIAL = 1 << 6

_MASK = 0xFFFFFFFF

# The SHA-256 initialisation vector, as BLAKE3 specifies.
_IV = (
    0x6A09E667,
    0xBB67AE85,
    0x3C6EF372,
    0xA54FF53A,
    0x510E527F,
    0x9B05688C,
    0x1F83D9AB,
    0x5BE0CD19,
)

_MSG_PERMUTATION = (2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8)

# One round: the eight G calls, each with its two message words.
_ROUND = (
    (0, 4, 8, 12, 0, 1),
    (1, 5, 9, 13, 2, 3),
    (2, 6, 10, 14, 4, 5),
    (3, 7, 11, 15, 6, 7),
    (0, 5, 10, 15, 8, 9),
    (1, 6, 11, 12, 10, 11),
    (2, 7, 8, 13, 12, 13),
    (3, 4, 9, 14, 14, 15),
)


def _compress_spec(cv, block, counter, block_len, flags):
    """The BLAKE3 compression function, as the specification writes it; returns
    the 16 state words. `_compress` is the same function unrolled."""
    s = [
        cv[0],
        cv[1],
        cv[2],
        cv[3],
        cv[4],
        cv[5],
        cv[6],
        cv[7],
        _IV[0],
        _IV[1],
        _IV[2],
        _IV[3],
        counter & _MASK,
        (counter >> 32) & _MASK,
        block_len & _MASK,
        flags & _MASK,
    ]
    m = list(block)
    for round_index in range(7):
        for a, b, c, d, mx, my in _ROUND:
            s[a] = (s[a] + s[b] + m[mx]) & _MASK
            s[d] ^= s[a]
            s[d] = ((s[d] >> 16) | (s[d] << 16)) & _MASK
            s[c] = (s[c] + s[d]) & _MASK
            s[b] ^= s[c]
            s[b] = ((s[b] >> 12) | (s[b] << 20)) & _MASK
            s[a] = (s[a] + s[b] + m[my]) & _MASK
            s[d] ^= s[a]
            s[d] = ((s[d] >> 8) | (s[d] << 24)) & _MASK
            s[c] = (s[c] + s[d]) & _MASK
            s[b] ^= s[c]
            s[b] = ((s[b] >> 7) | (s[b] << 25)) & _MASK
        if round_index < 6:
            m = [m[i] for i in _MSG_PERMUTATION]
    for i in range(8):
        s[i] ^= s[i + 8]
        s[i + 8] ^= cv[i]
    return s


def _unrolled_source() -> str:
    """The text of `_compress_spec` with its loops unrolled and its state in
    local names: the same additions, rotations and exclusive ors, in the same
    order, without list accesses. `_ROUND` and `_MSG_PERMUTATION` stay the only
    place where the function is described."""
    lines = [
        "def _compress(cv, block, counter, block_len, flags):",
        "    s0, s1, s2, s3, s4, s5, s6, s7 = cv",
        "    %s = block" % ", ".join("m%d" % i for i in range(16)),
        "    s8, s9, s10, s11 = %d, %d, %d, %d" % _IV[:4],
        "    s12 = counter & 0xFFFFFFFF",
        "    s13 = (counter >> 32) & 0xFFFFFFFF",
        "    s14 = block_len",
        "    s15 = flags",
    ]
    order = list(range(16))
    for _ in range(7):
        for a, b, c, d, x, y in _ROUND:
            for word, right_d, right_b in ((order[x], 16, 12), (order[y], 8, 7)):
                lines += [
                    "    s%d = (s%d + s%d + m%d) & 0xFFFFFFFF" % (a, a, b, word),
                    "    s%d ^= s%d" % (d, a),
                    "    s%d = (s%d >> %d) | ((s%d << %d) & 0xFFFFFFFF)"
                    % (d, d, right_d, d, 32 - right_d),
                    "    s%d = (s%d + s%d) & 0xFFFFFFFF" % (c, c, d),
                    "    s%d ^= s%d" % (b, c),
                    "    s%d = (s%d >> %d) | ((s%d << %d) & 0xFFFFFFFF)"
                    % (b, b, right_b, b, 32 - right_b),
                ]
        order = [order[i] for i in _MSG_PERMUTATION]
    low = ", ".join("s%d ^ s%d" % (i, i + 8) for i in range(8))
    high = ", ".join("s%d ^ cv[%d]" % (i + 8, i) for i in range(8))
    lines.append("    return [%s, %s]" % (low, high))
    return "\n".join(lines)


_NAMESPACE: dict = {}
exec(_unrolled_source(), _NAMESPACE)  # noqa: S102 - the text above, no input
_compress = _NAMESPACE["_compress"]


def _words_from_bytes(block):
    """A 64-byte block as 16 little-endian words (zero padded)."""
    return struct.unpack("<16I", block + b"\x00" * (BLOCK_LEN - len(block)))


def _words_to_bytes(words):
    return struct.pack("<16I", *words)


class _Output:
    """One node of the tree, before it is known whether it is the root."""

    __slots__ = ("input_cv", "block", "counter", "block_len", "flags")

    def __init__(self, input_cv, block, counter, block_len, flags):
        self.input_cv = input_cv
        self.block = block
        self.counter = counter
        self.block_len = block_len
        self.flags = flags

    def chaining_value(self):
        return _compress(
            self.input_cv, self.block, self.counter, self.block_len, self.flags
        )[:8]

    def root_bytes(self):
        words = _compress(
            self.input_cv,
            self.block,
            0,
            self.block_len,
            self.flags | ROOT,
        )
        return _words_to_bytes(words)[:OUT_LEN]


def _parent_output(left_cv, right_cv, key_words, flags):
    return _Output(key_words, tuple(left_cv) + tuple(right_cv), 0, BLOCK_LEN, PARENT | flags)


class _ChunkState:
    __slots__ = ("cv", "counter", "block", "block_len", "blocks_compressed", "flags")

    def __init__(self, key_words, counter, flags):
        self.cv = key_words
        self.counter = counter
        self.block = bytearray(BLOCK_LEN)
        self.block_len = 0
        self.blocks_compressed = 0
        self.flags = flags

    def __len__(self):
        return BLOCK_LEN * self.blocks_compressed + self.block_len

    def start_flag(self):
        return CHUNK_START if self.blocks_compressed == 0 else 0

    def update(self, data):
        view = memoryview(data)
        while view:
            if self.block_len == BLOCK_LEN:
                self.cv = _compress(
                    self.cv,
                    _words_from_bytes(bytes(self.block)),
                    self.counter,
                    BLOCK_LEN,
                    self.flags | self.start_flag(),
                )[:8]
                self.blocks_compressed += 1
                self.block = bytearray(BLOCK_LEN)
                self.block_len = 0
            take = min(BLOCK_LEN - self.block_len, len(view))
            self.block[self.block_len : self.block_len + take] = view[:take]
            self.block_len += take
            view = view[take:]

    def output(self):
        return _Output(
            self.cv,
            _words_from_bytes(bytes(self.block)),
            self.counter,
            self.block_len,
            self.flags | self.start_flag() | CHUNK_END,
        )


class Hasher:
    """The streaming BLAKE3 hasher of the specification."""

    __slots__ = ("chunk", "key_words", "cv_stack", "flags")

    def __init__(self, key_words=_IV, flags=0):
        self.key_words = key_words
        self.flags = flags
        self.chunk = _ChunkState(key_words, 0, flags)
        self.cv_stack = []

    @classmethod
    def new(cls):
        return cls(_IV, 0)

    @classmethod
    def new_keyed(cls, key):
        if len(key) != KEY_LEN:
            raise ValueError("a BLAKE3 key is 32 bytes")
        return cls(struct.unpack("<8I", key), KEYED_HASH)

    @classmethod
    def new_derive_key(cls, context):
        context_hasher = cls(_IV, DERIVE_KEY_CONTEXT)
        context_hasher.update(context.encode("utf-8"))
        context_key = context_hasher.finalize()
        return cls(struct.unpack("<8I", context_key), DERIVE_KEY_MATERIAL)

    def update(self, data):
        view = memoryview(data)
        while view:
            if len(self.chunk) == CHUNK_LEN:
                chunk_cv = self.chunk.output().chaining_value()
                total_chunks = self.chunk.counter + 1
                self._add_chunk_cv(chunk_cv, total_chunks)
                self.chunk = _ChunkState(self.key_words, total_chunks, self.flags)
            take = min(CHUNK_LEN - len(self.chunk), len(view))
            self.chunk.update(view[:take])
            view = view[take:]
        return self

    def _add_chunk_cv(self, new_cv, total_chunks):
        while total_chunks & 1 == 0:
            left = self.cv_stack.pop()
            new_cv = _parent_output(left, new_cv, self.key_words, self.flags).chaining_value()
            total_chunks >>= 1
        self.cv_stack.append(new_cv)

    def finalize(self):
        output = self.chunk.output()
        while self.cv_stack:
            right_cv = output.chaining_value()
            left_cv = self.cv_stack.pop()
            output = _parent_output(left_cv, right_cv, self.key_words, self.flags)
        return output.root_bytes()


def hash(data):
    """Plain BLAKE3 of `data`."""
    size = len(data)
    if size <= CHUNK_LEN:
        # One chunk: its blocks in a row, and the last one is the root.
        cv = _IV
        start = CHUNK_START
        position = 0
        while size - position > BLOCK_LEN:
            cv = _compress(cv, _WORDS.unpack_from(data, position), 0, BLOCK_LEN, start)[:8]
            start = 0
            position += BLOCK_LEN
        last = bytes(data[position:])
        words = _words_from_bytes(last)
        state = _compress(cv, words, 0, len(last), start | CHUNK_END | ROOT)
        return _words_to_bytes(state)[:OUT_LEN]
    return Hasher.new().update(data).finalize()


def keyed_hash(key, data):
    """BLAKE3 keyed hash (docs/02 A.6)."""
    return Hasher.new_keyed(key).update(data).finalize()


def derive_key(context, key_material):
    """BLAKE3 key derivation with a context string (docs/02 A.7.1)."""
    return Hasher.new_derive_key(context).update(key_material).finalize()
