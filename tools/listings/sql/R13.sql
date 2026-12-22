-- id: R13
-- title: Destination migrated queries not traceable to a source thread
-- purpose: Lists migrated destination queries whose query_id is not in src_queries and whose first message does not match any source first message (subject/text/time).
-- severity: ERROR
-- expect: empty

SELECT q.query_id, q.origin, q.status, q.level, q.site, q.subject, q.form, q.item
FROM dst_query q
WHERE q.origin = 'migrated'
  AND NOT EXISTS (SELECT 1 FROM src_queries s WHERE s.QUERYID = q.query_id)
  AND NOT EXISTS (
      SELECT 1 FROM src_queries s
      JOIN dst_query_message m ON m.query_id = q.query_id AND m.seq = 1
      WHERE s.MSGSEQ = '1' AND s.SUBJID = q.subject
        AND s.MSGTEXT = m.text AND s.DATETIME_LOCAL = m.time_local
  )
ORDER BY q.query_id
