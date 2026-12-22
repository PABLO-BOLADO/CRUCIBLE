-- id: S22
-- title: Typographic dash or minus character in free text
-- purpose: Detects Unicode dash/minus characters (U+2010..U+2014, U+2212) stored as UTF-8 bytes in latin-1-decoded free text; the template replaces them with ASCII hyphen.
-- severity: WARNING
-- expect: empty

WITH texts AS (
    SELECT 'AE' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, 'AETERM' AS column_name, AETERM AS value FROM src_AE
    UNION ALL
    SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMTRT', CMTRT FROM src_CM
)
SELECT dataset, xpt_row, site, subject, column_name, value
FROM texts
WHERE instr(value, char(226) || char(128) || char(144)) > 0
   OR instr(value, char(226) || char(128) || char(145)) > 0
   OR instr(value, char(226) || char(128) || char(146)) > 0
   OR instr(value, char(226) || char(128) || char(147)) > 0
   OR instr(value, char(226) || char(128) || char(148)) > 0
   OR instr(value, char(226) || char(136) || char(146)) > 0
ORDER BY dataset, site, subject, xpt_row, column_name
