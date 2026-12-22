//! Development tool: the peak memory of GATE 3 over a study set (I-5).
//!
//! Runs the same sequence the engine host runs at GATE 3 over a set of
//! `testdata/` — extract (once; reused from the scratch folder on later runs),
//! plan from the template, the event table, the transform of every pair with
//! all outcomes held, the JSON of the sealed B and its encryption — and prints
//! the working set and peak working set after each phase.
//!
//! ```text
//! cargo run --release -p crucible-pipeline --example gate3_memory -- C_massive
//! ```
//!
//! The figures are those of a separate process: the host test adds its own
//! comparison data.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::config::{Semantics, SourceDecl};
use crucible_core::hash::TEST_KEY;
use crucible_core::taxonomy::SourceProfile;
use crucible_pipeline::extract::{extract_generic_odm_package, ExtractRequest};
use crucible_pipeline::gate2::build::{self, BuildRequest};
use crucible_pipeline::gate2::design_sink;
use crucible_pipeline::gate2::template;
use crucible_pipeline::gate3::events;
use crucible_pipeline::gate3::transform::{self, TransformRequest};
use crucible_pipeline::plan::compile::{compile, Approvals};
use crucible_pipeline::plan::model::PlanInputs;
use crucible_pipeline::plan::view;
use crucible_pipeline::transform::ops::Tables;
use crucible_pipeline::transform::rulepack::Rulepack;

#[cfg(windows)]
mod memory {
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut core::ffi::c_void,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    /// `(working set, peak working set, private bytes)` in MiB.
    pub fn snapshot() -> (f64, f64, f64) {
        let mut counters = ProcessMemoryCounters {
            cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
            ..Default::default()
        };
        unsafe {
            K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb);
        }
        let mib = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
        (
            mib(counters.working_set_size),
            mib(counters.peak_working_set_size),
            mib(counters.pagefile_usage),
        )
    }
}

#[cfg(not(windows))]
mod memory {
    pub fn snapshot() -> (f64, f64, f64) {
        (0.0, 0.0, 0.0)
    }
}

fn report(what: &str, started: std::time::Instant) {
    let (working, peak, private) = memory::snapshot();
    println!(
        "[{:>7.1} s] {:<34} working {working:>8.1} MiB  peak {peak:>8.1} MiB  private {private:>8.1} MiB",
        started.elapsed().as_secs_f64(),
        what
    );
}

