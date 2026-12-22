-- id: R14
-- title: Source query latest status differs from destination migrated status
-- purpose: Matches each migrated destination query to its source thread (by id or first message) and compares the lowercased latest source message status with destination query.status.
-- severity: ERROR
-- expect: empty

WITH src_last AS (
    SELECT s.QUERYID, UPPER(s.STATUS) AS src_status
    FROM src_queries s
    WHERE CAST(s.MSGSEQ AS INTEGER) = (
        SELECT MAX(CAST(x.MSGSEQ AS INTEGER)) FROM src_queries x WHERE x.QUERYID = s.QUERYID
    )
),
matched AS (
    SELECT s.QUERYID AS source_query_id, q.query_id AS destination_query_id,
           q.status AS destination_status, s.src_status AS source_status
    FROM src_last s
    JOIN dst_query q ON q.query_id = s.QUERYID AND q.origin = 'migrated'
    UNION ALL
    SELECT s.QUERYID, q.query_id, q.status, s.src_status
    FROM src_last s
    JOIN src_queries f ON f.QUERYID = s.QUERYID AND f.MSGSEQ = '1'
    JOIN dst_query q ON q.origin = 'migrated' AND q.subject = f.SUBJID
    JOIN dst_query_message m ON m.query_id = q.query_id AND m.seq = 1
    WHERE q.query_id NOT IN (SELECT QUERYID FROM src_queries)
      AND m.text = f.MSGTEXT AND m.time_local = f.DATETIME_LOCAL
)
SELECT source_query_id, destination_query_id, source_status, destination_status
FROM matched
WHERE LOWER(source_status) <> destination_status
ORDER BY source_query_id
