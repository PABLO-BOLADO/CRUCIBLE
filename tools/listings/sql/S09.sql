-- id: S09
-- title: Impossible calendar date
-- purpose: Validates DD MON YYYY date values against the calendar (e.g. 31 FEB, APR 31, unknown month token).
-- severity: ERROR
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
SELECT dataset, xpt_row, site, subject, column_name, value,
       CASE
         WHEN substr(value, 4, 3) NOT IN ('JAN','FEB','MAR','APR','MAY','JUN','JUL','AUG','SEP','OCT','NOV','DEC') THEN 'unknown month'
         WHEN substr(value, 4, 3) = 'FEB' AND CAST(substr(value, 1, 2) AS INTEGER) > 29 THEN 'day exceeds February'
         WHEN substr(value, 4, 3) IN ('APR','JUN','SEP','NOV') AND CAST(substr(value, 1, 2) AS INTEGER) > 30 THEN 'day exceeds 30'
         WHEN CAST(substr(value, 1, 2) AS INTEGER) < 1 OR CAST(substr(value, 1, 2) AS INTEGER) > 31 THEN 'day outside 1-31'
       END AS issue
FROM dates
WHERE value GLOB '[0-9][0-9] [A-Z][A-Z][A-Z] [0-9][0-9][0-9][0-9]'
  AND (
      substr(value, 4, 3) NOT IN ('JAN','FEB','MAR','APR','MAY','JUN','JUL','AUG','SEP','OCT','NOV','DEC')
      OR (substr(value, 4, 3) = 'FEB' AND CAST(substr(value, 1, 2) AS INTEGER) > 29)
      OR (substr(value, 4, 3) IN ('APR','JUN','SEP','NOV') AND CAST(substr(value, 1, 2) AS INTEGER) > 30)
      OR CAST(substr(value, 1, 2) AS INTEGER) < 1 OR CAST(substr(value, 1, 2) AS INTEGER) > 31
  )
ORDER BY dataset, site, subject, xpt_row, column_name
