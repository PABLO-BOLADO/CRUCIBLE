-- id: V08
-- title: Destination empty containers
-- purpose: Lists migrated destination events (occurred), forms and item groups that contain no child records.
-- severity: WARNING
-- expect: empty

WITH empty_nodes AS (
    SELECT 'occurred_event_without_form' AS issue, e.site, e.subject, e.event_group, e.event_group_seq, e.event, CAST(e.event_date AS TEXT) AS detail
    FROM dst_event e
    WHERE e.did_not_occur = 0 AND NOT EXISTS (
        SELECT 1 FROM dst_form f WHERE f.site = e.site AND f.subject = e.subject
          AND f.event_group = e.event_group AND f.event_group_seq = e.event_group_seq AND f.event = e.event)
    UNION ALL
    SELECT 'form_without_item_group', f.site, f.subject, f.event_group, f.event_group_seq, f.event, f.form
    FROM dst_form f
    WHERE NOT EXISTS (
        SELECT 1 FROM dst_item_group g WHERE g.site = f.site AND g.subject = f.subject
          AND g.event_group = f.event_group AND g.event_group_seq = f.event_group_seq
          AND g.event = f.event AND g.form = f.form AND g.form_seq = f.form_seq)
    UNION ALL
    SELECT 'item_group_without_item', g.site, g.subject, g.event_group, g.event_group_seq, g.event, g.item_group
    FROM dst_item_group g
    WHERE NOT EXISTS (
        SELECT 1 FROM dst_item i WHERE i.site = g.site AND i.subject = g.subject
          AND i.event_group = g.event_group AND i.event_group_seq = g.event_group_seq
          AND i.event = g.event AND i.form = g.form AND i.form_seq = g.form_seq
          AND i.item_group = g.item_group AND i.item_group_seq = g.item_group_seq)
)
SELECT issue, site, subject, event_group, event_group_seq, event, detail
FROM empty_nodes
ORDER BY issue, site, subject, event_group, event_group_seq, event
