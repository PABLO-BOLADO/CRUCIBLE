-- id: R07
-- title: Source SV visits of migrated subjects absent from destination events
-- purpose: Maps SV visits to destination events (scheduled EVENTOID unchanged, other visit codes assigned to UNS per the assign_unscheduled policy) and lists visits with no matching occurred migrated destination event.
-- severity: ERROR
-- expect: empty

WITH loaded_subjects AS (
    SELECT DISTINCT site, subject FROM dst_form WHERE load_no = 1
),
scheduled(event_oid) AS (
    VALUES ('SCR'),('BL'),('WK02'),('WK04'),('WK08'),('WK12'),('WK16'),('WK20'),('WK24'),('EOT'),('FU')
),
mapped AS (
    SELECT s.SITEID AS site, s.SUBJID AS subject, s.xpt_row, s.RECORDID AS record_id,
           s.SVSTDAT AS visit_date, s.EVENTOID AS sv_event_oid,
           CASE WHEN EXISTS (SELECT 1 FROM scheduled sc WHERE sc.event_oid = s.EVENTOID)
                THEN s.EVENTOID ELSE 'UNS' END AS target_event
    FROM src_SV s
    JOIN loaded_subjects ls ON ls.site = s.SITEID AND ls.subject = s.SUBJID
)
SELECT m.site, m.subject, m.xpt_row, m.record_id, m.visit_date, m.sv_event_oid, m.target_event
FROM mapped m
WHERE NOT EXISTS (
    SELECT 1 FROM dst_event e
    WHERE e.load_no = 1 AND e.site = m.site AND e.subject = m.subject
      AND e.event = m.target_event AND e.did_not_occur = 0
)
ORDER BY m.site, m.subject, m.xpt_row
