-- id: S18
-- title: Sentinel or non-result token in a lab result
-- purpose: Lists LB and LBLOC results that are sentinel codes (ND, NA, -99, ...) rather than a measured value.
-- severity: ERROR
-- expect: empty

WITH results AS (
    SELECT 'LBLOC' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS visit,
           LBTESTCD AS test_code, LBORRES AS result, LBORRESU AS unit, RECORDID AS record_id
    FROM src_LBLOC
    UNION ALL
    SELECT 'LB', xpt_row, SITEID, SUBJID, VISIT, LBTESTCD, LBORRES, LBORRESU, ACCSNUM
    FROM src_LB
)
SELECT dataset, xpt_row, site, subject, visit, test_code, result, unit, record_id
FROM results
WHERE TRIM(COALESCE(result, '')) IN ('ND','NA','N/A','NR','NT','-99','-999')
ORDER BY dataset, site, subject, xpt_row
