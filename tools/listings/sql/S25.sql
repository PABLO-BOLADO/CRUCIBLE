-- id: S25
-- title: Age inconsistent with birth date and consent date
-- purpose: Recomputes age at RFICDAT from BRTHDAT (whole years, birthday not yet reached subtracts one) and compares with AGE.
-- severity: ERROR
-- expect: empty

WITH months(mon, num) AS (
        VALUES ('JAN','01'),('FEB','02'),('MAR','03'),('APR','04'),('MAY','05'),('JUN','06'),
               ('JUL','07'),('AUG','08'),('SEP','09'),('OCT','10'),('NOV','11'),('DEC','12')
    ),
bounds AS (
    SELECT s.xpt_row, s.SITEID AS site, s.SUBJID AS subject, s.FORMOID AS form, s.RECORDID AS record_id,
           s.RFICDAT, s.BRTHDAT, CAST(s.AGE AS INTEGER) AS age_value,
           CAST(substr(s.RFICDAT, 8, 4) AS INTEGER) - CAST(substr(s.BRTHDAT, 8, 4) AS INTEGER)
           - CASE
               WHEN (mr.num || substr(s.RFICDAT, 1, 2)) < (mb.num || substr(s.BRTHDAT, 1, 2)) THEN 1
               ELSE 0
             END AS calculated_age
    FROM src_DM s
    JOIN months mr ON mr.mon = substr(s.RFICDAT, 4, 3)
    JOIN months mb ON mb.mon = substr(s.BRTHDAT, 4, 3)
    WHERE TRIM(COALESCE(s.AGE, '')) <> ''
      AND s.RFICDAT GLOB '[0-9][0-9] [A-Z][A-Z][A-Z] [0-9][0-9][0-9][0-9]'
      AND s.BRTHDAT GLOB '[0-9][0-9] [A-Z][A-Z][A-Z] [0-9][0-9][0-9][0-9]'
)
SELECT xpt_row, site, subject, form, record_id, RFICDAT, BRTHDAT, age_value, calculated_age
FROM bounds
WHERE age_value <> calculated_age
ORDER BY site, subject, xpt_row