/// The scripted decisions of a set (`decisions.json`), as the host records
/// them: the same host-method parameters the engine test harness builds
/// (`test_run_from_host.rs`), deserialised into the typed decisions.
fn scripted_decisions(path: &Path) -> crucible_pipeline::decisions::Decisions {
    use crucible_pipeline::decisions::{
        Amendment, ColumnDecision, Decisions, DidNotOccurRule, Policy, RowDecision,
    };
    let text = std::fs::read_to_string(path).expect("the scripted decisions");
    let value: serde_json::Value = serde_json::from_str(&text).expect("the decisions parse");
    let mut decisions = Decisions::default();
    for decision in value["decisions"].as_array().into_iter().flatten() {
        let kind = decision["kind"].as_str().unwrap_or_default();
        match kind {
            "plan" if decision["decision"] == serde_json::json!("did_not_occur") => {
                let rule: DidNotOccurRule = serde_json::from_value(serde_json::json!({
                    "scope": decision["scope"],
                    "reason": decision["reason"],
                }))
                .expect("the did-not-occur rule");
                decisions.did_not_occur_rule = Some(rule);
            }
            "policy" => {
                let policy: Policy = serde_json::from_value(serde_json::json!({
                    "id": decision["id"],
                    "kind": "date_policy",
                    "scope": decision["scope"],
                    "rule": decision["op"],
                    "role": decision["role"],
                }))
                .expect("a date policy");
                decisions
                    .policies
                    .retain(|existing| existing.id != policy.id);
                decisions.policies.push(policy);
            }
            "amendment" if decision["op"] == serde_json::json!("assign_unscheduled") => {
                let mut operation = decision["params"].as_object().cloned().unwrap_or_default();
                operation.insert("op".to_string(), serde_json::json!("assign_unscheduled"));
                let policy: Policy = serde_json::from_value(serde_json::json!({
                    "id": decision["id"],
                    "kind": "CHANGE_OPS",
                    "pattern": decision["scope"]["reason_code"],
                    "scope": { "dataset": decision["scope"]["dataset"] },
                    "operation": serde_json::Value::Object(operation),
                    "role": decision["role"],
                }))
                .expect("the unscheduled policy");
                decisions
                    .policies
                    .retain(|existing| existing.id != policy.id);
                decisions.policies.push(policy);
            }
            "amendment" => {
                let profile = decision["profile"].as_str().unwrap_or_default();
                let (before, after) = profile.split_once(" -> ").unwrap_or((profile, profile));
                let amendment: Amendment = serde_json::from_value(serde_json::json!({
                    "id": decision["id"],
                    "action": decision["decision"],
                    "kind": decision["op"],
                    "scope": decision["scope"],
                    "profile_before": before,
                    "profile_after": after,
                    "role": decision["role"],
                }))
                .expect("an amendment");
                decisions
                    .amendments
                    .retain(|existing| existing.id != amendment.id);
                decisions.amendments.push(amendment);
            }
            "review-rows" => {
                for row in decision["rows"].as_array().into_iter().flatten() {
                    if row["decision"] != serde_json::json!("CORRECT") {
                        continue;
                    }
                    let row_decision: RowDecision = serde_json::from_value(serde_json::json!({
                        "dataset": row["dataset"],
                        "xpt_row": row["xpt_row"],
                        "action": "CORRECT",
                        "value": { "event": row["corrected"]["event"] },
                        "record_id": row["record_id"],
                        "subject": row["subject"],
                        "reason_code": decision["reason_code"],
                    }))
                    .expect("a corrected row");
                    decisions.row_decisions.retain(|existing| {
                        !(existing.dataset == row_decision.dataset
                            && existing.xpt_row == row_decision.xpt_row
                            && existing.form == row_decision.form)
                    });
                    decisions.row_decisions.push(row_decision);
                }
            }
            "column" => {
                let column: ColumnDecision = serde_json::from_value(serde_json::json!({
                    "dataset": "DM",
                    "column": "AGE",
                    "reason_code": decision["decision"],
                    "triage": decision["triage"],
                    "action": decision["decision"],
                }))
                .expect("a column decision");
                decisions.column_decisions.retain(|existing| {
                    !(existing.dataset == column.dataset && existing.column == column.column)
                });
                decisions.column_decisions.push(column);
            }
            _ => {}
        }
    }
    for triage in value["triage"].as_array().into_iter().flatten() {
        let column: ColumnDecision = serde_json::from_value(serde_json::json!({
            "dataset": triage["dataset"],
            "column": triage["column"],
            "reason_code": "NO_TARGET_ITEM",
            "triage": triage["triage_class"],
            "source_outcome": "NO_INFORMATION",
            "action": "INTENTIONAL_DROP",
        }))
        .expect("a triaged column");
        decisions.column_decisions.retain(|existing| {
            !(existing.dataset == column.dataset && existing.column == column.column)
        });
        decisions.column_decisions.push(column);
    }
    decisions
}

/// Feeds every byte written through it to a BLAKE3 hasher.
struct HashWriter<'a, W: std::io::Write + ?Sized> {
    inner: &'a mut W,
    hasher: &'a mut crucible_core::hash::PlainHasher,
}

