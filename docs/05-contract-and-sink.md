# 05 — Target contract and sink (target agnosticism)

These two abstractions are what make the program **all-terrain**: Veeva is an adapter, not the
architecture.

> **Origin (H-222, H-226, H-240).** Until round 4 the contract was a list of Vault **objects** and fields,
> and the reference sink loaded object records through `/vobjects`. The primary target is now **Vault EDC
> casebook data**, and the contract is the **study design** at a given casebook version (§1.6). The object
> model of §1.2–§1.4 stays, unchanged, as the contract of the **secondary** sink `sink_vault_objects`
> (§4). Everything in this document that names objects, fields, picklists or `/vobjects` applies to that
> sink only, unless it says otherwise. Target details (casebook model, value formats, sinks, limits) are
> in `docs/23`; this document defines the abstractions.

---

## 1. `TargetContract` — what a target declares about itself

```
TargetContract {
  identity_prod:  Identity            // the real instance
  identity_test:  Option<Identity>    // the rehearsal instance (sandbox) for GATE 4.5
  design:         Option<StudyDesign> // Vault EDC: the study design at one casebook version (§1.6, H-226)
  objects:        [Object]            // each with its capabilities (sink_vault_objects, generic, file, SQL)
  fields:         [Field]
  relations:      [Relation]
  capabilities:   Capabilities        // those of the target as a whole
}
```

- A contract has **either** a `design` (EDC sinks: `sink_edc_migrator_package`, `sink_edc_api`,
  `sink_edc_internal`) **or** `objects`/`fields`/`relations` (every other sink). A plan that mixes them
  does not compile. Loading non-casebook Vault objects for the same study goes through
  `sink_vault_objects` with its own object contract (`docs/23` §5.4, H-240).

### 1.0 One contract per identity, and only what the plan uses (H-71)

- The contract is **read from each identity** separately: `contract@test` and `contract@prod`. A sandbox
  and production drift apart in configuration, and a single hash would not see it.
- The **binding hash** (`contract_hash`) is computed only over the **objects, fields, picklists and
  relations that the plan uses**, plus the identity's pinned API version (`Identity.api_version`, §1.1,
  H-203). A change in an unrelated object of the vault (another team, a Veeva release) does not stop the
  migration; a change in something the plan touches does (`CONTRACT_DRIFT`).
- Sign-off 2 includes the **`test ↔ prod` diff** over that subset as evidence: if the rehearsal ran against
  a configuration different from production's, it shows before signing.
- **For the EDC sinks the binding hash covers the whole design (H-226).** `contract_hash` is computed over
  the **canonical CDE** of the pinned casebook version (§1.6.1), plus the SDS hash if one was supplied and
  the pinned API version. A study design is small and is versioned as a unit: any change to it is a new
  casebook version, which is `CONTRACT_DRIFT` and follows the re-baseline flow (`docs/04` §2.14). The
  `test ↔ prod` diff at sign-off 2 covers the whole design. The "only what the plan uses" subset above
  applies to object contracts (`sink_vault_objects` and the generic, file and SQL sinks).
- **The contract snapshot checks what the plan relies on (H-214, H-221).** For each object the plan loads,
  the snapshot verifies that the declared `idempotency_field` exists, is unique and holds at most 255
  characters; otherwise the plan does not compile. Nothing assumes that `external_id__v` exists: it is only
  the usual choice. Field lengths (`max_length`) come from the snapshot, not from a hand-written list.

### 1.1 `Identity`

```
Identity {
  kind:        { File | Sql | Http },
  dsn:         Option<String>,      // scheme + host + database/path
  schema:      Option<String>,
  api_version: Option<String>,      // pinned target API version (Veeva: e.g. "v26.2"); part of contract_hash (H-203)
  remote_id:   Option<String>,      // READ from the target, not declared: in Veeva, the session's vaultId
  hosts:       [{ host: String, port: u16 }],   // every host the broker may use (API, login/SSO); default port 443
  extra:       BTreeMap<String, String>
}
hash(Identity) → contract_identity_hash
```

- **`remote_id` is read from the target** after authenticating and compared with the declared one. In
  Veeva, the `/auth` response states in which vault the session was opened (`vaultId`), which may not be
  the one requested (confirmed, `docs/09` §2.1, H-215). Hashing only the declared `dsn` proves nothing.

- It is read at GATE 0 and **re-verified at GATE 5**.
- If it does not match the one approved at sign-off, **nothing is written**.
- **`api_version` is pinned (H-203).** The adapter calls the target only with the declared API version,
  and the version is part of `contract_hash`. Changing it is a contract change and follows the re-baseline
  flow (`docs/04` §2.14). For Veeva the pinned version is recorded per identity (`docs/09` §1).
- **Two identities (GATE 4.5).** The rehearsal writes only to `identity_test`; the load only to
  `identity_prod`. If `identity_test` does not exist, GATE 4.5 runs against a local file target with the
  same contract, and the report declares it.
- For HTTP targets, the identity's **`hosts`** are the only ones the egress-broker may connect to
  (`docs/01` §6.3). There are several: the vault's, and the login or SSO host (for Veeva OAuth/OIDC
  profiles, `login.veevavault.com`, H-215). File Staging is not needed: the engine does not use Vault
  Loader (H-213).
- **The port comes from the identity (H-141)**, not from code: each host declares its own (443 if not
  stated). The broker's firewall rule is created with those ports in the project's administrative step
  (`docs/14` §7), and the broker refuses to connect to an undeclared port (`docs/20` §9.3).
- **Vault EDC identities (H-223, H-231).** For `sink_edc_api` the identity is `kind = Http` with the pinned
  Clinical Data API version (the public reference is at version 26.1, `docs/23` §5.2), and `extra` names
  the study (`study = "XP-301"`). The study environments (development, test, production) map to the two
  CRUCIBLE identities `test` and `prod` (H-231). For `sink_edc_migrator_package` the identity is
  `kind = File`: the sink writes a package and never connects; the `remote_id` check of GATE 0 and GATE 5
  is then made by whoever runs the load, and the report declares it (`docs/23` §5.1).

