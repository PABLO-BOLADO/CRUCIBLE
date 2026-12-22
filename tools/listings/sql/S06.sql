-- id: S06
-- title: Scheduled visit code outside the protocol schedule (SV)
-- purpose: Lists SV rows whose EVENTOID is not one of the scheduled protocol visits; unscheduled or unknown visit codes need an explicit policy.
-- severity: WARNING
-- expect: empty

SELECT xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid,
       EVENTSEQ AS event_seq, SVSTDAT AS visit_date, RECORDID AS record_id
FROM src_SV
WHERE EVENTOID NOT IN ('SCR','BL','WK02','WK04','WK08','WK12','WK16','WK20','WK24','EOT','FU')
ORDER BY site, subject, xpt_row
