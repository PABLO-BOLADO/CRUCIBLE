-- id: S12
-- title: Temperature value with more than one decimal place
-- purpose: TEMP is recorded to one decimal place; extra decimals suggest an unrounded or mistyped value.
-- severity: WARNING
-- expect: empty

SELECT xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid,
       FORMOID AS form, RECORDID AS record_id, TEMP, TEMPU AS unit
FROM src_VS
WHERE TEMP GLOB '*.*'
  AND length(substr(TEMP, instr(TEMP, '.') + 1)) > 1
ORDER BY site, subject, xpt_row
