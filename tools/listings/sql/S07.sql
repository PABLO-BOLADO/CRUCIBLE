-- id: S07
-- title: SV visit with no clinical data
-- purpose: Lists SV visits that have no row in DM, SC, VS, LBLOC or LB for the same subject/visit; an empty visit in the schedule may be noise or a lost form.
-- severity: WARNING
-- expect: empty

SELECT s.SITEID AS site, s.SUBJID AS subject, s.EVENTOID AS event_oid,
       s.SVSTDAT AS visit_date, s.xpt_row, s.RECORDID AS record_id
FROM src_SV s
WHERE NOT EXISTS (
    SELECT 1 FROM src_VS x WHERE x.SITEID = s.SITEID AND x.SUBJID = s.SUBJID AND x.EVENTOID = s.EVENTOID
    UNION ALL
    SELECT 1 FROM src_LBLOC x WHERE x.SITEID = s.SITEID AND x.SUBJID = s.SUBJID AND x.EVENTOID = s.EVENTOID
    UNION ALL
    SELECT 1 FROM src_DM x WHERE x.SITEID = s.SITEID AND x.SUBJID = s.SUBJID AND x.EVENTOID = s.EVENTOID
    UNION ALL
    SELECT 1 FROM src_SC x WHERE x.SITEID = s.SITEID AND x.SUBJID = s.SUBJID AND x.EVENTOID = s.EVENTOID
    UNION ALL
    SELECT 1 FROM src_LB x
    WHERE x.SITEID = s.SITEID AND x.SUBJID = s.SUBJID
      AND x.VISIT = (CASE s.EVENTOID
          WHEN 'SCR' THEN 'SCREENING' WHEN 'BL' THEN 'BASELINE'
          WHEN 'WK02' THEN 'WEEK 2' WHEN 'WK04' THEN 'WEEK 4' WHEN 'WK06' THEN 'WEEK 6'
          WHEN 'WK08' THEN 'WEEK 8' WHEN 'WK12' THEN 'WEEK 12' WHEN 'WK16' THEN 'WEEK 16'
          WHEN 'WK20' THEN 'WEEK 20' WHEN 'WK24' THEN 'WEEK 24'
          WHEN 'EOT' THEN 'END OF TREATMENT' WHEN 'FU' THEN 'FOLLOW-UP' END)
)
ORDER BY site, subject, s.xpt_row
