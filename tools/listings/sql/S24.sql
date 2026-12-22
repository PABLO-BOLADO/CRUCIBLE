-- id: S24
-- title: Systolic blood pressure not greater than diastolic
-- purpose: Lists valid numeric VS rows where systolic <= diastolic; the two measurements are probably swapped or mistyped.
-- severity: ERROR
-- expect: empty

SELECT xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid,
       FORMOID AS form, RECORDID AS record_id, SYSBP, DIABP
FROM src_VS
WHERE TRIM(COALESCE(SYSBP, '')) <> '' AND TRIM(COALESCE(DIABP, '')) <> ''
  AND SYSBP NOT GLOB '*[^0-9.-]*' AND DIABP NOT GLOB '*[^0-9.-]*'
  AND CAST(SYSBP AS REAL) <= CAST(DIABP AS REAL)
ORDER BY site, subject, xpt_row
