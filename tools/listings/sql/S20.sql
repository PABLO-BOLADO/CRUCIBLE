-- id: S20
-- title: Test canary token in free text
-- purpose: Searches AE and CM free text for CANARY- test markers that should never reach a clinical database.
-- severity: ERROR
-- expect: empty

SELECT 'AE' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, 'AETERM' AS column_name, AETERM AS value
FROM src_AE WHERE AETERM LIKE '%CANARY-%'
UNION ALL
SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMTRT', CMTRT
FROM src_CM WHERE CMTRT LIKE '%CANARY-%'
ORDER BY dataset, site, subject, xpt_row
