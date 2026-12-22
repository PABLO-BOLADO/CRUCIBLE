-- id: S26
-- title: AE or CM end date before start date
-- purpose: Compares valid DD MON YYYY start and end dates in AE and CM; lists intervals whose end precedes the start.
-- severity: ERROR
-- expect: empty

WITH months(mon, num) AS (
        VALUES ('JAN','01'),('FEB','02'),('MAR','03'),('APR','04'),('MAY','05'),('JUN','06'),
               ('JUL','07'),('AUG','08'),('SEP','09'),('OCT','10'),('NOV','11'),('DEC','12')
    ),
pairs AS (
    SELECT 'AE' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, FORMOID AS form, RECORDID AS record_id,
           AESTDAT AS start_date, AEENDAT AS end_date
    FROM src_AE
    WHERE AEENDAT GLOB '[0-9][0-9] [A-Z][A-Z][A-Z] [0-9][0-9][0-9][0-9]'
      AND AESTDAT GLOB '[0-9][0-9] [A-Z][A-Z][A-Z] [0-9][0-9][0-9][0-9]'
    UNION ALL
    SELECT 'CM', xpt_row, SITEID, SUBJID, FORMOID, RECORDID, CMSTDAT, CMENDAT
    FROM src_CM
    WHERE CMENDAT GLOB '[0-9][0-9] [A-Z][A-Z][A-Z] [0-9][0-9][0-9][0-9]'
      AND CMSTDAT GLOB '[0-9][0-9] [A-Z][A-Z][A-Z] [0-9][0-9][0-9][0-9]'
)
SELECT p.dataset, p.xpt_row, p.site, p.subject, p.form, p.record_id, p.start_date, p.end_date
FROM pairs p
JOIN months ms ON ms.mon = substr(p.start_date, 4, 3)
JOIN months me ON me.mon = substr(p.end_date, 4, 3)
WHERE substr(p.end_date, 8, 4) || me.num || substr(p.end_date, 1, 2)
    < substr(p.start_date, 8, 4) || ms.num || substr(p.start_date, 1, 2)
ORDER BY p.dataset, p.site, p.subject, p.xpt_row
