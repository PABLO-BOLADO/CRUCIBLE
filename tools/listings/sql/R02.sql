-- id: R02
-- title: Close act loaded rows vs destination loaded records
-- purpose: Compares the LOADED_* rows per close-act mapping with the records actually present in destination (forms for CRF datasets; LB item groups tagged CENTRAL for LB->LB and LOCAL for LBLOC->LB).
-- severity: ERROR
-- expect: empty

WITH act AS (
    SELECT mapping,
           SUM(CASE WHEN status LIKE 'LOADED_%' THEN rows ELSE 0 END) AS act_loaded
    FROM act_final_row_status
    GROUP BY mapping
),
dst(mapping, dst_loaded) AS (
    SELECT 'AE->AE', COUNT(*) FROM dst_form WHERE form = 'AE' AND load_no = 1
    UNION ALL SELECT 'CM->CM', COUNT(*) FROM dst_form WHERE form = 'CM' AND load_no = 1
    UNION ALL SELECT 'DM->DM', COUNT(*) FROM dst_form WHERE form = 'DM' AND load_no = 1
    UNION ALL SELECT 'SC->SC', COUNT(*) FROM dst_form WHERE form = 'SC' AND load_no = 1
    UNION ALL SELECT 'VS->VS', COUNT(*) FROM dst_form WHERE form = 'VS' AND load_no = 1
    UNION ALL
    SELECT 'LB->LB', COUNT(*)
    FROM dst_item_group g
    WHERE g.form = 'LB' AND g.load_no = 1
      AND EXISTS (
          SELECT 1 FROM dst_item i
          WHERE i.site = g.site AND i.subject = g.subject
            AND i.event_group = g.event_group AND i.event_group_seq = g.event_group_seq
            AND i.event = g.event AND i.form = g.form AND i.form_seq = g.form_seq
            AND i.item_group = g.item_group AND i.item_group_seq = g.item_group_seq
            AND i.item = 'LBSRC' AND i.value = 'CENTRAL'
      )
    UNION ALL
    SELECT 'LBLOC->LB', COUNT(*)
    FROM dst_item_group g
    WHERE g.form = 'LB' AND g.load_no = 1
      AND EXISTS (
          SELECT 1 FROM dst_item i
          WHERE i.site = g.site AND i.subject = g.subject
            AND i.event_group = g.event_group AND i.event_group_seq = g.event_group_seq
            AND i.event = g.event AND i.form = g.form AND i.form_seq = g.form_seq
            AND i.item_group = g.item_group AND i.item_group_seq = g.item_group_seq
            AND i.item = 'LBSRC' AND i.value = 'LOCAL'
      )
)
SELECT a.mapping, a.act_loaded, COALESCE(d.dst_loaded, 0) AS dst_loaded,
       a.act_loaded - COALESCE(d.dst_loaded, 0) AS difference
FROM act a
LEFT JOIN dst d ON d.mapping = a.mapping
WHERE a.act_loaded <> COALESCE(d.dst_loaded, 0)
ORDER BY a.mapping
