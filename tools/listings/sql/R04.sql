-- id: R04
-- title: Subject counts per site: source DM vs migrated destination
-- purpose: Compares distinct DM subjects per site with distinct subjects that have at least one migrated (load_no=1) destination form; any difference is a reconciliation finding.
-- severity: WARNING
-- expect: empty

WITH src AS (
    SELECT SITEID AS site, COUNT(DISTINCT SUBJID) AS source_subjects
    FROM src_DM GROUP BY SITEID
),
dst AS (
    SELECT site, COUNT(DISTINCT subject) AS migrated_subjects
    FROM dst_form WHERE load_no = 1 GROUP BY site
),
sites AS (
    SELECT site FROM src UNION SELECT site FROM dst
)
SELECT s.site, COALESCE(src.source_subjects, 0) AS source_subjects,
       COALESCE(dst.migrated_subjects, 0) AS destination_migrated_subjects,
       COALESCE(src.source_subjects, 0) - COALESCE(dst.migrated_subjects, 0) AS difference
FROM sites s
LEFT JOIN src ON src.site = s.site
LEFT JOIN dst ON dst.site = s.site
WHERE COALESCE(src.source_subjects, 0) <> COALESCE(dst.migrated_subjects, 0)
ORDER BY s.site
