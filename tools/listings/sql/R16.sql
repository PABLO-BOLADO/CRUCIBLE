-- id: R16
-- title: Value-by-value comparison of direct-mapped items
-- purpose: Compares source and destination values for trim-only template mappings where per-item provenance exists: CM.CMINDC -> CM.CMINDC and LBLOC.LBORNRLO/LBORNRHI -> LB.LBORNRLO/LBORNRHI (matched by destination item.source_id = source RECORDID).
-- severity: ERROR
-- expect: empty

WITH pairs AS (
    SELECT 'CM' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, 'CMINDC' AS item, s.CMINDC AS source_value, i.value AS destination_value
    FROM src_CM s
    JOIN dst_item i ON i.load_no = 1 AND i.form = 'CM' AND i.item = 'CMINDC' AND i.source_id = s.RECORDID
    UNION ALL
    SELECT 'LBLOC', s.xpt_row, s.SITEID, s.SUBJID, s.RECORDID, 'LBORNRLO', s.LBORNRLO, i.value
    FROM src_LBLOC s
    JOIN dst_item i ON i.load_no = 1 AND i.form = 'LB' AND i.item = 'LBORNRLO' AND i.source_id = s.RECORDID
    UNION ALL
    SELECT 'LBLOC', s.xpt_row, s.SITEID, s.SUBJID, s.RECORDID, 'LBORNRHI', s.LBORNRHI, i.value
    FROM src_LBLOC s
    JOIN dst_item i ON i.load_no = 1 AND i.form = 'LB' AND i.item = 'LBORNRHI' AND i.source_id = s.RECORDID
)
SELECT dataset, xpt_row, site, subject, record_id, item, source_value, destination_value
FROM pairs
WHERE TRIM(COALESCE(source_value, '')) <> TRIM(COALESCE(destination_value, ''))
ORDER BY dataset, site, subject, xpt_row, item
