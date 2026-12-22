-- id: S27
-- title: Result recorded without its unit
-- purpose: Lists VS measurements and LBLOC/LB results with a non-blank value but a blank unit.
-- severity: WARNING
-- expect: empty

WITH rows AS (
    SELECT 'VS' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, 'SYSBPU' AS column_name, SYSBP AS result, SYSBPU AS unit FROM src_VS
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'DIABPU', DIABP, DIABPU FROM src_VS
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'PULSEU', PULSE, PULSEU FROM src_VS
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'TEMPU', TEMP, TEMPU FROM src_VS
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'WEIGHTU', WEIGHT, WEIGHTU FROM src_VS
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'HEIGHTU', HEIGHT, HEIGHTU FROM src_VS
    UNION ALL SELECT 'LBLOC', xpt_row, SITEID, SUBJID, 'LBORRESU', LBORRES, LBORRESU FROM src_LBLOC
    UNION ALL SELECT 'LB', xpt_row, SITEID, SUBJID, 'LBORRESU', LBORRES, LBORRESU FROM src_LB
)
SELECT dataset, xpt_row, site, subject, column_name, result
FROM rows
WHERE TRIM(COALESCE(result, '')) <> ''
  AND TRIM(COALESCE(unit, '')) = ''
ORDER BY dataset, site, subject, xpt_row, column_name
