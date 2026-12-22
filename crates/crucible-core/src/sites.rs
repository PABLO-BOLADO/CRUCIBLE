//! The study's site table (docs/23 §2.1): `site,name,country,tz`.
//!
//! Two things read it: the plan's structural key resolves a site to a name of
//! the study, and `parse_timestamp` with `zone = site` (H-258) resolves the
//! **IANA zone of the row's site** from the `tz` column with the pinned
//! database ([`crate::tz`]). A site with no zone is not an error here: the
//! operation that needs one reports `OUT_OF_RANGE` on that row.

use std::collections::BTreeMap;
use std::path::Path;

use crate::csv::{parse_table, CsvDialect};
use crate::error::{CrucibleError, ErrorCode, Result};

/// One site of the study.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// The site identifier, as the source writes it (`001`).
    pub site: String,
    /// The name of the site.
    pub name: String,
    /// The country code.
    pub country: String,
    /// The IANA zone of the site, when the table declares one.
    pub tz: Option<String>,
}

/// The site table of a study.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteTable {
    /// The sites, by identifier.
    pub sites: BTreeMap<String, Site>,
}

impl SiteTable {
    /// The zone of a site, when the table declares one.
    pub fn zone_of(&self, site: &str) -> Option<&str> {
        self.sites.get(site).and_then(|row| row.tz.as_deref())
    }

    /// `site -> IANA zone` for every site that declares one.
    pub fn zones(&self) -> BTreeMap<String, String> {
        self.sites
            .iter()
            .filter_map(|(site, row)| row.tz.as_ref().map(|zone| (site.clone(), zone.clone())))
            .collect()
    }
}

/// Reads `sites.csv` (docs/23 §2.1). The columns `site` and `tz` are the ones
/// CRUCIBLE uses; `name` and `country` are carried for the evidence.
pub fn read_site_table(path: &Path) -> Result<SiteTable> {
    let bytes = std::fs::read(path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address(format!("sites: {}", path.display()))
    })?;
    let text = String::from_utf8(bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("sites: not UTF-8")
    })?;
    let (header, rows) = parse_table(&text, &CsvDialect::default())?;
    if !header.iter().any(|column| column == "site") {
        return Err(CrucibleError::new(ErrorCode::SchemaViolation)
            .with_address("sites: the table has no `site` column"));
    }
    let mut table = SiteTable::default();
    for row in rows {
        let Some(site) = row.get(&header, "site") else {
            continue;
        };
        if site.is_empty() {
            continue;
        }
        let tz = row
            .get(&header, "tz")
            .map(str::trim)
            .filter(|zone| !zone.is_empty())
            .map(str::to_string);
        table.sites.insert(
            site.to_string(),
            Site {
                site: site.to_string(),
                name: row.get(&header, "name").unwrap_or_default().to_string(),
                country: row.get(&header, "country").unwrap_or_default().to_string(),
                tz,
            },
        );
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_table_is_read_by_column_name() {
        let dir = std::env::temp_dir().join("crucible-sites-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sites.csv");
        std::fs::write(
            &path,
            "site,name,country,tz\n001,Lake Perry,USA,America/New_York\n002,Las Palmas,ESP,Europe/Madrid\n003,No zone,USA,\n",
        )
        .unwrap();
        let table = read_site_table(&path).unwrap();
        assert_eq!(table.sites.len(), 3);
        assert_eq!(table.zone_of("001"), Some("America/New_York"));
        assert_eq!(table.zone_of("002"), Some("Europe/Madrid"));
        assert_eq!(table.zone_of("003"), None);
        assert_eq!(table.zone_of("999"), None);
        let zones = table.zones();
        assert_eq!(zones.len(), 2);
        assert_eq!(zones.get("002").map(String::as_str), Some("Europe/Madrid"));
    }
}
