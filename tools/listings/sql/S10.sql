-- id: S10
-- title: Ambiguous numeric date (DD/MM vs MM/DD) in LBLOC
-- purpose: Lists LBLOC.LBDAT values where day and month are both <= 12 and differ, so the site date order must be resolved before parsing.
-- severity: WARNING
-- expect: empty

SELECT xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid,
       FORMOID AS form, FORMSEQ AS form_seq, RECORDID AS record_id,
       LBDAT AS date_value
FROM src_LBLOC
WHERE LBDAT GLOB '[0-9][0-9]/[0-9][0-9]/[0-9][0-9][0-9][0-9]'
  AND CAST(substr(LBDAT, 1, 2) AS INTEGER) BETWEEN 1 AND 12
  AND CAST(substr(LBDAT, 4, 2) AS INTEGER) BETWEEN 1 AND 12
  AND substr(LBDAT, 1, 2) <> substr(LBDAT, 4, 2)
ORDER BY site, subject, xpt_row
