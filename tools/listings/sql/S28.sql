-- id: S28
-- title: Legacy query thread does not start with OPEN
-- purpose: Lists legacy query threads whose first message (MSGSEQ 1) is not OPEN.
-- severity: WARNING
-- expect: empty

SELECT QUERYID AS query_id, SITEID AS site, SUBJID AS subject, LEVEL AS level,
       EVENTOID AS event_oid, FORMOID AS form, ITEMOID AS item,
       STATUS AS first_status, DATETIME_LOCAL AS first_datetime, csv_row
FROM src_queries
WHERE MSGSEQ = '1' AND STATUS <> 'OPEN'
ORDER BY query_id
