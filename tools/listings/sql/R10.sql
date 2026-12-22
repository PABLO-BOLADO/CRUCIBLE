-- id: R10
-- title: Source form records absent from destination loaded forms
-- purpose: Inventory of source CRF records whose RECORDID is not linked as source_id of a migrated destination form (archived-only rows; duplicate NOT_SENT rows share the loaded record id).
-- severity: INFO
-- expect: rows

SELECT 'AE' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
       s.EVENTOID AS event_oid, s.FORMOID AS form, s.FORMSEQ AS form_seq, s.RECORDID AS record_id
FROM src_AE s
WHERE NOT EXISTS (SELECT 1 FROM dst_form f WHERE f.load_no = 1 AND f.form = 'AE' AND f.source_id = s.RECORDID)
UNION ALL
SELECT 'CM', s.xpt_row, s.SITEID, s.SUBJID, s.EVENTOID, s.FORMOID, s.FORMSEQ, s.RECORDID
FROM src_CM s
WHERE NOT EXISTS (SELECT 1 FROM dst_form f WHERE f.load_no = 1 AND f.form = 'CM' AND f.source_id = s.RECORDID)
UNION ALL
SELECT 'DM', s.xpt_row, s.SITEID, s.SUBJID, s.EVENTOID, s.FORMOID, s.FORMSEQ, s.RECORDID
FROM src_DM s
WHERE NOT EXISTS (SELECT 1 FROM dst_form f WHERE f.load_no = 1 AND f.form = 'DM' AND f.source_id = s.RECORDID)
UNION ALL
SELECT 'SC', s.xpt_row, s.SITEID, s.SUBJID, s.EVENTOID, s.FORMOID, s.FORMSEQ, s.RECORDID
FROM src_SC s
WHERE NOT EXISTS (SELECT 1 FROM dst_form f WHERE f.load_no = 1 AND f.form = 'SC' AND f.source_id = s.RECORDID)
UNION ALL
SELECT 'VS', s.xpt_row, s.SITEID, s.SUBJID, s.EVENTOID, s.FORMOID, s.FORMSEQ, s.RECORDID
FROM src_VS s
WHERE NOT EXISTS (SELECT 1 FROM dst_form f WHERE f.load_no = 1 AND f.form = 'VS' AND f.source_id = s.RECORDID)
ORDER BY dataset, site, subject, xpt_row
