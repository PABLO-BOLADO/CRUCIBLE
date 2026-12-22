-- id: R09
-- title: Source form row counts vs destination forms adjusted for close act unloaded rows
-- purpose: For the form-like mappings (AE, CM, DM, SC, VS) checks source_rows - destination_loaded_forms equals close-act unloaded rows (ARCHIVED_ONLY + NOT_SENT + HELD + DEST_REJECTED).
-- severity: ERROR
-- expect: empty

WITH src_counts(mapping, source_rows) AS (
    SELECT 'AE->AE', COUNT(*) FROM src_AE
    UNION ALL SELECT 'CM->CM', COUNT(*) FROM src_CM
    UNION ALL SELECT 'DM->DM', COUNT(*) FROM src_DM
    UNION ALL SELECT 'SC->SC', COUNT(*) FROM src_SC
    UNION ALL SELECT 'VS->VS', COUNT(*) FROM src_VS
),
dst AS (
    SELECT 'AE->AE' AS mapping, COUNT(*) AS dst_loaded FROM dst_form WHERE form = 'AE' AND load_no = 1
    UNION ALL SELECT 'CM->CM', COUNT(*) FROM dst_form WHERE form = 'CM' AND load_no = 1
    UNION ALL SELECT 'DM->DM', COUNT(*) FROM dst_form WHERE form = 'DM' AND load_no = 1
    UNION ALL SELECT 'SC->SC', COUNT(*) FROM dst_form WHERE form = 'SC' AND load_no = 1
    UNION ALL SELECT 'VS->VS', COUNT(*) FROM dst_form WHERE form = 'VS' AND load_no = 1
),
act AS (
    SELECT mapping,
           SUM(CASE WHEN status IN ('ARCHIVED_ONLY','NOT_SENT','HELD','DEST_REJECTED') THEN rows ELSE 0 END) AS act_unloaded
    FROM act_final_row_status GROUP BY mapping
)
SELECT s.mapping, s.source_rows, d.dst_loaded,
       s.source_rows - d.dst_loaded AS unloaded_rows, a.act_unloaded
FROM src_counts s
JOIN dst d ON d.mapping = s.mapping
JOIN act a ON a.mapping = s.mapping
WHERE s.source_rows - d.dst_loaded <> a.act_unloaded
ORDER BY s.mapping
