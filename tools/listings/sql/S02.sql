-- id: S02
-- title: Duplicate lab test within the same subject visit (LB)
-- purpose: Lists every LB row whose subject/visit/test code appears more than once; duplicate test codes in one accession/visit conflict with the LB natural key.
-- severity: ERROR
-- expect: empty

WITH dup_keys AS (
    SELECT SITEID, SUBJID, VISIT, LBTESTCD
    FROM src_LB
    GROUP BY SITEID, SUBJID, VISIT, LBTESTCD
    HAVING COUNT(*) > 1
)
SELECT 'LB' AS dataset, l.xpt_row, l.SITEID AS site, l.SUBJID AS subject,
       l.VISIT AS visit, l.LBTESTCD AS test_code, l.LBORRES AS result,
       l.LBORRESU AS unit, l.ACCSNUM AS accsnum
FROM src_LB l
JOIN dup_keys d
  ON d.SITEID = l.SITEID AND d.SUBJID = l.SUBJID
 AND d.VISIT = l.VISIT AND d.LBTESTCD = l.LBTESTCD
ORDER BY site, subject, visit, test_code, l.xpt_row
