//! Test 97 (Phase 3 half): GATE 2 proposes from the template first and scores
//! only what it does not cover (docs/15 §4, docs/04 §2.17.2, H-227).
//!
//! This file covers the **reading** half: the three generated templates of
//! `testdata/` are read, bound to their study and classified into the four diff
//! groups of docs/13 §11.2. The proposal half lives in
//! `tests/test_gate2_propose.rs`, which needs a regenerated `source/`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_pipeline::gate2::template::{self, MappingTemplate, TemplateShape};
use crucible_pipeline::transform::rulepack::Rulepack;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

use std::path::PathBuf;

fn read(relative: &str) -> MappingTemplate {
    let path = repo().join(relative);
    template::load(&path).unwrap_or_else(|error| {
        panic!(
            "{relative} must be readable: {:?}",
            error.address.unwrap_or_default()
        )
    })
}

/// Reads a template and binds it to the rulepack of its set, when the set has
/// one. A set whose template declares only a `rulepack_seed` has no rulepack
/// directory; the binding then runs against an empty rulepack and every
/// `rulepack` step stays not applicable.
fn bound(set: &str, template_path: &str) -> MappingTemplate {
    let mut template = read(template_path);
    let rulepack_dir = repo().join("testdata").join(set).join("rulepack");
    let rulepack = if rulepack_dir.exists() {
        Rulepack::load(&rulepack_dir).unwrap_or_else(|error| {
            panic!(
                "the rulepack of {set} must load: {:?}",
                error.address.unwrap_or_default()
            )
        })
    } else {
        Rulepack::default()
    };
    template.bind(&rulepack);
    template
}

#[test]
fn the_b_poor_template_is_read_in_the_docs13_shape() {
    let template = bound("B_poor", "testdata/B_poor/template/b_poor_generic_odm.json");
    assert_eq!(template.shape, Some(TemplateShape::Docs13));
    assert_eq!(template.source_profile, "generic_odm");
    assert_eq!(template.rulepack.as_deref(), Some("b_poor@1"));
    assert_eq!(template.form_set, vec!["xp301-v-vault".to_string()]);
    // The closed technical list of H-255.
    for name in [
        "LSTCHGDT", "LSTCHGBY", "FRMSTAT", "SIGNFL", "LOCKFL", "RECORDID", "ACCSNUM",
    ] {
        assert!(
            template
                .source_profile_technical_list
                .iter()
                .any(|entry| entry == name),
            "the technical list must contain {name}"
        );
    }
    // Every dataset of the structure is bound to a form or to the event.
    for dataset in ["DM", "SV", "VS", "LB", "LBLOC", "AE", "CM", "SC"] {
        assert!(
            template.structure_of(dataset).is_some(),
            "the structure must declare {dataset}"
        );
    }
    // LB and LBLOC feed the same form: an `object_union` (docs/04 §2.2).
    assert_eq!(
        template.structure_of("LB").and_then(|s| s.form_name()),
        Some("LB")
    );
    assert_eq!(
        template.structure_of("LBLOC").and_then(|s| s.form_name()),
        Some("LB")
    );
    assert_eq!(
        template
            .structure_of("LBLOC")
            .and_then(|s| s.union_tag.as_deref()),
        Some("LBLOC")
    );
    // The entries are bound to a dataset and a target item.
    assert!(!template.entries.is_empty());
    for entry in &template.entries {
        // A constant mapping names no source column; every other entry does.
        if !entry.source.constant {
            assert!(
                !entry.source.dataset.is_empty(),
                "entry {} names its dataset",
                entry.entry
            );
            assert!(
                entry.source.first_column().is_some(),
                "entry {} names at least one source column",
                entry.entry
            );
        }
        let target = entry.target().expect("an entry names a target");
        assert!(!target.form.is_empty());
        assert!(!target.item.is_empty());
        assert!(!entry.ops.is_empty(), "an entry declares its operations");
    }
    // The unit components are kept apart: they are not column mappings.
    assert!(
        !template.unit_components.is_empty(),
        "B_poor declares constant unit components"
    );
    for entry in &template.unit_components {
        if entry.source.constant {
            assert!(
                matches!(
                    entry.ops.as_slice(),
                    [crucible_pipeline::transform::ops::Op::Constant { .. }]
                ),
                "a constant unit component is a single constant operation"
            );
        } else {
            assert!(
                entry.source.first_column().is_some(),
                "a derived unit component names its source column"
            );
        }
    }
}

