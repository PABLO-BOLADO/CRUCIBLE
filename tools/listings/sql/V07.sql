-- id: V07
-- title: Destination audit trail summary by action
-- purpose: Summarises the destination audit trail per action: number of rows, distinct objects, sequence and time bounds.
-- severity: INFO
-- expect: rows

SELECT action, COUNT(*) AS audit_rows, COUNT(DISTINCT object_key) AS distinct_objects,
       MIN(seq) AS first_seq, MAX(seq) AS last_seq,
       MIN(time) AS first_time, MAX(time) AS last_time
FROM dst_vault_audit
GROUP BY action
ORDER BY action
