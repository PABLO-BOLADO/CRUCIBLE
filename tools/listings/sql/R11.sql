-- id: R11
-- title: Destination migrated forms not traceable to a source record
-- purpose: Lists migrated destination forms whose source_id is not a source RECORDID in the expected dataset (LB forms use LBLOC record ids when present).
-- severity: ERROR
-- expect: empty

WITH checks AS (
    SELECT 'AE' AS form, f.site, f.subject, f.event_group, f.event, f.form_seq, f.source_id
    FROM dst_form f WHERE f.load_no = 1 AND f.form = 'AE'
      AND NOT EXISTS (SELECT 1 FROM src_AE s WHERE s.RECORDID = f.source_id)
    UNION ALL
    SELECT 'CM', f.site, f.subject, f.event_group, f.event, f.form_seq, f.source_id
    FROM dst_form f WHERE f.load_no = 1 AND f.form = 'CM'
      AND NOT EXISTS (SELECT 1 FROM src_CM s WHERE s.RECORDID = f.source_id)
    UNION ALL
    SELECT 'DM', f.site, f.subject, f.event_group, f.event, f.form_seq, f.source_id
    FROM dst_form f WHERE f.load_no = 1 AND f.form = 'DM'
      AND NOT EXISTS (SELECT 1 FROM src_DM s WHERE s.RECORDID = f.source_id)
    UNION ALL
    SELECT 'SC', f.site, f.subject, f.event_group, f.event, f.form_seq, f.source_id
    FROM dst_form f WHERE f.load_no = 1 AND f.form = 'SC'
      AND NOT EXISTS (SELECT 1 FROM src_SC s WHERE s.RECORDID = f.source_id)
    UNION ALL
    SELECT 'VS', f.site, f.subject, f.event_group, f.event, f.form_seq, f.source_id
    FROM dst_form f WHERE f.load_no = 1 AND f.form = 'VS'
      AND NOT EXISTS (SELECT 1 FROM src_VS s WHERE s.RECORDID = f.source_id)
    UNION ALL
    SELECT 'LB', f.site, f.subject, f.event_group, f.event, f.form_seq, f.source_id
    FROM dst_form f WHERE f.load_no = 1 AND f.form = 'LB' AND f.source_id IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM src_LBLOC s WHERE s.RECORDID = f.source_id)
)
SELECT form, site, subject, event_group, event, form_seq, source_id
FROM checks
ORDER BY form, site, subject, form_seq
