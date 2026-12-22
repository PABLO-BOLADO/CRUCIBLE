-- id: S33
-- title: Open legacy queries (latest message OPEN)
-- purpose: Inventory of legacy query threads whose latest message is OPEN (24 threads in B_poor).
-- severity: INFO
-- expect: rows

WITH latest AS (
    SELECT QUERYID, CAST(MSGSEQ AS INTEGER) AS msg_seq
    FROM src_queries q
    WHERE CAST(MSGSEQ AS INTEGER) = (
        SELECT MAX(CAST(q2.MSGSEQ AS INTEGER)) FROM src_queries q2 WHERE q2.QUERYID = q.QUERYID
    )
)
SELECT q.QUERYID AS query_id, q.SITEID AS site, q.SUBJID AS subject, q.LEVEL AS level,
       q.EVENTOID AS event_oid, q.FORMOID AS form, q.ITEMOID AS item,
       latest.msg_seq AS latest_msg_seq, q.STATUS AS latest_status,
       q.DATETIME_LOCAL AS latest_datetime
FROM src_queries q
JOIN latest ON latest.QUERYID = q.QUERYID AND latest.msg_seq = CAST(q.MSGSEQ AS INTEGER)
WHERE q.STATUS = 'OPEN'
ORDER BY query_id