### 1.2 `Object` and `Field`

> **Scope (H-240).** §1.2–§1.4 are the **object contract**: `sink_vault_objects` (formerly the Veeva
> `/vobjects` sink) and the generic, file and SQL sinks. The Veeva-specific rules below (H-212 Record
> Migration Mode, H-213 `/vobjects` bulk, H-214 `external_id` checks, H-216 VQL readback, H-217 picklists)
> apply to `sink_vault_objects` only. The EDC sinks use the design contract of §1.6.

```
Object {
  name, label,
  kind:            {Entity|Document},          // Document: reserved, out of scope (docs/00 §4)
  record_types:    [{ name, label, default: bool }],   // object types (Veeva: object_type__v)
  lifecycle:       Option<{ states: [String], initial: String }>,
  capabilities:    ObjectCapabilities,
}

ObjectCapabilities {
  idempotency_field:  Option<String>,  // e.g. "external_id__v"; PER OBJECT; verified by the snapshot (§1.0, H-214)
  idempotency_unique: bool,            // does the target guarantee uniqueness of that field in THIS object?
  idempotency_shared: bool,            // do other integrations already use that field? (if so, own prefix)
  supports_upsert:    bool,
  migration_mode:     bool,            // DECLARED plan choice: load this object in Record Migration Mode (Veeva, docs/09 §3.3, H-212)
  no_triggers:        bool,            // only with migration_mode; skip triggers too; default false; approved at sign-off 1 (H-212)
  high_volume:        bool,            // Veeva raw object (formerly "high volume object"): other limits (docs/09 §0)
}

Field {
  object:              String,
  name:                String,
  type:                {String|LongText|RichText|Number|Decimal|Currency|Percent|Date|DateTime|
                        Boolean|Picklist|MultiPicklist|Reference|UserReference|Link|
                        Formula|Lookup|Binary|System},
  max_length:          Option<u32>,            // from the snapshot (H-221)
  precision:           Option<{ significant_digits: u8, time_unit: {s|ms|us|ns} }>,
  required:            bool,
  required_in_states:  [String],             // required only in those lifecycle states
  applies_to_types:    [String],             // object types where the field exists; empty = all
  read_only:           bool,
  server_managed:      bool,                 // filled by the target (auto-number name__v, Formula, Lookup, System)
  picklist:            Option<{ name, values: [{ name, label, active: bool }],
                                controlling_field: Option<String>,        // dependent picklist
                                dependencies: [{ controlling_value, allowed: [String] }] }>,
  domain_class:        Option<String>,       // e.g. "birth_date": feeds the domain component
  reference:           Option<{object, field}>,
  case_sensitive:      bool,
  distinguishes_empty: bool,                 // does the target distinguish "" from NULL? (Veeva: no)
  unique:              bool,
  decimal_scale:       Option<u8>,
  currency_field:      Option<String>,       // field holding the currency, for Currency
  tz_semantics:        Option<{UTC|Local|Naive}>,
  wire:                WireSpec,             // how it is sent and read back (docs/21 §2)
}
```

- **Picklist values are mapped by `name`, never by `label`.** In Veeva the name is case-sensitive
  (confirmed, `docs/09` §4, H-217). A value with `active = false` cannot be assigned to new records: it is
  treated as absent (`PICKLIST_VALUE_ABSENT`), except for an object loaded in migration mode, which accepts
  inactive picklist values (confirmed, `docs/09` §3.3, H-212).
- **Dependent picklists:** the plan checks the (controlling value, dependent value) combination at
  compile time (`docs/04` §2.8). The dependency itself is target configuration, not data (H-217).
- **Value sets and reference data belong to the destination owner (H-217).** A value missing from a
  picklist, and any reference data the plan needs in V (e.g. the study record), is added by the
  destination owner under change control (in Veeva, a VPK package), not by CRUCIBLE (§6, L3;
  `docs/04` §2.14).
- **`required_in_states` and `applies_to_types`** enter the plan check: a field that is required in the
  state in which the records will be created, or in their object type, counts as required.
- **The object type** of each row is assigned by a mapping to the type field (in Veeva,
  `object_type__v`), usually with `constant` or `map_enum`; if the object has several types and the plan
  does not assign one, the `default` is used and the report declares it.
- `Formula`, `Lookup`, `System` and `server_managed` **cannot be mapped** (hard "read-only" gate).
- **Lengths come from the snapshot (H-221).** A value longer than the field's `max_length` is **T5**
  (`LENGTH_EXCEEDED`) before the load; nothing relies on the target trimming or truncating.
- `UserReference` (in Veeva, references to `user__sys`): resolved with `resolve_ref` against the existing
  users in V by a unique field (user name or email); if the legacy user does not exist, the policy decides
  (generic migration user, or `NULL` if the field is not required).
- **References are written by the parent's unique field (H-214).** A `Reference` is sent as
  `<field>.<unique field of the parent>` (in Veeva, e.g. `visit__v.external_id__v`), never as a target
  record ID: record IDs differ between sandbox and production, and CRUCIBLE never stores them across
  identities. **Exception — Veeva raw objects (`high_volume = true`, H-213):** the parent reference must be
  by `id`; the ID is resolved per identity from the frozen `v_lookup/` (`docs/04` §2.7), and a uniqueness
  error fails the whole batch.
