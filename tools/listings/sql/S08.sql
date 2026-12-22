-- id: S08
-- title: Partial dates in source date fields
-- purpose: Lists date values with an unknown component (UN/UNK day or month) in AE, CM, DM and SV date fields.
-- severity: WARNING
-- expect: empty

WITH dates AS (
    SELECT 'AE' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, 'AESTDAT' AS column_name, AESTDAT AS value FROM src_AE
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, 'AEENDAT', AEENDAT FROM src_AE
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMSTDAT', CMSTDAT FROM src_CM
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMENDAT', CMENDAT FROM src_CM
    UNION ALL SELECT 'DM', xpt_row, SITEID, SUBJID, 'RFICDAT', RFICDAT FROM src_DM
    UNION ALL SELECT 'DM', xpt_row, SITEID, SUBJID, 'BRTHDAT', BRTHDAT FROM src_DM
    UNION ALL SELECT 'SV', xpt_row, SITEID, SUBJID, 'SVSTDAT', SVSTDAT FROM src_SV
)
SELECT dataset, xpt_row, site, subject, column_name, value
FROM dates
WHERE TRIM(value) GLOB 'UN *' OR TRIM(value) GLOB '* UN *'
   OR TRIM(value) GLOB 'UNK*' OR TRIM(value) GLOB '* UNK *'
ORDER BY dataset, site, subject, xpt_row, column_name
