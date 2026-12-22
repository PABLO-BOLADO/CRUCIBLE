-- id: S29
-- title: Legacy query thread with DELETED status
-- purpose: Lists query threads containing a message with status DELETED (not mappable to a target query status).
-- severity: WARNING
-- expect: empty

SELECT DISTINCT QUERYID AS query_id, SITEID AS site, SUBJID AS subject, LEVEL AS level,
       MSGSEQ AS msg_seq, DATETIME_LOCAL AS message_time
FROM src_queries
WHERE STATUS = 'DELETED'
ORDER BY query_id, CAST(MSGSEQ AS INTEGER)
