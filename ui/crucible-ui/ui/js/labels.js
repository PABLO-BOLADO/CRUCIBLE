// Plain names for the engine's figures. A figure with no entry here is shown
// under its own name: the interface never hides one.

"use strict";

(function (C) {
    const COUNTS = {
        objects: "Target forms in the plan",
        pairs: "Source-to-target pairs",
        warnings: "Mappings that need review",
        new_items: "Items added to the target design",
        event_sources: "Sources of visit dates",
        b_rows: "Rows transformed",
        b_cells: "Cells transformed",
        held_rows: "Rows held for a decision",
        undecided_soft_rows: "Rows that break a declared rule, undecided",
        events: "Visits",
        event_dates: "Visits with a date",
        tranches: "Work packages",
        auditor_reports: "Auditor reports",
        design_check_rows: "Rows checked against the design",
        design_check_cells: "Cells checked against the design",
        design_check_defects: "Design defects",
        design_coverage_failures: "Design coverage failures",
        collisions: "Rows that already exist in the target",
        package_files: "Files in the load package",
        package_bytes: "Size of the load package (bytes)",
        package_item_groups: "Item groups in the package",
        package_events_occurred: "Visits that occurred",
        package_events_dno: "Visits that did not occur",
        package_events_unscheduled: "Unscheduled visits",
        package_events_logs: "Log events",
        package_event_dates: "Visit dates in the package",
        package_queries: "Queries carried",
        package_query_messages: "Query messages carried",
        package_attributes: "Subject attributes carried",
        queries_not_transferable: "Queries that cannot be transferred",
        queries_orphaned: "Queries with no parent record",
        attributes_orphaned: "Attributes with no parent record",
        signatures: "Signatures carried",
        lineage_ab_a_cells: "Legacy cells accounted for",
        lineage_ab_b_cells: "Transformed cells accounted for",
        lineage_a_cells: "Legacy cells accounted for",
        lineage_b_cells: "Transformed cells accounted for",
        casebooks_before: "Subjects in the target before",
        casebooks_after: "Subjects in the target after",
        casebooks_written: "Subjects written",
        equal: "Cells read back equal",
        units_equal: "Unit conversions read back equal",
        rule_effect: "Cells changed by a signed target rule",
        derived_only_in_v: "Values derived by the target",
        only_in_v_values: "Values that were already in the target",
        preexisting_changed: "Pre-existing target values changed",
        readback_mismatch: "Cells that read back different",
        missing_in_v: "Cells missing in the target",
        unexpected_in_v: "Unexpected cells in the target",
        unexplained_abv: "Cells with no explanation",
        dest_rejected: "Rows the target rejected",
        held: "Rows held",
        corrective_load: "Corrective load",
        queries_carried: "Queries carried",
        attribute_rows: "Attribute rows",
    };

    // The figures that must be zero for the step to be clean.
    const MUST_BE_ZERO = new Set([
        "design_check_defects", "design_coverage_failures", "readback_mismatch", "missing_in_v",
        "unexpected_in_v", "unexplained_abv", "preexisting_changed", "queries_orphaned",
        "queries_orphaned_in_v", "attributes_orphaned_in_v", "queries_rejected", "attributes_rejected",
    ]);

    // The headline figures of each stage, in the order a person reads them.
    const HEADLINE = {
        PLANNED: ["objects", "pairs", "warnings", "new_items"],
        TRANSFORMED: ["b_rows", "b_cells", "held_rows", "auditor_reports"],
        CHECKED: ["design_check_cells", "design_check_defects", "collisions", "package_item_groups"],
        REHEARSED: ["casebooks_written", "equal", "readback_mismatch", "dest_rejected"],
        LOADED: ["package_files", "package_queries", "collisions", "corrective_load"],
        VERIFIED: ["casebooks_written", "equal", "readback_mismatch", "unexplained_abv"],
        SIGNED_OFF_2: ["tranches"],
    };

    // One dictionary for every closed code of the engine: the event kinds,
    // reason codes, outcomes, capabilities, stages, dispositions and decision
    // actions of crates/crucible-core/src/taxonomy.rs, plus the codes that the
    // recorded runs show (recording/recording.js). Guided shows the plain
    // label; Technical shows the plain label and the code in mono.
    const CODES = {
        // Event kinds (EventKind)
        PRECONDITION_CHECKED: "Workstation preconditions checked",
        EXTRACT_WRITTEN: "Frozen copy of the legacy study written",
        BLOCK_INDEXED: "Data block indexed",
        PROFILE_WRITTEN: "Study profile written",
        PLAN_PROPOSED: "Mapping plan proposed",
        PLAN_COMPILED: "Mapping plan compiled",
        OVERRIDE_RECORDED: "Mapping override recorded",
        APPROVAL_SIGNED: "Approval signed",
        APPROVAL_INVALIDATED: "Earlier approval no longer applies",
        TRANCHE_ASSIGNED: "Work package assigned",
        TRANCHE_WRITTEN: "Work packages written",
        VERDICT_A1: "First auditor verdict recorded",
        VERDICT_A2: "Second auditor verdict recorded",
        ARBITRATION: "Auditor difference settled",
        BLOCK_SEALED: "Data block sealed",
        DEFECT_REGISTERED: "Defect recorded",
        POLICY_DECIDED: "Decision recorded",
        MANUAL_INTERVENTION: "Row decision recorded",
        REPORT_SIGNED: "Final report signed",
        DEST_REQUEST: "Request sent to the target",
        DEST_RESPONSE: "Answer received from the target",
        READBACK_COMPARED: "Readback compared with the transformed data",
        CONTRACT_REBASELINED: "Target design contract re-baselined",
        PURGE_EXECUTED: "Purge carried out",
        STOP: "Run stopped",
        RESUME: "Run resumed",
        SLO_MEASURED: "Service level measured",
        EVIDENCE_ACKNOWLEDGED: "Evidence acknowledged",
        CHAIN_ANCHORED: "Audit chain anchored",
        VERDICT_A1_COMMIT: "First auditor verdict committed",
        REBASELINED: "Baseline rebuilt",
        AMENDMENT_PROPOSED: "Pattern amendment proposed",
        ROWS_REVIEWED: "Rows reviewed",
        EXTRACT_ABORTED: "Frozen copy aborted",
        CHAIN_TAIL_TORN: "Audit chain tail damaged",
        CELL_VALUE_VIEWED: "A cell value was viewed",
        RULEPACK_PROMOTED: "Rule pack promoted",
        CONFIG_CHANGED: "Configuration changed",
        ROLES_CHANGED: "Roles changed",
        MATERIALIZED: "Data written to the target",
        MATERIALIZE_KEY_REVEALED: "Write key revealed",
        EVIDENCE_EXPORTED: "Evidence exported",
        APPROVAL_WITHDRAWN: "Approval withdrawn",
        RUN_CREATED: "Run started",
        RUN_ABANDONED: "Run abandoned",
        JOB_CANCELLED: "Background job cancelled",
        PROJECT_CLOSED: "Project closed",
        SESSION_EXPIRED: "Session expired",
        WORKER_OOM: "Worker ran out of memory",
        DISK_FULL: "Disk full",
        EXTENSION_APPROVED: "Extension approved",
        PROJECT_CREATED: "Study registered",
        RUN_CLOSED: "Run closed",
        RUN_SUPERSEDED: "Run replaced by a corrective run",
        PROJECT_REOPENED: "Project reopened",
        CLOSE_ACT_SIGNED: "Close act signed",
        KEY_RECOVERED: "Key recovered",
        SIGNING_KEY_ROTATED: "Signing key rotated",
        DATA_KEY_ROTATED: "Data key rotated",
        LOAD_PAUSED: "Load paused",
        LOAD_RESUMED: "Load resumed",
        PURGE_CONFIRMED: "Purge confirmed",
        UNLOADED_ACCEPTED: "Unloaded material accepted",
        GO_NO_GO_RECORDED: "Go / no-go decision recorded",
        EXTERNAL_SIGNOFF_ATTACHED: "External sign-off attached",
        REMOVALS_DECIDED: "Removals decided",
        SOURCE_FINGERPRINT_CHECKED: "Source fingerprint checked",
        AMENDMENT_APPLIED: "Pattern amendment applied",
        LEDGER_RESET: "Ledger reset",
        BACKUP_TAKEN: "Backup taken",
        RESTORE_VERIFIED: "Restore verified",
        SIGNER_ENROLLED: "Signing key enrolled",
        STUDY_ENQUEUED: "Study queued",
        STUDY_STATE_CHANGED: "Study state changed",
        TEMPLATE_PROMOTED: "Mapping template promoted",
        PACKAGE_WRITTEN: "Load package written",
        AUDIT_ARCHIVED: "Audit trail archived",
        LOSS_REGISTER_SIGNED: "Loss register signed",
        BATCH_SIGNOFF_SESSION: "Batch sign-off session",
        DESIGN_CHANGE_PROPOSED: "Design change proposed",
        DESIGN_CHANGE_APPROVED: "Design change approved",
        DESIGN_CHANGE_APPLIED: "Design change applied",
        LINEAGE_CLOSED: "Lineage closed",

        // Reason codes (ReasonCode)
        DOMAIN_KNOWLEDGE: "Needs domain knowledge",
        REGULATORY: "Regulatory requirement",
        KEY_CONFLICT: "Two rows claim the same key",
        SUSPECT_EVIDENCE: "Evidence is doubtful",
        INTENTIONAL_DROP: "Dropped on purpose",
        AMBIGUOUS_FORMAT: "Format is ambiguous",
        TYPE_MISMATCH: "Value has the wrong type",
        LENGTH_EXCEEDED: "Value is too long",
        REQUIRED_MISSING: "A required value is missing",
        READ_ONLY_FIELD: "Target field is read-only",
        PICKLIST_VALUE_ABSENT: "Value not in the target picklist",
        LOOKUP_UNRESOLVED: "Lookup could not be resolved",
        MAPPING_SPEC_IMPORTED: "From the imported mapping specification",
        NO_TARGET_ITEM: "The target design has no item for it",
        CODELIST_CODE_UNKNOWN: "Code not in the target code list",
        DESIGN_GAP_TOO_LARGE: "Gap to the target design is too large",
        SPONSOR_DECLINED: "Declined by the sponsor",
        DUPLICATE_ROW: "An exact duplicate of another row",
        ENCODING_INVALID: "Text encoding is not valid",
        ORPHAN_REFERENCE: "Its parent record is not in the target",
        OUT_OF_RANGE: "Value is outside the allowed range",
        PARENT_REJECTED: "Its parent record was rejected",
        PARENT_QUARANTINED: "Its parent record is quarantined",
        HIERARCHY_INCOMPLETE: "Parent record hierarchy is incomplete",
        QUERY_NOT_TRANSFERABLE: "The query cannot be transferred",
        HASH_MISMATCH: "File fingerprint does not match",
        COVERAGE_BROKEN: "Not every value was accounted for",
        LINEAGE_BROKEN: "Lineage trail is broken",
        CONFORMANCE_BELOW_EXPECTED: "Conformance is below the expected level",
        SYSTEMATIC_COLUMN_FAILURE: "A whole column failed the same way",
        DATA_DEFECT_ISOLATED: "One isolated data defect",
        PLAN_INADEQUATE: "The mapping plan is not adequate",
        MANUAL_REVIEW_PREDICTION_MISMATCH: "Review differs from the predicted outcome",
        REJECTED_BY_DESTINATION: "Rejected by the target",
        PARTIAL_FAILURE: "Only part of the row was loaded",
        IDENTITY_MISMATCH: "Target identity does not match",
        PLAN_VERSION_STALE: "Mapping plan version is out of date",
        RATE_LIMITED: "Target rate limit reached",
        READBACK_MISMATCH: "Read back different",
        DEST_COLLISION: "Row already in the target",
        REF_UNRESOLVED_IN_V: "Referenced record not found in the target",
        CONTRACT_DRIFT: "Target design contract changed",
        CORRECTIVE_RELOAD: "Loaded again by a corrective run",
        PARENT_NOT_LOADED: "Parent not loaded",
        NATURAL_KEY_CHANGED: "Natural key changed",
        DEST_MODIFIED_SINCE_LOAD: "Target record changed since the load",
        RULE_EFFECT: "Changed by a signed rule",
        SLO_VIOLATION: "Service level exceeded",
        PRECONDITION_FAILED: "A condition for this step is not met",
        EXTRACT_MISMATCH: "Frozen copy does not match",
        CARRIED_FORWARD: "Carried forward from an earlier decision",
        STALE_EVIDENCE: "Evidence is out of date",
        STALE_MAPPING: "Mapping is out of date",
        CAPABILITY_DENIED: "Your account is not allowed to do this",
        SAME_ACTOR_BOTH_APPROVALS: "The same account gave both approvals",
        ENGINE_VERSION_MISMATCH: "Engine version does not match",
        PENDING_DECISION: "Waiting for a person to decide",

        // Row, source and load outcomes (FinalRowStatus, RowOutcome, SourceOutcome)
        LOADED_CREATED: "Created in the target",
        LOADED_UPDATED: "Updated in the target",
        LOADED_UNCHANGED: "Already equal in the target",
        HELD: "Held",
        DEST_REJECTED: "Rejected by the target",
        NOT_SENT: "Not sent",
        NOT_MAPPED: "No place in the target",
        ARCHIVED_ONLY: "Archived, not loaded",
        LOADED: "Loaded into the target",
        NO_INFORMATION: "No information to carry",
        PENDING: "Waiting for a person to decide",
        QUARANTINED: "Quarantined, waiting for a decision",
        MAPPED: "Mapped to the target",
        NEW_ITEM: "Target item added",

        // Plan operations (docs/21 §4)
        trim: "Remove edge spaces",
        map_enum: "Match a value in a code list",
        parse_date: "Read as a date",
        parse_timestamp: "Read as a timestamp",
        concat: "Join columns",
        cast: "Convert the type",
        null_map: "Empty or sentinel becomes empty",
        constant: "Set a constant value",
        normalize_unit: "Convert the unit",
        identity: "Keep the value as it is",

        // Dispositions (Disposition)
        mapped: "Direct copy to a target item",
        concatenated: "Columns joined into one target item",
        split: "Split into several target items",
        reference: "Reference to another form",
        json_parked: "Kept in a JSON or long-text field",
        dropped: "Dropped, with a reason",
        deferred: "Waiting for a decision",
        value_set_extension: "Extends the target value set",
        multiplexed: "One row becomes several",

        // Decision actions (OverrideAction, InterventionAction) and the
        // column actions the recorded decisions use
        ACCEPT: "Accepted",
        REJECT: "Rejected",
        REPLACE_TARGET: "Target value replaced",
        CHANGE_OPS: "Target operation changed",
        MARK_DROPPED: "Marked as dropped",
        DEFER: "Deferred to a decision",
        MARK_QUARANTINE: "Marked as quarantined",
        MAP_NULL: "Mapped to empty",
        MAP_SENTINEL: "Mapped to a placeholder value",
        REJECT_BLOCK: "Whole block rejected",
        CORRECT: "Corrected",
        QUARANTINE: "Quarantined",
        RELEASE_QUARANTINE: "Released from quarantine",
        FORCE_TRANCHE: "Forced into another work package",
        REOPEN: "Reopened",
        SKIP: "Skipped, not sent",
        BLOCK: "Blocked",
        MAP: "Mapped to the target",
        APPROVED: "Approved",

        // Triage classes (TriageClass) and did-not-occur reasons
        EMPTY: "Empty",
        REDUNDANT: "Redundant",
        TECHNICAL: "Technical",
        CLINICAL: "Clinical",
        MISSED: "Missed",

        // Mapping and triage statuses
        AUTO_APPROVED: "Automatic",
        NEEDS_REVIEW: "Flagged for a person",
        PROPOSED: "Proposed",
        REJECTED: "Rejected",
        BLOCKED: "Blocked",
        NONE: "None",
        CURRENT: "Current",
        STALE: "Out of date",
        RESOLVED: "Resolved",
        UNRESOLVED_FLAGGED: "Unresolved, flagged",

        // Stages and states (StudyState, RunState, ProjectState, history acts)
        CREATED: "Run created",
        PLANNED: "Mapping plan proposed",
        TRANSFORMED: "Transformed",
        CHECKED: "Checked against the design",
        LOADED: "Load package written",
        VERIFIED: "Read back and verified",
        REPORTED: "Report signed",
        INTAKE: "Intake",
        PROFILED: "Profiled",
        SIGNED_OFF_1: "Sign-off 1 signed",
        SIGNOFF_1: "Sign-off 1: plan approved",
        SIGNED_OFF_2: "Sign-off 2 signed",
        SIGNOFF_2: "Sign-off 2: load approved",
        REHEARSED: "Rehearsed",
        CUTOVER: "Cutover recorded",
        RECONCILED: "Reconciled",
        CLOSED: "Closed",
        ACTIVE: "Active",
        ABANDONED: "Abandoned",
        SUPERSEDED: "Replaced",
        OPEN: "Open",

        // Capabilities (Capability)
        EXTRACT: "Take the frozen copy",
        PLAN_PROPOSE: "Propose the mapping plan",
        RUN: "Run the steps",
        BENCH: "Run measurements",
        DECIDE: "Record decisions",
        ARBITRATE: "Settle auditor differences",
        APPROVE_GATE2: "Approve the mapping plan",
        APPROVE_GATE4: "Approve the load",
        LOAD: "Write to the simulated vault (vaultsim)",
        PURGE: "Purge a study",
        KEY_ROTATE: "Rotate a study data key",
        BACKUP: "Back up and restore the data root",
        PURGE_DEST: "Purge the target",
        OVERRIDE_MAPPING: "Override a mapping",
        AUDIT_VERIFY: "Write to and read back the simulated vault (vaultsim)",
        REPORT: "Write the final report",
        BOARD: "See the studies",
        INTERVENE: "Decide a single row",
        RULEPACK_PROMOTE: "Promote a rule pack",
        CONTRACT_REBASELINE: "Re-baseline the target contract",
        MATERIALIZE: "Write data to the target",
        CONFIG_CHANGE: "Change the study configuration",
        ROLES_ADMIN: "Manage roles",
        READ_PHI: "View cell values",
        APPROVE_EXTENSION: "Approve an extension",
        APPROVE_CLOSE: "Sign the close act",
        PURGE_TEST: "Purge the test environment",
        MATERIALIZE_KEY: "Use the write key",
        REOPEN_PROJECT: "Reopen a closed study",
        ACCEPT_UNLOADED: "Accept unloaded material",
        APPROVE_CUTOVER: "Record the go / no-go decision",
        ATTACH_SIGNOFF: "Attach an external sign-off",
        PROMOTE_TEMPLATE: "Promote a mapping template",
        PORTFOLIO_ADMIN: "Administer studies",
        APPROVE_DESIGN_CHANGE: "Approve a design change",

        // Kinds of evidence that sign-off 1 requires acknowledged
        date_column: "Date column",
        required_item: "Required item",

        // Other codes shown by the recorded runs and the interface
        PASS: "Pass",
        FAIL: "Fail",
        OK: "OK",
        DEFERRED: "Deferred",
        GO: "Go",
        NO_GO: "No-go",
        "dev_unsigned": "Unsigned development build",
        date_policy: "Date policy",
        normalize_unit: "Normalize units",
        rows_reviewed: "Rows reviewed by a person",
        sponsor_declined: "Sponsor declined",
        template_exclusion: "Excluded by the template",
        triage: "Triage decision",
    };

    const ROW_STATUS = {
        LOADED_CREATED: [CODES.LOADED_CREATED, "ok"],
        LOADED_UPDATED: [CODES.LOADED_UPDATED, "ok"],
        LOADED_UNCHANGED: [CODES.LOADED_UNCHANGED, "ok"],
        ARCHIVED_ONLY: [CODES.ARCHIVED_ONLY, "info"],
        NOT_SENT: [CODES.NOT_SENT, "warn"],
        HELD: [CODES.HELD, "warn"],
        DEST_REJECTED: [CODES.DEST_REJECTED, "bad"],
        NOT_MAPPED: [CODES.NOT_MAPPED, "info"],
    };

    const CATEGORIES = {
        data_item: "Data columns", data_row: "Data rows", query: "Queries",
        attribute: "Subject attributes", signature: "Signatures", audit_trail: "Audit trail entries",
    };

    const pretty = (key) => key.replace(/_/g, " ").replace(/^\w/, (c) => c.toUpperCase());
    const count = (key) => COUNTS[key] || pretty(key);
    const pair = (text) => String(text).replace("->", " → ");

    // A gate key of the audit trail: GATE_5_5_POST_LOAD_RECONCILIATION reads
    // "GATE 5.5 — post-load reconciliation"; a missing gate is an em dash.
    const gate = (key) => {
        if (key === null || key === undefined || key === "") return "—";
        const text = String(key);
        const m = /^GATE_(\d+)(?:_(\d+))?(?:_(.+))?$/i.exec(text);
        if (!m) return text.replace(/_/g, " ");
        const number = m[1] + (m[2] ? "." + m[2] : "");
        const rest = (m[3] || "").toLowerCase().split("_").filter(Boolean).join(" ")
            .replace(/\bpost load\b/g, "post-load").replace(/\bpre load\b/g, "pre-load");
        return "GATE " + number + (rest ? " — " + rest : "");
    };

    // Plain English for any engine code. A code without an entry falls back to
    // Title Case with underscores turned into spaces; a gate key reads
    // "GATE 4.5 — rehearsal". Never empty.
    const plain = (code) => {
        if (code === null || code === undefined) return "—";
        const text = String(code).trim();
        if (!text) return "—";
        if (Object.prototype.hasOwnProperty.call(CODES, text)) return CODES[text];
        if (/^GATE_/i.test(text)) return gate(text);
        if (text.includes("_")) {
            return text.split("_").filter(Boolean)
                .map((w) => /^\d+$/.test(w) ? w : w.charAt(0).toUpperCase() + w.slice(1).toLowerCase())
                .join(" ");
        }
        return text;
    };

    // Engine prose now carries the screens' own words ("the load package is
    // written", "the readback from the simulated vault (vaultsim)"), so no
    // rewrite is needed for current runs. Only the two notes frozen in old
    // recordings (recording/recording.js, kept unchanged for evidence) still
    // say "production"; they are mapped to the current sentences here.
    const OLD_NOTES = [
        ["the production package is written and handed to the loader",
            "the load package is written"],
        ["the production readback closes and the lineage A -> B -> V has no unexplained cell",
            "the readback from the simulated vault (vaultsim) closes and the lineage A -> B -> V has no unexplained cell"],
    ];
    const oldNotes = (text) => OLD_NOTES.reduce(
        (out, pair) => out.split(pair[0]).join(pair[1]), text);

    // Engine prose (notes, explanations) that embeds a code: every code-like
    // token becomes its plain label, softened to lower case mid-sentence.
    const CODE_TOKEN = /\b[A-Z][A-Z0-9]*_[A-Z0-9_]+\b/g;
    const prose = (text) => {
        if (text === null || text === undefined) return "";
        const labelled = String(text).replace(CODE_TOKEN, (token, offset, whole) => {
            const label = plain(token);
            if (label === token) return token;
            const before = offset > 0 ? whole.slice(0, offset) : "";
            const startsSentence = !before || /(?:^|[.!?]\s+|\n\s*)$/.test(before);
            if (startsSentence || /^[A-Z]{2,}/.test(label)) return label;
            return label.charAt(0).toLowerCase() + label.slice(1);
        });
        return oldNotes(labelled);
    };

    // The codes embedded in a text, for the mono copy Technical shows.
    const embeddedCodes = (text) => {
        const found = String(text === null || text === undefined ? "" : text).match(CODE_TOKEN) || [];
        return [...new Set(found)];
    };

    // Backwards-compatible name used by the loss register: the dictionary holds
    // every reason code.
    const REASONS = CODES;

    C.labels = {
        COUNTS, MUST_BE_ZERO, HEADLINE, ROW_STATUS, REASONS, CATEGORIES,
        count, pretty, pair, gate, plain, prose, embeddedCodes, CODES,
    };
})(window.CRUCIBLE);