- **Migration mode is a declared plan choice per object (H-212).** `migration_mode` and `no_triggers` are
  shown at sign-off 1; `no_triggers` is off by default and needs explicit approval. In Veeva, an object
  loaded in Record Migration Mode lets the plan map legacy authorship and dates to the system fields
  `created_by__v`, `created_date__v`, `modified_by__v` and `modified_date__v`. Without migration mode those
  fields are set by the target (integration user, load date) and the report lists them as **not
  migrated**; legacy authorship and dates then survive only if V's model has its own fields for them.
  Details and the declared post-load tasks: `docs/09` §3.3.

### 1.3 `Relation`

```
Relation { from: {object, field}, to: {object}, kind: {Parent|Reference}, required: bool }
```

The load's **topological order** (GATE 5) comes from here.

### 1.4 `Capabilities`

```
Capabilities {
  mutable_value_sets:   bool,            // can a picklist be extended?
  exposes_change_log:   bool,            // is there a readable audit trail?
  transactional_scope:  {PerBlock|AllOrNothing|ForwardOnly},   // = partial-failure policy (docs/04 §5.5)
  aggregate_readback:   bool,            // can the target compute aggregates filtering by keys? (GATE 5.5)
  readable_sample:      bool,            // can existing records be read? (GATE 2 and 4)
  lookup_by_field:      bool,            // exhaustive lookup by a unique field? (resolve_ref, GATE 4)
  deletes_recoverable:  bool,            // can a delete be undone? Default FALSE
  max_batch_records:    Option<u32>,     // sink_vault_objects: 500 per request (H-213); EDC sinks: §1.6.6
  max_filter_values:    Option<u32>,     // maximum keys in one value-list query (Veeva: sized to the query length, H-216)
}
```

> **Critical rule:** if an object declares `supports_upsert = true` **but** `idempotency_unique = false`,
> **`upsert` is forbidden** on that object and only `create_only` with a prior existence check is allowed.
> Uniqueness is **per object**, not global.
>
> **Irreversible delete by default:** any delete in V (`PURGE_DEST`, `replace_block`) is treated as
> **irreversible** and requires a specific confirmation unless the target declares `deletes_recoverable`.
> For Vault object records it is confirmed `false`: there is no recycle bin (`docs/09` §7.1, H-218).
> For the EDC sinks CRUCIBLE assumes `false` (⚠️ unverified; `docs/23` §12).
>
> **Batch size (H-213).** For `sink_vault_objects`, `max_batch_records = 500` (and 50 MB per request). Before sending, the
> broker asserts that the idempotency keys within a batch are unique, because a duplicate fails the whole
> batch (`docs/09` §7.2).

### 1.5 **The contract describes; it does not write.** (boundary)

- The contract **describes** the target: types, constraints, values, relations.
- Writing, reading back, **reading a sample of what already exists** and providing a change log is the
  **sink**: everything that touches V's **data** lives in the sink, and therefore goes through the
  egress-broker.
- The existence check by key (GATE 4 §4.6 and GATE 5 resume) is `Sink::exists`, and the parent lookup for
  `resolve_ref` is `Sink::lookup`.

Having this boundary removes the overlap the previous version had (a `probe` whose owner was unclear).

### 1.6 `StudyDesign` — the Vault EDC contract (H-226)

> **Origin (H-226).** The destination contract was a field list of Vault objects. For casebook data the
> contract is the **study design** built in the vendor's study designer, at one casebook version. CRUCIBLE
> reads it; it never writes it.

#### 1.6.1 Sources and hash

