-- id: S30
-- title: Legacy query message longer than 255 characters
-- purpose: Lists legacy query messages whose free text exceeds the transferable length (255 characters).
-- severity: WARNING
-- expect: empty

SELECT QUERYID AS query_id, MSGSEQ AS msg_seq, STATUS AS msg_status,
       length(MSGTEXT) AS message_length, SITEID AS site, SUBJID AS subject,
       substr(MSGTEXT, 1, 80) AS message_start
FROM src_queries
WHERE length(MSGTEXT) > 255
ORDER BY query_id, CAST(MSGSEQ AS INTEGER)
