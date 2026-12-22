-- id: S36
-- title: ODM ItemData without an AuditRecord
-- purpose: Lists ODM ItemData elements that have no AuditRecord, i.e. source transactions with unknown provenance.
-- severity: WARNING
-- expect: empty

SELECT dataset, record_id, site, subject, event_oid, event_seq, form_oid, form_seq,
       item_group_oid, item_group_seq, item_oid, transaction_type, value
FROM src_odm_items
WHERE audit_records = 0
ORDER BY dataset, site, subject, record_id, seq
