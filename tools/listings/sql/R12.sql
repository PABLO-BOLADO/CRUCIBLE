-- id: R12
-- title: Source query threads not migrated to destination
-- purpose: Lists source query threads with no migrated destination query (matched by query_id or, for renamed long legacy ids, by first message subject/text/time) and categorises the exclusion reason.
-- severity: INFO
-- expect: rows

WITH first_msg AS (
    SELECT QUERYID, SITEID, SUBJID, LEVEL, STATUS AS first_status, MSGTEXT, DATETIME_LOCAL
    FROM src_queries
    WHERE MSGSEQ = '1'
),
last_msg AS (
    SELECT q.QUERYID, q.STATUS AS last_status, CAST(q.MSGSEQ AS INTEGER) AS last_msgseq
    FROM src_queries q
    WHERE CAST(q.MSGSEQ AS INTEGER) = (
        SELECT MAX(CAST(q2.MSGSEQ AS INTEGER)) FROM src_queries q2 WHERE q2.QUERYID = q.QUERYID
    )
),
flags AS (
    SELECT QUERYID,
           MAX(CASE WHEN STATUS = 'DELETED' THEN 1 ELSE 0 END) AS has_deleted,
           MAX(length(MSGTEXT)) AS max_msg_len
    FROM src_queries GROUP BY QUERYID
),
consecutive AS (
    SELECT DISTINCT QUERYID FROM (
        SELECT QUERYID, STATUS,
               LAG(STATUS) OVER (PARTITION BY QUERYID ORDER BY CAST(MSGSEQ AS INTEGER)) AS prev_status
        FROM src_queries
    ) WHERE STATUS = 'ANSWERED' AND prev_status = 'ANSWERED'
)
SELECT fm.QUERYID AS query_id, fm.SITEID AS site, fm.SUBJID AS subject, fm.LEVEL AS level,
       fm.first_status, lm.last_status, lm.last_msgseq,
       fl.max_msg_len, fl.has_deleted,
       CASE
         WHEN fm.LEVEL IN ('FORM','SUBJECT') THEN 'LEVEL_NOT_SUPPORTED'
         WHEN fl.has_deleted = 1 THEN 'STATUS_DELETED'
         WHEN fm.first_status <> 'OPEN' THEN 'FIRST_NOT_OPEN'
         WHEN fl.max_msg_len > 255 THEN 'MESSAGE_TOO_LONG'
         WHEN co.QUERYID IS NOT NULL THEN 'TWO_ANSWERED'
         ELSE 'OTHER'
       END AS exclusion_category
FROM first_msg fm
JOIN last_msg lm ON lm.QUERYID = fm.QUERYID
JOIN flags fl ON fl.QUERYID = fm.QUERYID
LEFT JOIN consecutive co ON co.QUERYID = fm.QUERYID
WHERE fm.QUERYID NOT IN (SELECT query_id FROM dst_query WHERE origin = 'migrated')
  AND NOT EXISTS (
      SELECT 1 FROM dst_query q
      JOIN dst_query_message m ON m.query_id = q.query_id AND m.seq = 1
      WHERE q.origin = 'migrated' AND fm.SUBJID = q.subject
        AND fm.MSGTEXT = m.text AND fm.DATETIME_LOCAL = m.time_local
  )
ORDER BY fm.QUERYID
