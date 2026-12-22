"""vaultsim: CRUCIBLE's local test double of the Vault EDC target (docs/25 §2.9).

It simulates only behaviour stated in the public documentation (docs/23 §1.1) and never claims
to reproduce the vendor's loader. It owns the ``vault.db`` schema (docs/25 §2.8), which the
V_vault generator also uses.
"""

__version__ = "1.0.0"
