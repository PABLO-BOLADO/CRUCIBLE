-- id: S32
-- title: Legacy query thread with consecutive ANSWERED messages
-- purpose: Lists threads containing two consecutive messages with status ANSWERED, an inconsistent state sequence.
-- severity: WARNING
-- expect: empty

WITH seq AS (
    SELECT QUERYID, SITEID, SUBJID, CAST(MSGSEQ AS INTEGER) AS msg_seq, STATUS,
           LAG(STATUS) OVER (PARTITION BY QUERYID ORDER BY CAST(MSGSEQ AS INTEGER)) AS prev_status,
           LAG(CAST(MSGSEQ AS INTEGER)) OVER (PARTITION BY QUERYID ORDER BY CAST(MSGSEQ AS INTEGER)) AS prev_seq
    FROM src_queries
)
SELECT QUERYID AS query_id, SITEID AS site, SUBJID AS subject,
       prev_seq AS previous_msg_seq, msg_seq AS msg_seq, STATUS AS msg_status
FROM seq
WHERE STATUS = 'ANSWERED' AND prev_status = 'ANSWERED'
ORDER BY query_id, msg_seq