#[test]
fn the_a_control_template_is_read_in_the_docs20_shape() {
    let template = bound(
        "A_control",
        "testdata/A_control/template/mapping_template.json",
    );
    assert_eq!(template.shape, Some(TemplateShape::Docs20));
    assert_eq!(template.source_profile, "generic_odm");
    assert!(template.rulepack_seed.is_some());
    assert!(!template.entries.is_empty());
    // The structure keys that are not `<dataset>→<form>` (the event schedule)
    // are read but carry no dataset; the builder ignores them for the pairs.
    let datasets: BTreeSet<&str> = template
        .structure
        .iter()
        .filter(|entry| !entry.dataset.is_empty())
        .map(|entry| entry.dataset.as_str())
        .collect();
    for dataset in ["DM", "SV", "VS", "LB", "DS", "QS", "AE", "CM", "EX", "MH"] {
        assert!(
            datasets.contains(dataset),
            "the structure declares {dataset}"
        );
    }
    // The union of A_control has one source; it is a `table_to_object`.
    assert_eq!(template.unions.len(), 1);
    assert_eq!(template.unions[0].form, "LB");
    // The ops are normalised to the docs/21 vocabulary.
    for entry in &template.entries {
        for op in &entry.ops {
            assert!(!op.name().is_empty());
        }
    }
}

#[test]
fn the_c_massive_template_is_read_in_the_docs20_shape() {
    let template = bound(
        "C_massive",
        "testdata/C_massive/template/mapping_template.json",
    );
    assert_eq!(template.shape, Some(TemplateShape::Docs20));
    assert_eq!(template.unions.len(), 1);
    assert_eq!(template.unions[0].form, "LB");
    assert_eq!(
        template.unions[0].sources,
        vec!["LB".to_string(), "LBLOC".to_string()]
    );
    // A multi-column entry (a value and its unit) is read.
    let with_unit = template
        .entries
        .iter()
        .find(|entry| entry.unit.is_some())
        .expect("C_massive declares a value with its unit");
    assert!(!with_unit.source.all_columns().is_empty());
    // The two constants of the union `LB` ∪ `LBLOC` name their side through
    // `union_tag` (H-54, D-123). The template writes the tag on the entry, beside
    // `target`; reading it is what keeps the central-lab rows at CENTRAL and the
    // local-lab rows at LOCAL instead of letting one constant overwrite the other.
    let sides: BTreeMap<String, String> = template
        .entries
        .iter()
        .filter(|entry| entry.source.constant)
        .filter_map(|entry| {
            let target = entry.target()?;
            if target.item != "LBSRC" {
                return None;
            }
            let value = entry.ops.iter().find_map(|op| match op {
                crucible_pipeline::transform::ops::Op::Constant {
                    value: crucible_pipeline::transform::ops::ConstValue::Text { v },
                    ..
                } => Some(v.clone()),
                _ => None,
            })?;
            Some((target.union_tag.clone().unwrap_or_default(), value))
        })
        .collect();
    assert_eq!(
        sides.get("LB").map(String::as_str),
        Some("CENTRAL"),
        "the LB constant names the LB side"
    );
    assert_eq!(
        sides.get("LBLOC").map(String::as_str),
        Some("LOCAL"),
        "the LBLOC constant names the LBLOC side"
    );
    // A decimal cast either carries a scale or the entry is marked so that the
    // builder resolves it against the destination field and the column's
    // observed scale (IMPLEMENTATION_NOTES.md D-85).
    //
    // The *spelling* is a property of the test set, not of the engine: the
    // H-256 templates start every RAW_FLOAT column with a cast that carries the
    // scale of the design item and mark nothing (IMPLEMENTATION_NOTES.md
    // D-128), so only the invariant is asserted here. The guard keeps the loop
    // from proving nothing.
    let decimal_casts = template
        .entries
        .iter()
        .flat_map(|entry| entry.ops.iter())
        .filter(|op| {
            matches!(
                op,
                crucible_pipeline::transform::ops::Op::Cast {
                    to: crucible_pipeline::transform::ops::CastTo::Decimal,
                    ..
                }
            )
        })
        .count();
    assert!(
        decimal_casts > 0,
        "C_massive declares at least one decimal cast, or this loop proves nothing"
    );
    for entry in &template.entries {
        for op in &entry.ops {
            if let crucible_pipeline::transform::ops::Op::Cast {
                to: crucible_pipeline::transform::ops::CastTo::Decimal,
                scale,
                ..
            } = op
            {
                assert!(
                    scale.is_some() || entry.scale_from_source,
                    "entry {}: a decimal cast carries a scale unless the entry is marked",
                    entry.entry
                );
            }
        }
    }
}

#[test]
fn a_template_that_does_not_exist_is_an_error_not_a_panic() {
    assert!(template::load(&repo().join("testdata/nope/template.json")).is_err());
}
