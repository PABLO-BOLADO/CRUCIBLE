-- id: R08
-- title: Destination scheduled events absent from source SV
-- purpose: Lists migrated occurred destination events (excluding constant LOGS and policy-created UNS) with no matching source SV visit for the subject.
-- severity: ERROR
-- expect: empty

SELECT e.site, e.subject, e.event_group, e.event_group_seq, e.event, e.event_date
FROM dst_event e
WHERE e.load_no = 1 AND e.did_not_occur = 0
  AND e.event NOT IN ('LOGS','UNS')
  AND NOT EXISTS (
      SELECT 1 FROM src_SV s
      WHERE s.SITEID = e.site AND s.SUBJID = e.subject AND s.EVENTOID = e.event
  )
ORDER BY e.site, e.subject, e.event
