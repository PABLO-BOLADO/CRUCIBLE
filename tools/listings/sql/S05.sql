-- id: S05
-- title: Form data referencing a visit absent from SV
-- purpose: Lists VS and LBLOC rows whose EVENTOID is not the EVENTOID of any SV row for the same site and subject (data without a recorded visit).
-- severity: ERROR
-- expect: empty

WITH rows AS (
    SELECT 'VS' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid,
           FORMOID AS form, FORMSEQ AS form_seq, RECORDID AS record_id
    FROM src_VS
    UNION ALL
    SELECT 'LBLOC', xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ, RECORDID
    FROM src_LBLOC
)
SELECT r.dataset, r.xpt_row, r.site, r.subject, r.event_oid, r.form, r.form_seq, r.record_id
FROM rows r
WHERE TRIM(COALESCE(r.event_oid, '')) <> ''
  AND NOT EXISTS (
      SELECT 1 FROM src_SV s
      WHERE s.SITEID = r.site AND s.SUBJID = r.subject AND s.EVENTOID = r.event_oid
  )
ORDER BY r.dataset, r.site, r.subject, r.xpt_row
