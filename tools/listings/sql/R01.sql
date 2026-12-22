-- id: R01
-- title: Source dataset row counts vs close act final row status
-- purpose: Compares each source dataset row count (datasets represented in close_act.final_row_status) with the total rows in act_final_row_status; SV maps to events and has no row-status mapping.
-- severity: ERROR
-- expect: empty

WITH src_counts(dataset, source_rows) AS (
    SELECT 'AE', COUNT(*) FROM src_AE
    UNION ALL SELECT 'CM', COUNT(*) FROM src_CM
    UNION ALL SELECT 'DM', COUNT(*) FROM src_DM
    UNION ALL SELECT 'LB', COUNT(*) FROM src_LB
    UNION ALL SELECT 'LBLOC', COUNT(*) FROM src_LBLOC
    UNION ALL SELECT 'SC', COUNT(*) FROM src_SC
    UNION ALL SELECT 'VS', COUNT(*) FROM src_VS
),
act AS (
    SELECT source_dataset AS dataset, SUM(rows) AS act_rows
    FROM act_final_row_status
    GROUP BY source_dataset
)
SELECT s.dataset, s.source_rows, COALESCE(a.act_rows, 0) AS act_rows,
       s.source_rows - COALESCE(a.act_rows, 0) AS difference
FROM src_counts s
LEFT JOIN act a ON a.dataset = s.dataset
WHERE s.source_rows <> COALESCE(a.act_rows, 0)
ORDER BY s.dataset
