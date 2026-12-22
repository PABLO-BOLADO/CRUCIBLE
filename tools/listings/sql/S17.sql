-- id: S17
-- title: Unit not in the allowed protocol unit list
-- purpose: Checks temperature units in VS and result units in LBLOC/LB against the visible unit lists.
-- severity: ERROR
-- expect: empty

WITH units AS (
    SELECT 'VS' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, 'TEMPU' AS column_name, TEMPU AS value FROM src_VS
    UNION ALL SELECT 'LBLOC', xpt_row, SITEID, SUBJID, 'LBORRESU', LBORRESU FROM src_LBLOC
    UNION ALL SELECT 'LB', xpt_row, SITEID, SUBJID, 'LBORRESU', LBORRESU FROM src_LB
)
SELECT dataset, xpt_row, site, subject, column_name, value
FROM units
WHERE TRIM(COALESCE(value, '')) <> ''
  AND NOT (
       (column_name = 'TEMPU' AND value IN ('C','F'))
    OR (column_name = 'LBORRESU' AND value IN ('g/dL','U/L','mg/dL','mEq/L','%','10^3/uL','10^6/uL','pg','fL','pg/mL','uIU/mL','mmol/L'))
  )
ORDER BY dataset, site, subject, xpt_row, column_name
