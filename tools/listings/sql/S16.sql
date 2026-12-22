-- id: S16
-- title: Display label used instead of a code
-- purpose: Lists coded fields that hold the human-readable label (e.g. Male, Moderate) rather than the protocol code; the template maps them, but the source is not in code form.
-- severity: WARNING
-- expect: empty

WITH labels AS (
    SELECT 'DM' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, 'SEX' AS column_name, SEX AS value,
           CASE SEX WHEN 'Male' THEN 'M' WHEN 'Female' THEN 'F' WHEN 'Unknown' THEN 'U' END AS expected_code
    FROM src_DM WHERE SEX IN ('Male','Female','Unknown')
    UNION ALL
    SELECT 'AE', xpt_row, SITEID, SUBJID, 'AESEV', AESEV,
           CASE AESEV WHEN 'Mild' THEN 'MILD' WHEN 'Moderate' THEN 'MOD' WHEN 'Severe' THEN 'SEV' END
    FROM src_AE WHERE AESEV IN ('Mild','Moderate','Severe')
)
SELECT dataset, xpt_row, site, subject, column_name, value, expected_code
FROM labels
ORDER BY dataset, site, subject, xpt_row, column_name
