-- id: V06
-- title: Migrated destination items with incomplete source provenance
-- purpose: Lists destination items loaded by the migration (load_no=1) whose source_system or source_id is null; a provenance gap hinders traceability back to the legacy record.
-- severity: WARNING
-- expect: empty

SELECT site, subject, event_group, event_group_seq, event, form, form_seq,
       item_group, item_group_seq, item, written_by, source_system, source_id, load_no
FROM dst_item
WHERE load_no = 1 AND (source_system IS NULL OR source_id IS NULL)
ORDER BY form, site, subject, event_group, event_group_seq, event, form_seq,
         item_group, item_group_seq, item
