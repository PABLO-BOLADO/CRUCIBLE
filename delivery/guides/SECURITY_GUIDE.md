# Security guide

Written from the implemented system. It says what protects the data today and, with the same weight,
what does not.

## 1. What is enforced

| Control | How | Evidence |
| --- | --- | --- |
| No network | No crate of the engine opens a socket. The dependency policy bans `openssl-sys`, `native-tls`, `reqwest`, `hyper` and `tokio`, allows only crates.io sources, and is checked by `cargo xtask ci` | `deny.toml`, `crates/xtask/src/main.rs` |
| Local pipe only | `\\.\pipe\crucible` rejects remote clients. Its access list holds the accounts of the roles file, the host's account and the local administrators, and nobody else | `crates/crucible-engine/src/pipe.rs` |
| The caller is who Windows says | The host impersonates the pipe client, reads its token and reverts. The actor never travels in a message | `pipe.rs` |
| The client checks the server | Before sending anything the command line checks that the process behind the pipe is the `crucible-engine.exe` next to it | `pipe.rs`, `crates/crucible-cli/src/main.rs` |
| Role check on every method | Each method names its capability; an account without it gets `CAPABILITY_DENIED` | `crates/crucible-engine/src/host.rs`, `auth.rs` |
| Segregation at the close | The close act needs two signatures over the same act hash, one by a Supervisor and one by a Release, by two different identities. The same account signing both is refused (`SAME_ACTOR_BOTH_APPROVALS`); only the test-harness flag `[runtime.security].allow_single_identity_close_for_tests` (default `false`) allows it, and the event then declares `single_identity_test_mode` and the reason | `crates/crucible-engine/src/host.rs` (`project.close`, `sign_the_act_again`), `crates/crucible-core/src/config.rs` |
| Hashed approvals and signed documents | A design change applies only after a recorded `DESIGN_CHANGE_APPROVED` event over the BLAKE3 of the change file (`design_change.approve`), never on the review fields the file carries; an external sign-off is attached from its path (`signoff.attach` with `document_path`), which the host hashes with BLAKE3, refuses when a declared hash differs and archives a copy; sign-off 1 requires `EVIDENCE_ACKNOWLEDGED` for every date column and required item | `crates/crucible-engine/src/host.rs` (`design_change_approve`, `design_change_apply`, `signoff_attach`, `gate_signoff1`) |
| Data at rest (W6) | Extract snapshot/profile, GATE 1 tmp runs/spills, sealed B and signed decisions are encrypted with age to a per-project data key wrapped with DPAPI; `key.rotate` replaces the key and re-encrypts every project `.age` file; Auditor 2 decrypts a temporary snapshot view under `tmp\` and the decisions from `CRUCIBLE_DATA_KEY` | `crates/crucible-pipeline/src/atrest.rs`, `crates/crucible-engine/src/keys.rs`, `host.rs`, `ops.rs`, `auditor2.rs` |
| No value in a log, an error or a panic | Cell values have no `Display` and no `Serialize`; a panic logs its location and the digest of its message. Canary values are pushed through every path by tests, and a lint forbids displaying a value | `crates/crucible-core/src/log.rs`, `tests/test_42_phi_in_logs.rs`, `crates/crucible-engine/tests/test_59_phi_canaries.rs` |
| No value in the interface | The interface shows counts, identifiers, states and digests. The one evidence document that holds typed values reaches it with them withheld | `crates/crucible-engine/src/evidence.rs` |
| Tamper-evident audit trail | Each event carries the hash of the one before. `audit verify` recomputes every chain and every sealed artefact, and writes a signed result. A torn tail is set aside and recorded | `crates/crucible-ledger/src/chain.rs`, `crates/crucible-engine/src/audit.rs` |
| Signed artefacts | The extract manifest, the precondition results, the verification results, the report and the close act are signed with the installation's Ed25519 key | `crates/crucible-ledger/src/sign.rs` |
| Keys at rest | The signing key, each project digest key, each project's age data key (`keys\<project>.data`), the idempotency keys and the archive identity are wrapped with the DPAPI of the account that runs the host | `crates/crucible-engine/src/keys.rs` |
| The legacy trail archive | Queries, signatures and the join index are written as `.age` files, encrypted to the installation's archive identity | `crates/crucible-engine/src/archive.rs` |
| Interface content policy | The window loads only its own files: no inline script or style, no remote content | `ui/crucible-ui/tauri.conf.json` |
| Disk encryption check (GATE 0 #2) | `manage-bde -status <volume>` decides when it reports a state. If it refuses for lack of privileges, the probe falls back to the read-only shell property `System.Volume.BitLockerProtection` read through PowerShell's `Shell.Application` COM object with no elevation. Only the raw value `1` counts as encrypted; any other value or error is `UNAVAILABLE`, never `ENCRYPTED`. The precondition manifest records which probe answered (`probe=…`) and the raw value it returned | `crates/crucible-engine/src/platform.rs` (`bitlocker`, `bitlocker_from_shell_property`, `decide_bitlocker`), `crates/crucible-engine/src/preflight.rs` |

## 2. What is not protected

| Gap | Consequence |
| --- | --- |
| **The load-package CSVs and the `vaultsim` readback extracts are plaintext.** W6 encrypts the extract snapshot/profile, GATE 1 tmp runs/spills, sealed B and signed decisions, but the package CSVs read by `vaultsim` and the readback extracts it writes stay clear on disk; the extract manifest (`unencrypted: false`) and file hashes/lengths are plaintext metadata | On a real study those package and readback files rest on the volume's BitLocker alone until L1 (package passed over loopback/stdin or encrypted). With the synthetic data of this delivery nothing is exposed |
| The SQL materialisation of B needs SQLCipher, which is off by default and has not been run | Without it the engine refuses to write a plain database; B cannot be materialised in SQLite in the default build |
| Every event carries the signature of the **installation**, not of the person who acted | `audit verify` refuses a chain with an event that is unsigned or signed with another key. It does not stop someone who can use the installation's key, that is, the Windows account that runs the host |
| The signing key is the **installation's**, protected by one Windows account. There is no per-user key, no TPM, no escrow and no rotation of the installation signing key; project data keys rotate with `key.rotate` | A signature proves the act was recorded by this installation under that account, not that the person re-authenticated |
| The release is signed with a self-signed **test** certificate, and the engine's Authenticode chain verification is not implemented | GATE 0 reports `dev_unsigned`; the precondition on signatures passes only with `allow_dev_unsigned = true` |
| The firewall, listening-socket and clock checks are deferred | They are reported as `DEFERRED`. The no-network property rests on the dependency policy, not on a firewall rule |
| Backup, restore, key rotation, log rotation and purge exist (W6/W7) with limits | The backup archive adds no encryption of its own (plaintext files stay plaintext inside it), and `backup.restore` restores only into a new folder, not over a live data root. See `guides/OPERATOR_GUIDE.md` §9 and `crates/crucible-engine/src/ops.rs` |
| `require_bitlocker`, `require_firewall_block` and `disallow_synced_data_root` cannot be turned off | A configuration that sets one of them to `false` is refused. The firewall check itself is still reported as `DEFERRED` |
| The same Windows account cannot sign both approvals of the close act unless the test-only `[runtime.security].allow_single_identity_close_for_tests` is set | The second signature is refused with `SAME_ACTOR_BOTH_APPROVALS`; in the test mode the close event declares it |
| Two close criteria are narrower than the design: the loss register is signed at the close instead of at sign-off 2, and the A → B → V closure is computed by the engine only | Every criterion of docs/22 §6.2 is checked before the first signature; a fact no run recorded counts as missing |

## 3. Administration

- Roles are granted by editing `<data_root>\config\roles.toml`. The host reads it at start; there is no
  method to change roles.
- Run the host under the account whose DPAPI protects the keys. Another account cannot unwrap them.
- Nothing in this delivery installs a service, opens a port or changes a firewall rule or an access
  control list. A deployment that needs them would add them under the organisation's own procedures.
