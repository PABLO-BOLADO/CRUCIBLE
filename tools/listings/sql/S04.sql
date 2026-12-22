-- id: S04
-- title: Form data without a visit code
-- purpose: Lists VS and LBLOC rows whose EVENTOID is blank; the event cannot be resolved without a visit code.
-- severity: ERROR
-- expect: empty

SELECT 'VS' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject,
       FORMOID AS form, FORMSEQ AS form_seq, RECORDID AS record_id, EVENTOID AS event_oid
FROM src_VS
WHERE TRIM(COALESCE(EVENTOID, '')) = ''
UNION ALL
SELECT 'LBLOC', xpt_row, SITEID, SUBJID, FORMOID, FORMSEQ, RECORDID, EVENTOID
FROM src_LBLOC
WHERE TRIM(COALESCE(EVENTOID, '')) = ''
ORDER BY dataset, site, subject, xpt_row
