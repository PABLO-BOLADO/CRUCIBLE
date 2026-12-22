-- id: S03
-- title: Subject referenced outside DM but absent from DM
-- purpose: Finds rows in clinical datasets whose SUBJID has no DM record; orphan subjects cannot be enrolled or loaded reliably.
-- severity: ERROR
-- expect: empty

WITH refs AS (
    SELECT 'AE' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject FROM src_AE
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID FROM src_CM
    UNION ALL SELECT 'SV', xpt_row, SITEID, SUBJID FROM src_SV
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID FROM src_VS
    UNION ALL SELECT 'LB', xpt_row, SITEID, SUBJID FROM src_LB
    UNION ALL SELECT 'LBLOC', xpt_row, SITEID, SUBJID FROM src_LBLOC
    UNION ALL SELECT 'SC', xpt_row, SITEID, SUBJID FROM src_SC
)
SELECT r.dataset, r.xpt_row, r.site, r.subject
FROM refs r
WHERE NOT EXISTS (
    SELECT 1 FROM src_DM d
    WHERE d.SITEID = r.site AND d.SUBJID = r.subject
)
ORDER BY r.dataset, r.site, r.subject, r.xpt_row
