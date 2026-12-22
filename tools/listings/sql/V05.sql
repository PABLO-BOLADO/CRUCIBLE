-- id: V05
-- title: Destination query status inconsistent with its message thread
-- purpose: Lists destination queries with no message or whose status differs from the status of their latest message.
-- severity: ERROR
-- expect: empty

SELECT q.query_id, q.origin, q.status AS query_status,
       (SELECT m.status FROM dst_query_message m
        WHERE m.query_id = q.query_id ORDER BY m.seq DESC LIMIT 1) AS latest_message_status,
       (SELECT COUNT(*) FROM dst_query_message m WHERE m.query_id = q.query_id) AS message_count
FROM dst_query q
WHERE NOT EXISTS (SELECT 1 FROM dst_query_message m WHERE m.query_id = q.query_id)
   OR q.status <> (
       SELECT m.status FROM dst_query_message m
       WHERE m.query_id = q.query_id ORDER BY m.seq DESC LIMIT 1
   )
ORDER BY q.query_id
