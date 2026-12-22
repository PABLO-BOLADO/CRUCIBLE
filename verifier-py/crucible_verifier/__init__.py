"""`verifier-py`: the independent verifier of CRUCIBLE.

It re-implements, from the specification and against the pinned vectors, what
the engine defines: the canonical cell encoding and its digests (docs/02), the
Merkle tree (docs/20 1.2.1), the three operations of Phase 5 (docs/21) and the
B <-> A lineage closure (docs/04 4.9). It shares no code with the engine.

Phase 5 delivered `identity`, `cast` and `parse_date`; Phase 6 added the other
fourteen operations of docs/21, the Parquet reader and the age decryptor. The
source-type tables are still to come.
"""

__all__ = ["blake3", "hashes", "canonical", "jcs", "merkle", "ops", "lineage", "vectors"]

VERSION = "0.1.0"
