-- id: R05
-- title: Source DM subjects with no migrated destination form
-- purpose: Inventory of source DM subjects absent from migrated destination forms (B_poor: the two archived DEST_COLLISION subjects, matching DM->DM ARCHIVED_ONLY=2).
-- severity: INFO
-- expect: rows

SELECT d.SITEID AS site, d.SUBJID AS subject, d.xpt_row AS source_xpt_row,
       d.RECORDID AS source_record_id,
       CASE WHEN EXISTS (SELECT 1 FROM dst_subject s WHERE s.site = d.SITEID AND s.subject = d.SUBJID)
            THEN 1 ELSE 0 END AS destination_subject_row_present,
       CASE WHEN EXISTS (SELECT 1 FROM dst_form f WHERE f.load_no = 1 AND f.site = d.SITEID AND f.subject = d.SUBJID)
            THEN 1 ELSE 0 END AS destination_migrated_form_present
FROM src_DM d
WHERE NOT EXISTS (
    SELECT 1 FROM dst_form f
    WHERE f.load_no = 1 AND f.site = d.SITEID AND f.subject = d.SUBJID
)
ORDER BY site, subject