impl<W: std::io::Write + ?Sized> std::io::Write for HashWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write_all(buf)?;
        self.hasher.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let set_name = args.get(1).cloned().unwrap_or_else(|| "C_massive".into());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let set = root.join("testdata").join(&set_name);
    let scratch = std::env::temp_dir().join(format!("crucible-gate3-memory-{set_name}"));
    std::fs::create_dir_all(&scratch).unwrap();
    let started = std::time::Instant::now();
    report("start", started);

    // GATE 1: reused from the scratch folder when it is already there.
    let existing = std::fs::read_dir(scratch.join("extracts"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join("manifest.json").exists());
    let (directory, manifest) = match existing {
        Some(directory) => {
            let bytes = std::fs::read(directory.join("manifest.json")).unwrap();
            let manifest: crucible_pipeline::extract::ExtractManifest =
                serde_json::from_slice(&bytes).unwrap();
            // The profile tables of the extract are encrypted at rest: the
            // data key has to be registered, as the host does for a project.
            crucible_pipeline::atrest::register_key(
                &directory,
                &crucible_core::age::Identity::parse(
                    "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33",
                )
                .unwrap(),
            );
            println!("extract reused: {}", directory.display());
            (directory, manifest)
        }
        None => {
            let outcome = extract_generic_odm_package(
                &set.join("source"),
                &SourceDecl::default(),
                &ExtractRequest {
                    project_id: "prj_memory".to_string(),
                    profile: SourceProfile::GenericOdm,
                    declaration: SourceDecl::default(),
                    rows_per_block: 1_000_000,
                    key: TEST_KEY,
                    data_key: crucible_core::age::Identity::parse(
                        "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33",
                    )
                    .unwrap(),
                    engine_version: "0.1.0".to_string(),
                    unicode_version: crucible_core::canonical::UNICODE_VERSION.to_string(),
                    extracts_dir: scratch.join("extracts"),
                    tmp_dir: scratch.join("tmp").join("job_1"),
                    run_bytes: 8 << 20,
                    profile_mem_bytes: 16 << 20,
                    max_bytes_per_block: 256 << 20,
                },
            )
            .expect("GATE 1 extracts");
            (outcome.directory, outcome.manifest)
        }
    };
    report("after the extract", started);

    // The design of the target, with the design changes of the set applied.
    let mut design =
        crucible_load::cde::read_cde_file(&root.join("testdata/V_vault/cde.json")).unwrap();
    let mut applied = std::collections::BTreeSet::new();
    let mut changes: Vec<PathBuf> = std::fs::read_dir(set.join("design_changes"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
                .collect()
        })
        .unwrap_or_default();
    changes.sort();
    for path in &changes {
        let request: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        match design_sink::apply_request(&mut design, &request, &applied) {
            Ok(summary) => {
                println!("  design change applied: {}", summary.change_id);
                applied.insert(summary.change_id.clone());
            }
            Err(error) => println!(
                "  design change NOT applied ({}): {error:?}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
        }
    }
    report("after the design", started);

    // GATE 2: the plan from the template.
    let template_path = "template/mapping_template.json";
    let mut template = template::load(&set.join(template_path)).expect("the template loads");
    let rulepack = match Rulepack::load(&set.join("rulepack")) {
        Ok(rulepack) => rulepack,
        Err(_) => {
            let seed = set.join("template").join("rulepack_seed.json");
            let work = scratch.join("rulepack-from-seed");
            crucible_pipeline::transform::seed::expand(&seed, &work).expect("the seed expands");
            Rulepack::load(&work).expect("the expanded rulepack loads")
        }
    };
    template.bind(&rulepack);
    // The columns the template excludes as `INTENTIONAL_DROP` (C_massive's
    // DM.AGE): GATE 2 is given them and the contract view marks their
    // same-named item derived (D-209).
    let mut dropped_sources: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for exclusion in &template.not_mapped {
        if exclusion.reason_code == crucible_core::taxonomy::ReasonCode::IntentionalDrop {
            dropped_sources.insert(format!("{}.{}", exclusion.dataset, exclusion.column));
        }
    }
    let semantics = Semantics::default();
    let built = build::build(
        &directory,
        &manifest,
        &design,
        &rulepack,
        Some(&template),
        &semantics,
        &BuildRequest {
            plan_id: "plan_1".to_string(),
            plan_version: 1,
            parents: Vec::new(),
            inputs: PlanInputs {
                extract_hash: manifest.extract_hash.clone(),
                contract_hash: "b3:contract".to_string(),
                contract_full_hash: "b3:contract-full".to_string(),
                v_sample_hash: None,
                v_lookup_hash: None,
                rulepack_hash: "b3:rulepack".to_string(),
                config_hash: "b3:config".to_string(),
            },
            source_zone: "UTC".to_string(),
            dropped_sources: dropped_sources.clone(),
            policies: std::collections::BTreeMap::new(),
        },
    )
    .expect("GATE 2 builds");
    report("after GATE 2 (the plan)", started);

    let contract = view::view_with_dropped(&design, &dropped_sources);
    let mut tables = Tables {
        enums: template.enums_with(&rulepack.enums),
        parents_in_b: BTreeMap::new(),
        v_lookup: BTreeMap::new(),
    };
    let bindings_path = set.join("template").join("study_bindings.json");
    let mut site_zones: BTreeMap<String, String> = BTreeMap::new();
    if bindings_path.exists() {
        for (name, table) in template::study_binding_tables(&bindings_path).unwrap() {
            tables.enums.insert(name, table);
        }
        site_zones = template::site_zones_of(&bindings_path).unwrap();
    }
    // The site table the study declares (`[study].sites`): the target's, then
    // the set's own when it has one.
    for path in [
        root.join("testdata/V_vault/sites.csv"),
        set.join("sites.csv"),
    ] {
        if !path.exists() {
            continue;
        }
        for (site, zone) in crucible_core::sites::read_site_table(&path)
            .expect("the site table loads")
            .zones()
        {
            site_zones.entry(site).or_insert(zone);
        }
    }
    for (name, table) in &built.enum_bindings {
        tables.enums.insert(name.clone(), table.clone());
    }
    let compiled = compile(
        &built.plan,
        &contract,
        &rulepack,
        &tables,
        &semantics,
        &Approvals::default(),
    )
    .expect("the plan compiles");
    report("after compile", started);

    let decisions = scripted_decisions(&set.join("decisions.json"));
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(&site_zones),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: Some(&decisions),
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let mut events_unscheduled = events::build_event_table(&request).expect("the events are built");
    events::apply_declarations(&request, &mut events_unscheduled);
    events::apply_unscheduled(&request, &mut events_unscheduled).expect("unscheduled");
    report("after the event table", started);
    println!("  events: {}", events_unscheduled.all().len());

    let request = TransformRequest {
        decisions: Some(&decisions),
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: Some(&site_zones),
            row_site: None,
        },
        events: Some(&events_unscheduled),
    };

    let mut outcomes = Vec::new();
    let mut total_rows = 0u64;
    let mut total_cells = 0u64;
    // As the engine does it: each object is transformed once and its outcomes
    // handed out in the order of the compiled plan.
    let mut pending: BTreeMap<String, transform::PairOutcome> = BTreeMap::new();
    let mut transformed: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for pair_name in &compiled.order {
        let pair_started = std::time::Instant::now();
        let target = compiled.pair(pair_name).expect("a pair").target.clone();
        if transformed.insert(target.clone()) {
            for outcome in transform::transform_object(&request, &target).expect("transform") {
                pending.insert(outcome.pair.clone(), outcome);
            }
        }
        let outcome = pending.remove(pair_name).expect("an outcome");
        total_rows += outcome.rows.len() as u64;
        total_cells += outcome.totals.b_cells;
        println!(
            "  pair {pair_name:<16} rows={:<8} cells={:<9} held={:<5} in {:.1} s",
            outcome.rows.len(),
            outcome.totals.b_cells,
            outcome.held.len(),
            pair_started.elapsed().as_secs_f64()
        );
        for held in outcome.held.iter().take(2) {
            println!(
                "      held row {}: {:?}",
                held.row_ordinal,
                held.defects
                    .iter()
                    .map(|defect| format!(
                        "{}:{}:{:?}",
                        defect.column, defect.target, defect.reason
                    ))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(first) = outcome.rows.first() {
            let items: usize = outcome.rows.iter().map(|row| row.items.len()).sum();
            let shadow: usize = outcome.rows.iter().map(|row| row.shadow.len()).sum();
            println!(
                "      items/row {:.1}  shadow/row {:.1}  (first row: {} items, {} shadow)  size_of BRow {}",
                items as f64 / outcome.rows.len().max(1) as f64,
                shadow as f64 / outcome.rows.len().max(1) as f64,
                first.items.len(),
                first.shadow.len(),
                std::mem::size_of::<crucible_pipeline::gate3::transform::BRow>()
            );
        }
        outcomes.push(outcome);
        report("after a pair", started);
    }
    println!("TOTAL rows={total_rows} cells={total_cells}");

    // The sealing path of the engine: the outcomes serialised straight into an
    // age stream on disk, hashed as they pass, and the buffers dropped.
    let recipient = crucible_core::age::Identity::parse(
        "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33",
    )
    .unwrap();
    let scratch_root = std::env::temp_dir().join("crucible-gate3-memory-seal");
    std::fs::create_dir_all(&scratch_root).unwrap();
    crucible_pipeline::atrest::register_key(&scratch_root, &recipient);
    let seal_started = std::time::Instant::now();
    let mut hasher = crucible_core::hash::PlainHasher::new();
    let written = crucible_pipeline::atrest::write_atrest_streaming(
        &scratch_root.join("outcomes.json"),
        |out| {
            let mut hashing = HashWriter {
                inner: out,
                hasher: &mut hasher,
            };
            serde_json::to_writer(&mut hashing, &outcomes).map_err(|error| {
                crucible_core::error::CrucibleError::new(crucible_core::error::ErrorCode::Io)
                    .with_address(format!("the outcomes do not serialise: {error}"))
            })
        },
    )
    .expect("the outcomes are sealed");
    let digest = hasher.finish().to_b3();
    report("after streaming the seal", started);
    println!(
        "  sealed {} in {:.1} s, plaintext digest {}",
        written.display(),
        seal_started.elapsed().as_secs_f64(),
        digest
    );
    let _ = std::fs::remove_file(&written);
    drop(outcomes);
    report("after dropping the outcomes", started);
}
