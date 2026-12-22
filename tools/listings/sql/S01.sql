-- id: S01
-- title: Duplicate source record key (RECORDID)
-- purpose: Lists second and later occurrences of the same legacy record identifier in CRF datasets; a duplicated row key breaks idempotent loading.
-- severity: ERROR
-- expect: empty

WITH keys AS (
    SELECT 'DM' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid, FORMOID AS form, RECORDID AS record_id FROM src_DM
    UNION ALL SELECT 'SV', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID FROM src_SV
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID FROM src_VS
    UNION ALL SELECT 'LBLOC', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID FROM src_LBLOC
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID FROM src_AE
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID FROM src_CM
    UNION ALL SELECT 'SC', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID FROM src_SC
),
ranked AS (
    SELECT dataset, xpt_row, site, subject, event_oid, form, record_id,
           ROW_NUMBER() OVER (PARTITION BY record_id ORDER BY xpt_row) AS rn,
           MIN(xpt_row) OVER (PARTITION BY record_id) AS first_xpt_row,
           COUNT(*) OVER (PARTITION BY record_id) AS occurrences
    FROM keys
)
SELECT dataset, xpt_row, site, subject, event_oid, form, record_id,
       first_xpt_row AS duplicate_of_xpt_row, occurrences
FROM ranked
WHERE rn > 1
ORDER BY dataset, site, subject, xpt_row