| Source | Status | Role |
| --- | --- | --- |
| **Casebook Design Export (CDE, JSON)** | Public docs: available from the study designer and through the API (`docs/23` §3) | **Mandatory.** Stored as `cde.json` in the contract snapshot (`contract\<identity>\`, `docs/20` §8) |
| **Study Design Specification (SDS)** workbook | Public docs: available from the study designer | Optional. Source of the **rules list** (§1.6.5) |
| Legacy ODM design export | Public docs: not maintained since release 19R3 | Not used |

- The adapter parses `cde.json` into the normalised structures below. **The detailed CDE JSON schema is
  ⚠️ unverified** (`docs/19` §12.5, `docs/23` §12): the structures are CRUCIBLE's own model, and the
  adapter's field-by-field reading of the CDE is a spike item with its own vectors.
- The **canonical CDE** is the CDE parsed and re-serialised in JCS (`docs/02` Part C) with arrays in design
  order. `contract_hash = BLAKE3(canonical CDE ‖ SDS hash or empty ‖ api_version)` (§1.0).
- The design is read **per identity** (`test`, `prod`), like any contract (H-71).

#### 1.6.2 Structures

```
StudyDesign {
  study:             String,              // study name in the target, e.g. "XP-301"
  casebook_version:  String,              // pinned; a different version is CONTRACT_DRIFT
  cde_hash:          Hash,
  sds_hash:          Option<Hash>,
  event_groups:      [EventGroupDef],     // in design (schedule) order
  forms:             [FormDef],
  codelists:         [Codelist],
  unit_codelists:    [UnitCodelist],
  rules:             [RuleDef],           // from the SDS; empty without an SDS (§1.6.5)
  capabilities:      Capabilities,        // §1.4, with the EDC values of §1.6.6
}

EventGroupDef { name, label, repeating: bool, max_repeats: Option<u32>, order: u32, events: [EventDef] }
EventDef      { name, label, order: u32, forms: [FormRef] }          // FormRef = form name
FormDef       { name, label, repeating: bool, max_repeats: Option<u32>, item_groups: [ItemGroupDef] }
ItemGroupDef  { name, label, repeating: bool, max_repeats: Option<u32>, order: u32, items: [ItemDef] }

ItemDef {
  name, label,
  type:          {Text | Number | Date | DateTime | Time | Codelist | UnitCodelist | Checkbox | Other},
  required:      bool,
  length:        Option<u32>,             // Text: maximum length, from the design (never a constant)
  precision:     Option<{ digits: u8, scale: u8 }>,   // Number and UnitCodelist values
  codelist:      Option<String>,          // Codelist items
  unit_codelist: Option<String>,          // UnitCodelist items: value + unit code
  unknown_parts: bool,                    // Date: may carry UN for unknown day/month (§1.6.4)
  order:         u32,
}

Codelist      { name, codes: [{ code, label, order: u32 }] }
UnitCodelist  { name, units: [{ code, label, order: u32 }] }
RuleDef       { name, kind: {EditCheck | Derivation | Other}, reads: [ItemPath], writes: [ItemPath] }
ItemPath      = (event_group, event, form, item_group, item)          // names, no sequences
```

- `Other` covers item types the public docs list but CRUCIBLE does not map yet; an item of type `Other`
  cannot be a mapping target (hard gate, like `Formula` in §1.2). The full list of item types is in
  `docs/23` §2.
- `repeating`, `max_repeats` and `order` drive the sequence numbers of the structural key (`docs/02` §B.10,
  `docs/21` §0.6). An item group is addressed with a sequence even when it does not repeat (sequence `1`;
  public Migrator docs: `itemgroup_sequence` is required even if not repeating).
- `required` enters the plan check like `Field.required` (§1.2): a required item with no source is
  declared at sign-off 1, never filled silently.
- **Log forms** (for example `AE`, `CM`) are repeating forms; how the design attaches them to events is
  read from the CDE (`docs/23` §2).

#### 1.6.3 Codelists and unit codelists

- **Codelist items are written with the code, never the label** (public API rules, `docs/23` §4). This
  is the EDC form of the picklist rule of §1.2: `map_enum` produces the **code** (`docs/21` §7). A source
  value that maps to no code of the item's codelist is `CODELIST_CODE_UNKNOWN` (T5 before the load,
  `docs/03` §5).
- **Unit codelist items carry two components:** the numeric value and the unit code. In B they are two
  cells of the same item (`<item>` and `<item>:unit`, `docs/02` §B.10); each has its own mapping and its
  own source. A unit code outside the item's unit codelist is `CODELIST_CODE_UNKNOWN`.
- Codelists and unit codelists belong to the design. A missing code is never added by CRUCIBLE (§1.7).

#### 1.6.4 Value constraints from the design

| Constraint | Source | Check before the load |
| --- | --- | --- |
| Text length | `ItemDef.length` | Longer value → T5 `LENGTH_EXCEEDED`; never truncated (H-221) |
| Numeric precision | `ItemDef.precision` | The plan must reach the item's scale with a declared `cast` (`docs/21` §3); more digits → T5 `LENGTH_EXCEEDED` |
| Date with unknown parts | `ItemDef.unknown_parts` | `UN` only where the item allows it; otherwise a partial date is `ERROR` (`TYPE_MISMATCH`) (`docs/21` §4) |
| Code / unit code | `Codelist`, `UnitCodelist` | `CODELIST_CODE_UNKNOWN` |
| Required | `ItemDef.required` | `REQUIRED_MISSING` |

The wire formats (dates, DateTime, Time, checkbox, hyphen-minus, UTF-8) are in `docs/21` §2.3.

#### 1.6.5 Rules list

- `rules` comes from the SDS when one is supplied; it lists edit checks and derivations with the items they
  read and write. CRUCIBLE **does not execute Vault rules** (H-229).
- It is used only at GATE 5.5 to classify post-load differences into migration differences and
  **rule effects** (`RULE_EFFECT`, `docs/23` §9). Without an SDS the list is empty and every post-load
  difference that is not explained is flagged for review, never accepted silently.

#### 1.6.6 EDC capabilities

| `Capabilities` field | `sink_edc_api` | `sink_edc_migrator_package` |
| --- | --- | --- |
| `mutable_value_sets` | `false` (§1.7) | `false` |
| `exposes_change_log` | `true`: audit trail export (`docs/23` §8) | `true` (read back after the vendor's load) |
| `transactional_scope` | `PerBlock` | Decided by the vendor's loader; declared `PerBlock` (⚠️ unverified) |
| `aggregate_readback` | `false`: counts are computed by CRUCIBLE from the study data extract | `false` |
| `readable_sample` | `true` (existing casebooks, for collisions) | `true` through a study data extract |
| `lookup_by_field` | `true` by structural key | `true` through a study data extract |
| `deletes_recoverable` | `false` (assumed) | `false` (assumed) |
| `max_batch_records` | Public limits: 100 subjects or events per call; 25 forms × 100 items per set-data call | Not applicable; package files < 4 GB, per-study load and volume limits |

The limits are summarised from the public docs and kept in `docs/23` §5 and §10, which are the reference
(H-240).

### 1.7 The design is never extended silently: "no item without proof" (H-226, H-249)

- CRUCIBLE **never adds by itself** event groups, events, forms, item groups, items, codelist codes or unit
  codes to the design, and never changes the casebook version as a side effect. The EDC **data** sinks have
  no write path to the design. A design addition exists only as an approved **design change**
  (`crucible.design_change.v1`, `docs/20` §11.7), applied by a separate **design sink**
  (`design_change_spec`, `design_sink_internal`, `vaultsim`; `docs/23` §3.6) and checked against the new
  design snapshot before the re-baseline (H-249).
- Source data with **no target item** is not forced into an unrelated item. It gets reason
  `NO_TARGET_ITEM`, which opens the triage (`docs/23` §3.5): proven `NO_INFORMATION` (an entry in the loss
  and exclusion register with its proof, `docs/23` §7), or clinical data proposed as a new item and carried
  after the change is applied, or `SPONSOR_DECLINED` by the sponsor's signed decision (final status
  `ARCHIVED_ONLY` for a whole dataset, kept in the legacy archive, `docs/23` §6). Example in study XP-301:
  `DM.ETHNIC_OTHER_TEXT` has no item in casebook version 1; design change `DC-C-01` adds `ETHOTH` (version 2)
  and the column is carried (`docs/10` §0.3.1).
- The change is made by the study designer under the sponsor's change control, as a new casebook version,
  after a Supervisor (`APPROVE_DESIGN_CHANGE`) and the sponsor's data owner or study designer approved each
  item; CRUCIBLE then checks the exact additions and re-baselines (`docs/04` §2.14, §2.17.5). This is lesson
  L3 (§6) applied to the design.

---

## 2. `Sink` — how it writes

```
trait Sink {
  fn kind(&self) -> SinkKind;                    // Direct | Package (H-223)
  fn write_block(&mut self, block: &BlockOut, mode: LoadMode) -> Result<WriteReport>;
  fn exists(&self, object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>>;
  fn lookup(&self, object: &str, field: &str, values: &[CmpForm]) -> Result<Vec<(CmpForm, Vec<RemoteId>)>>;
  fn read_back(&self, object: &str, keys: &[TargetKey]) -> Result<ReadBack>;
  fn sample_existing(&self, object: &str, max_rows: u32) -> Result<Option<Sample>>;  // read only
  fn change_log(&self, since: Seq) -> Result<Option<ChangeLog>>;
  fn identity(&self) -> Result<Identity>;        // includes the remote_id read
}

TargetKey = IdempotencyKey            // object sinks (docs/04 §5.3)
          | StructuralKey             // EDC sinks: (site, subject, event_group, event_group_seq, event,
                                      //   form, form_seq, item_group, item_group_seq) (docs/02 §B.10)
```

> **Origin (H-223, H-225).** The trait was written for object records addressed by an idempotency key.
> Casebook data is addressed by its position in the hierarchy, so the key becomes `TargetKey` and, for the
> EDC sinks, `object` names a **form definition**. The trait stays abstract: the behaviour of each EDC
> sink is specified in `docs/23` §5.

- **`SinkKind::Direct`** writes to V through the egress-broker (`sink_edc_api`, `sink_vault_objects`,
  `sink_sql`). **`SinkKind::Package`** writes a load package to the data root and never connects
  (`sink_edc_migrator_package`): `write_block` produces package files, `PACKAGE_WRITTEN` is recorded with
  the `crucible.migrator_package.v1` manifest, and the load itself is run outside CRUCIBLE by whoever
  operates the vendor's loader (`docs/23` §5.1). For a `Package` sink, `exists`, `read_back`,
  `sample_existing` and `change_log` read an **imported study data extract and audit trail export**, not a
  live connection (`docs/23` §8).
- **`sink_edc_internal`** is the same trait, declared as an interface only: an internal loader the vendor
  may plug in. CRUCIBLE ships no implementation of it (H-223, `docs/23` §5.3).
- **Honest limit (H-223).** Rule deactivation during the load and the migration provenance fields (Source
  System, Source ID, Source User, Source Type, Source System Created Date) are documented publicly only for
  the Migrator path. The public API has no original-user or original-date fields on data endpoints. The
  trait does not pretend otherwise: a sink declares what it carries, and what it cannot carry goes to the
  loss and exclusion register (`docs/23` §7).

- `lookup` is **exhaustive**: for each value it returns every record of V that has it in that field (0, 1
  or several). It does not depend on a sample. It is what `resolve_ref` (`docs/04` §2.7) and GATE 4 use.
  In `sink_vault_objects` it is a VQL value-list filter with **`CONTAINS`** (not `IN`), in batches sized
  to the 50,000-character POST query limit (`docs/09` §5.1.1, H-216). In the EDC sinks the lookup is by
  structural key (sites and subjects that already exist in the study).
- The `Sink` does **not** open connections: it builds requests and hands them to the egress-broker
  (protocol in `docs/20` §9).

- `write_block` is **idempotent by contract** (the stable key of `docs/04` §5.3).
- `read_back` and `exists` work **by target key** (idempotency key or structural key), not by
  `block_id`: the target does not know our blocks. The block → keys mapping comes from `load/keymap/`.
- `sample_existing` feeds the target profile at GATE 2 (`docs/04` §2.1). It returns `None` if
  `readable_sample = false`. The sample is deterministic (ordered by a total key).
- `change_log` is **optional**: if `exposes_change_log = false`, it returns `None`.

### 2.1 `WriteReport`

```
WriteReport {
  block_id,
  sent:       u64,
  accepted:   u64,
  rejected:   Vec<Rejection>,   // with per-record responseStatus
  bytes_out:  u64,
  rate_headers: Option<RateHeaders>,  // BurstLimit, Remaining, ResponseDelay…
}
```

---

## 3. Contract adapters (per target)

| Adapter | Contract source | Version |
| --- | --- | --- |
| **Generic** | JSON/YAML file declared by the user | **v1** |
| Files | Parquet schema / CSV header / Excel types | **v1** |
| SQL | `information_schema` + constraints + FKs | **v1** |
| **Vault EDC** | Casebook Design Export (`cde.json`) + optional SDS → `StudyDesign` (§1.6, H-226) | **v1** (primary target) |
| Vault objects | Metadata API + picklists → object contract (§1.2), for `sink_vault_objects` (H-240) | **v2** |

> **The generic adapter is the wildcard.** It lets the tool work with any target that someone can
> describe in a JSON file, even if there is no native adapter. **This is what makes the tool
> "all-terrain".**

### 3.1 Design contract example: study XP-301 (excerpt)

> **Origin (H-222, H-226).** This example used to be an object contract for the retired reference case
> (`subject`, `visit`, `lab_result` plus the `study` record). The reference case is now study **XP-301**
> (`docs/10` §0.3), loaded into Vault EDC casebooks, so the example is its **design contract**: the
> `StudyDesign` of §1.6 as the Vault EDC adapter produces it from `cde.json`. The design is the one of the
> **V_vault** test set (`docs/25` §2); only forms `DM`, `VS` and `LB` are shown. An object contract for the
> secondary sink is in §3.2. The origin notes H-141 and H-195 of the old example are kept after §3.2.

```yaml
identity_prod: { kind: http, dsn: "https://example.veevavault.com", api_version: "26.1",
                 hosts: [ { host: example.veevavault.com, port: 443 } ],
                 extra: { study: "XP-301", environment: production } }
identity_test: { kind: http, dsn: "https://example-test.veevavault.com", api_version: "26.1",
                 hosts: [ { host: example-test.veevavault.com, port: 443 } ],
                 extra: { study: "XP-301", environment: test } }
# With sink_edc_migrator_package the identities are kind: file (the package folder); see §1.1.
design:
  study: "XP-301"
  casebook_version: "1"
  cde_hash: "b3:…"                    # hash of the canonical cde.json (§1.6.1)
  sds_hash: "b3:…"                    # SDS supplied: the rules list below comes from it
  event_groups:                       # schedule order; one event per event group (docs/25 §2.2)
    - { name: SCR, label: "Screening", repeating: false, order: 1,
        events: [ { name: SCR, label: "Screening", order: 1, forms: [DM, VS, LB] } ] }
    - { name: BL,  label: "Baseline",  repeating: false, order: 2,
        events: [ { name: BL,  label: "Baseline",  order: 1, forms: [VS, LB] } ] }
    - { name: WK02, label: "Week 2", repeating: false, order: 3,
        events: [ { name: WK02, label: "Week 2", order: 1, forms: [VS, LB] } ] }
    # … WK04, WK08, WK12, WK16, WK20, WK24, EOT, FU (11 scheduled, docs/10 §0.3);
    #   LOGS (log forms AE, CM, EX, MH) and the repeating UNS (not shown)
  forms:
    - name: DM
      label: "Demographics"
      repeating: false
      item_groups:
        - name: DM                    # every V_vault form has one item group with the form's name
          repeating: false            # still addressed with item_group_seq = 1 (§1.6.2)
          order: 1
          items:
            - { name: RFICDAT, type: Date, required: true, unknown_parts: false, order: 1 }
            - { name: BRTHDAT, type: Date, required: false, unknown_parts: true, order: 2 }
            - { name: AGE,     type: Number, precision: { digits: 3, scale: 0 }, required: true, order: 3 }   # set by rule R01
            - { name: SEX,     type: Codelist, codelist: SEX,    required: true,  order: 5 }
            - { name: ETHNIC,  type: Codelist, codelist: ETHNIC, required: false, order: 7 }
            # … AGEU, RACE, COUNTRY, ARMCD (docs/25 §2.3)
            # Casebook version 1 has no item for the legacy free text DM.ETHNIC_OTHER_TEXT (NO_TARGET_ITEM);
            # version 2 adds { name: ETHOTH, type: Text, required: false } through design change DC-C-01 (§1.7, H-249)
    - name: VS
      label: "Vital Signs"
      repeating: false
      item_groups:
        - name: VS
          repeating: true
          order: 1
          items:
            - { name: VSPERF,         type: Codelist, codelist: NY, required: true, order: 1 }
            - { name: VSTIM,          type: Time,     required: false, order: 2 }
            - { name: VSORRES_SYSBP,  type: UnitCodelist, unit_codelist: UNIT_BP,
                precision: { digits: 3, scale: 0 }, required: false, order: 5 }
            - { name: VSORRES_WEIGHT, type: UnitCodelist, unit_codelist: UNIT_WEIGHT,
                precision: { digits: 4, scale: 1 }, required: false, order: 9 }
            - { name: VSORRES_HEIGHT, type: UnitCodelist, unit_codelist: UNIT_HEIGHT,
                precision: { digits: 4, scale: 1 }, required: false, order: 10 }
            - { name: VSORRES_BMI,    type: Number, precision: { digits: 4, scale: 1 }, required: false, order: 11 }
            # … VSPOS, VSTPT, VSORRES_DIABP, VSORRES_PULSE, VSORRES_TEMP (docs/25 §2.3)
    - name: LB
      label: "Laboratory"
      repeating: false
      item_groups:
        - name: LB
          repeating: true             # one instance per test; the central (LB) and local (LBLOC)
          order: 1                    # sources are unioned into it with union_tag (docs/04 §2.2)
          items:
            - { name: LBSRC,    type: Codelist, codelist: LBSRC, required: true, order: 1 }
            - { name: LBDAT,    type: Date, required: true, unknown_parts: false, order: 2 }
            - { name: LBTESTCD, type: Codelist, codelist: LBTESTCD, required: true, order: 5 }
            - { name: LBORRES,  type: Text, length: 20, required: false, order: 6 }
            - { name: LBORRESU, type: Codelist, codelist: LBUNIT, required: false, order: 7 }
            # … LBTIM, LBCAT, LBORNRLO, LBORNRHI, LBNRIND, LBCLSIG, LBSTAT, LBREASND (docs/25 §2.3)
  codelists:
    - name: SEX                       # codes, never labels (§1.6.3); CDISC CT, attributed in docs/25 §9
      codes: [ { code: M, label: "Male", order: 1 }, { code: F, label: "Female", order: 2 },
               { code: U, label: "Unknown", order: 3 } ]
    - name: LBTESTCD                  # excerpt: 43 codes in the full design (docs/25 §2.4)
      codes: [ { code: ALB, label: "Albumin", order: 1 },
               { code: ALP, label: "Alkaline Phosphatase", order: 2 },
               { code: ALT, label: "Alanine Aminotransferase", order: 3 } ]
    - name: LBUNIT                    # excerpt; no mmol/L in V_vault (docs/25 §2.4)
      codes: [ { code: G_DL, label: "g/dL", order: 1 }, { code: U_L, label: "U/L", order: 2 },
               { code: MG_DL, label: "mg/dL", order: 3 } ]
  unit_codelists:
    - { name: UNIT_WEIGHT, units: [ { code: KG, label: "kg", order: 1 } ] }   # pounds are converted (P-024)
    - { name: UNIT_HEIGHT, units: [ { code: CM, label: "cm", order: 1 } ] }
    - { name: UNIT_BP,     units: [ { code: MMHG, label: "mmHg", order: 1 } ] }
    # … UNIT_PULSE, UNIT_TEMP (docs/25 §2.5)
  rules:                              # from the SDS (§1.6.5); CRUCIBLE does not run them (docs/25 §2.6)
    - { name: R02, kind: Derivation,
        reads:  [ ["*", "*", VS, VS, VSORRES_WEIGHT], ["*", "*", VS, VS, VSORRES_HEIGHT] ],
        writes: [ ["*", "*", VS, VS, VSORRES_BMI] ] }
    - { name: R03, kind: EditCheck,
        reads:  [ ["*", "*", VS, VS, VSORRES_SYSBP], ["*", "*", VS, VS, VSORRES_DIABP] ], writes: [] }
    # … R01 (AGE), R04, R05, R06
  capabilities: { mutable_value_sets: false, exposes_change_log: true, transactional_scope: PerBlock,
                  aggregate_readback: false, readable_sample: true, lookup_by_field: true,
                  deletes_recoverable: false }
```

- `VSORRES_BMI` is written by the derivation `R02`: it has **no mapping** in the plan, and its post-load
  values are classified as `RULE_EFFECT`, not as migration differences (§1.6.5, H-229).
- The names (`SCR`, `WK02`, item group `VS`, `VSORRES_WEIGHT`, `UNIT_WEIGHT`, `R02`, …) are those of the
  V_vault design, `docs/25` §2, which is authoritative for them (H-243); a real study uses its own design's
  names. The `*` wildcards in `rules` and the `order` values are notation of this example only.

### 3.2 Object contract example (secondary sink `sink_vault_objects`)

The object contract of §1.2–§1.4 keeps the same YAML keys as before round 5. It is used only for
non-casebook Vault objects (H-240). Minimal shape, with a placeholder object name:

```yaml
identity_prod: { kind: http, dsn: "https://example.veevavault.com", api_version: "v26.2",
                 hosts: [ { host: example.veevavault.com, port: 443 },
                          { host: login.veevavault.com,   port: 443 } ] }
objects:
  - name: example_object__c
    label: "Example object"
    kind: Entity
    record_types: [ { name: base__v, label: "Base", default: true } ]
    capabilities: { idempotency_field: external_id__v, idempotency_unique: true, idempotency_shared: false,
                    supports_upsert: true, migration_mode: false, no_triggers: false, high_volume: false }
fields:
  - { object: example_object__c, name: external_id__v, type: String, max_length: 64, required: true, unique: true }
  - object: example_object__c
    name: status__c
    type: Picklist
    required: false
    picklist: { name: status__c, values: [ { name: active__c, label: "Active", active: true } ] }
relations: []
capabilities: { mutable_value_sets: false, exposes_change_log: false, transactional_scope: PerBlock,
                aggregate_readback: true, readable_sample: true, lookup_by_field: true,
                deletes_recoverable: false }
```

> **Origin (H-141).** The previous object example still had the shape from before the second round:
> `allowed_values` instead of `picklist`, and **global** `idempotency_key` and `unique_guaranteed`, when
> uniqueness and the idempotency field are **per object** (`ObjectCapabilities`, §1.2). Even earlier it
> declared `idempotency_key: subject__v` (a field of `visit`, which is also a reference). Fixed.
>
> **Origin (H-195).** The object example then gained `lab_result` and a `study` reference resolved `in_v`
> from a **constant** input (`docs/21` §15–16), so the 37 orphan labs of the old reference case could arise.
> In XP-301 the same 37 orphans arise as `LBLOC` rows whose visit does not exist in `SV`: they are T5
> `HIERARCHY_INCOMPLETE` (H-225, `docs/10` §0.3), because a casebook item group cannot exist without its
> event.
>
> Fields that do not appear take their default value (`read_only: false`, `wire` that of the type,
> `docs/21` §2).

---

## 4. Sinks (per target)

| Sink | Strategy | Version |
| --- | --- | --- |
| `sink_file` | Writes Parquet/CSV with the pinned `WriterProperties` | **v1** |
| `sink_sql` | UNLOGGED `staging` + bulk `COPY` + index in `finalize` | **v1** |
| `sink_generic` | Uses a generic contract + file/SQL writer | **v1** |
| `sink_edc_migrator_package` | **Primary.** Writes the loader package documented publicly for the vendor's EDC Migrator (UTF-8 CSV per form definition, event CSV, `queries.csv`, `attributes.csv`, YAML mapping files) and its `crucible.migrator_package.v1` manifest; `SinkKind::Package`, never connects (`docs/23` §5.1) | **v1** |
| `sink_edc_api` | Loads casebook data through the public Clinical Data API, **through the egress-broker**, for small loads and top-ups; `SinkKind::Direct` (`docs/23` §5.2) | **v1** |
| `sink_edc_internal` | **Interface only**, for an internal loader the vendor may plug in; no implementation ships (`docs/23` §5.3) | — |
| `sink_vault_objects` | **Secondary** (formerly `sink_veeva`). REST bulk `/vobjects` (500 records per request), **through the egress-broker**; Vault Loader is not used (H-213). Non-casebook Vault objects only (H-240, `docs/23` §5.4) | **v2** |

> **Origin (H-223, H-240).** The only Vault sink was `sink_veeva` (`/vobjects`). It is renamed
> `sink_vault_objects` and becomes secondary; the three EDC sinks implement the same trait (§2). Which EDC
> sink a study uses is a plan choice shown at sign-off 1.

### 4.1 SQL sink performance (MR2 resolved by design)

| Measure | Effect |
| --- | --- |
| **UNLOGGED** `staging` (PostgreSQL) / `TABLOCK` (SQL Server) | Removes WAL during the load |
| **No indexes or FKs during the load**; created in `finalize` | The index cost is paid once |
| `COPY FROM STDIN` / `SqlBulkCopy` / `LOAD DATA`, not row-by-row `INSERT` | Orders of magnitude |
| One transaction **per block** | Amortizes the commit |
| `synchronous_commit=off` **only in staging** | Removes fsync per commit |
| Indexes and FKs in parallel in `finalize` | Uses the cores |

> The design **does not depend on the engine being fast**: it depends on not asking it for the expensive
> things. The concrete figure is measured in `bench`; it is not an architectural unknown.

---

## 5. Type conversion matrix

✅ direct · ⚠️ requires a declared operation · ❌ **forbidden** (hard gate = 0)

| A (RAW layer) \ target | String / LongText | Number | Decimal / Currency / Percent | Date | DateTime | Boolean | Picklist / MultiPicklist | Reference / UserReference |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| text | ✅ | ⚠️ | ⚠️ | ⚠️ | ⚠️ | ⚠️ | ⚠️ | ⚠️ `resolve_ref` |
| integer | ✅ | ✅ | ✅ | ⚠️ Excel serial | ❌ | ⚠️ | ⚠️ `map_enum` | ⚠️ `resolve_ref` |
| decimal | ✅ | ⚠️ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ |
| float (RAW) | ⚠️ | ⚠️ | ⚠️ with declared scale and rounding | ⚠️ Excel serial | ❌ | ❌ | ❌ | ❌ |
| date | ✅ | ❌ | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ |
| instant | ✅ | ❌ | ❌ | ⚠️ | ✅ | ❌ | ❌ | ❌ |
| boolean | ✅ | ⚠️ | ⚠️ | ❌ | ❌ | ✅ | ⚠️ | ❌ |
| binary | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |

- The target's `Binary` and `System` types accept no mapping from A in v1 (`System` fields are filled by
  the target; Veeva's audit fields under migration mode are the declared exception of §1.2, H-212).
- `MultiPicklist`: the field receives an INTERP `LIST` value (`docs/02` §A.4). It is produced with `split`
  on the A column followed by `map_enum` per element, or with `map_enum` into lists; the target's order
  does not matter because `LIST` is canonically ordered.
- `RichText` and `Link`: only from text, with declared format validation; `Formula` and `Lookup` are not
  mapped.

**Rules:**

- ⚠️ requires an operation in the plan with a measured `expected_conformance`.
- **Binary is never mapped to a typed field:** it goes to `json_parked` or `dropped`.
- **The matrix is versioned config**, not code: a target can declare a conversion that appears here as ❌,
  and that is approved explicitly.

### 5.1 Vault EDC item types (H-226)

The matrix above is for object contracts. For the EDC sinks the target type is the item type of §1.6.2,
and the INTERP type that B holds for each is fixed (`docs/02` §A.4.1 rule 6c):

| Item type | INTERP type in B | Typical chain from A | Wire format (`docs/21` §2.3) |
| --- | --- | --- | --- |
| `Text` | TEXT | `trim`, `cast(to = text, hyphens = …)` | UTF-8, hyphen-minus only, ≤ `length` |
| `Number` | INTEGER (scale 0) or DECIMAL (item scale) | `cast(to = decimal, scale = item scale)` | Canonical decimal at the item's precision |
| `UnitCodelist` | value: DECIMAL/INTEGER · unit: TEXT (unit code) | value: `cast` or `normalize_unit`; unit: `map_enum` or `constant` | Value + unit code |
| `Date` (`unknown_parts = false`) | DATE | `parse_date` | `yyyy-MM-dd` |
| `Date` (`unknown_parts = true`) | TEXT in the partial-date grammar | `parse_date(partial = un)` | `yyyy-MM-dd` with `UN` for unknown day or month |
| `DateTime` | INSTANT at offset 0 | `parse_timestamp`, `cast(to = instant)` | `yyyy-MM-ddTHH:mm…Z` |
| `Time` | TEXT `HH:mm` | `regex_extract` on the source text or on the RAW_TIME text `HH:MM:SS` (`docs/21` §0.2, §2.3) | `HH:mm` |
| `Codelist` | TEXT (code) | `map_enum` (to the code) | The code |
| `Checkbox` | BOOLEAN | `cast(to = bool)` | `true` / `false` |
| `Other` | — | ❌ not mappable | — |

- A source value outside these shapes is `ERROR` with the operation's reason code; the row follows the
  tranche rules (`docs/06` §3). Nothing is coerced at load time.

---

## 6. Generic lessons (not Veeva-specific; they go in the core)

| # | Lesson | Where it applies |
| --- | --- | --- |
| **L1** | "Empty value set" may mean "not loaded", not "no values" | Every adapter distinguishes **empty** from **unknown** and retries |
| **L2** | Read-only fields fail in idempotent writes even if the value does not change | Every idempotent sink has a mode that ignores matching read-only fields |
| **L3** | Extending a set of allowed values is a **configuration change**, not a load | `value_set_extension` disposition with change control, applied by the destination owner (in Vault objects, a VPK package), not by CRUCIBLE (H-217). For Vault EDC the same lesson is the "no item without proof" rule: design changes are proposed with evidence, approved one item at a time and applied by the study designer as a new casebook version (§1.7, H-226, H-249) |
| **L4** | The target usually exposes its own change log | Independent source at GATE 5.5 when `exposes_change_log` |
