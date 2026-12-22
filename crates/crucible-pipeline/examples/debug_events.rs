//! Diagnostic: the event table of a set, against the oracle's figures.
//!
//! ```text
//! cargo run -p crucible-pipeline --example debug_events -- testdata/A_control template/mapping_template.json
//! ```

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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let set = PathBuf::from(
        args.get(1)
            .cloned()
            .unwrap_or_else(|| "testdata/A_control".into()),
    );
    let template_path = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "template/mapping_template.json".into());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let scratch = std::env::temp_dir().join("crucible-debug-events");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();

    let mut design = crucible_load::cde::read_cde_file(&root.join("testdata/V_vault/cde.json"))
        .expect("the design loads");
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
        if let Ok(summary) = design_sink::apply_request(&mut design, &request, &applied) {
            applied.insert(summary.change_id.clone());
        }
    }

    let outcome = extract_generic_odm_package(
        &set.join("source"),
        &SourceDecl::default(),
        &ExtractRequest {
            project_id: "prj_debug".to_string(),
            profile: SourceProfile::GenericOdm,
            declaration: SourceDecl::default(),
            rows_per_block: 1_000_000,
            key: TEST_KEY,
            data_key: crucible_core::age::Identity::parse(
                "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33",
            )
            .expect("the test data key parses"),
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
    let directory = outcome.directory.clone();
    let manifest = outcome.manifest.clone();

    let mut template = template::load(&set.join(&template_path)).expect("the template loads");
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
            dropped_sources: std::collections::BTreeSet::new(),
            policies: std::collections::BTreeMap::new(),
        },
    )
    .expect("GATE 2 builds");
    println!("EVENT SOURCES: {}", built.plan.event_sources.len());
    for source in &built.plan.event_sources {
        println!(
            "  {} dataset={:?} when={:?} date={:?} legacy={:?}",
            source.pair,
            source.dataset,
            source.when,
            source
                .event_date
                .as_ref()
                .map(|date| (date.source.clone(), date.filter.clone())),
            source.legacy_identity
        );
    }
    for warning in &built.warnings {
        println!("  WARNING {warning}");
    }
    println!(
        "PLAN objects: {:?}",
        built
            .plan
            .objects
            .iter()
            .map(|object| object.target.clone())
            .collect::<Vec<_>>()
    );
    for object in &built.plan.objects {
        if object.target != "VS" {
            continue;
        }
        for pair in &object.pairs {
            println!("PAIR {} columns:", pair.pair);
            for column in &pair.columns {
                println!(
                    "    {} src={:?} target={} template={:?} ops={:?}",
                    column.mapping_id,
                    column.source,
                    column.target,
                    column
                        .template
                        .as_ref()
                        .map(|reference| reference.entry.clone()),
                    column.ops.iter().map(|op| op.name()).collect::<Vec<_>>()
                );
            }
        }
    }
    println!("TEMPLATE entries for VS:");
    for entry in template
        .entries
        .iter()
        .filter(|entry| entry.source.dataset == "VS")
    {
        println!(
            "    {} targets={:?} unit={:?}",
            entry.entry,
            entry
                .targets
                .iter()
                .map(|t| t.item.clone())
                .collect::<Vec<_>>(),
            entry.unit.is_some()
        );
    }

    let contract = view::view_of(&design);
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

    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: None,
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let table = events::build_event_table(&request).expect("the events are built");
    let all = table.all();
    println!("EVENTS total={}", all.len());
    let mut by_group: BTreeMap<String, usize> = BTreeMap::new();
    let mut with_date = 0usize;
    for instance in &all {
        *by_group.entry(instance.event_group.clone()).or_insert(0) += 1;
        if instance.event_date.is_some() {
            with_date += 1;
        }
    }
    println!("  by group: {by_group:?}");
    println!("  with a date: {with_date}");
    println!("  fed groups: {:?}", table.fed_groups);
    println!("  defects: {}", table.defects.len());
    for defect in table.defects.iter().take(5) {
        println!(
            "    {} row {} {:?} {}",
            defect.source, defect.row_ordinal, defect.reason, defect.detail
        );
    }

    let request = TransformRequest {
        decisions: None,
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
        events: Some(&table),
    };
    let mut total_rows = 0u64;
    let mut total_items = 0u64;
    let mut total_held = 0u64;
    let mut all_outcomes = Vec::new();
    println!("PAIRS:");
    for pair_name in &compiled.order {
        let outcome = transform::transform_pair(&request, pair_name)
            .unwrap_or_else(|error| panic!("{pair_name}: {error:?}"));
        all_outcomes.push(outcome.clone());
        let outcome = &all_outcomes[all_outcomes.len() - 1];
        let items: u64 = outcome.rows.iter().map(|row| row.items.len() as u64).sum();
        let units: u64 = outcome
            .rows
            .iter()
            .map(|row| {
                row.items
                    .keys()
                    .filter(|key| key.ends_with(":unit"))
                    .count() as u64
            })
            .sum();
        println!(
            "  {:<12} rows={:<7} items={:<8} values={:<8} units={:<7} held={:<5} profiles={:?}",
            pair_name,
            outcome.rows.len(),
            items,
            items - units,
            units,
            outcome.held.len(),
            outcome.by_profile
        );
        total_rows += outcome.rows.len() as u64;
        total_items += items - units;
        total_held += outcome.held.len() as u64;
        for held in outcome.held.iter().take(3) {
            println!("      HELD row {} {:?}", held.row_ordinal, held.defects);
        }
    }
    println!("TOTAL rows={total_rows} items={total_items} held={total_held}");
    if let Some(outcome) = all_outcomes
        .iter()
        .find(|outcome| outcome.pair.starts_with("VS"))
    {
        let mut by_item: BTreeMap<String, u64> = BTreeMap::new();
        for row in &outcome.rows {
            for key in row.items.keys() {
                *by_item.entry(key.to_string()).or_insert(0) += 1;
            }
        }
        println!("VS items: {by_item:?}");
    }
}
