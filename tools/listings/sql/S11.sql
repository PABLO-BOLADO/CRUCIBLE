-- id: S11
-- title: Non-numeric value in a numeric vital-sign result
-- purpose: Lists SYSBP/DIABP/PULSE/TEMP/WEIGHT/HEIGHT values that contain characters other than digits, dot or minus.
-- severity: ERROR
-- expect: empty

WITH vals AS (
    SELECT 'SYSBP' AS column_name, xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid, FORMOID AS form, FORMSEQ AS form_seq, RECORDID AS record_id, SYSBP AS value FROM src_VS
    UNION ALL SELECT 'DIABP', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ, RECORDID, DIABP FROM src_VS
    UNION ALL SELECT 'PULSE', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ, RECORDID, PULSE FROM src_VS
    UNION ALL SELECT 'TEMP', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ, RECORDID, TEMP FROM src_VS
    UNION ALL SELECT 'WEIGHT', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ, RECORDID, WEIGHT FROM src_VS
    UNION ALL SELECT 'HEIGHT', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ, RECORDID, HEIGHT FROM src_VS
)
SELECT 'VS' AS dataset, xpt_row, site, subject, event_oid, form, form_seq, record_id, column_name, value
FROM vals
WHERE TRIM(COALESCE(value, '')) <> ''
  AND value GLOB '*[^0-9.-]*'
ORDER BY site, subject, xpt_row, column_name
