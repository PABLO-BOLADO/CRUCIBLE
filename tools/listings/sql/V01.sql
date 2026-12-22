-- id: V01
-- title: Referential orphans in the destination hierarchy
-- purpose: Checks that destination events, event groups, forms, item groups, items, attributes, queries and query messages are attached to their parents.
-- severity: ERROR
-- expect: empty

WITH orphans AS (
    SELECT 'event_without_event_group' AS issue, e.site, e.subject, e.event_group, e.event, NULL AS form, NULL AS item_group, NULL AS item, NULL AS query_id
    FROM dst_event e
    WHERE NOT EXISTS (
        SELECT 1 FROM dst_event_group g
        WHERE g.site = e.site AND g.subject = e.subject
          AND g.event_group = e.event_group AND g.event_group_seq = e.event_group_seq
    )
    UNION ALL
    SELECT 'event_group_without_subject', g.site, g.subject, g.event_group, NULL, NULL, NULL, NULL, NULL
    FROM dst_event_group g
    WHERE NOT EXISTS (SELECT 1 FROM dst_subject s WHERE s.site = g.site AND s.subject = g.subject)
    UNION ALL
    SELECT 'form_without_event', f.site, f.subject, f.event_group, f.event, f.form, NULL, NULL, NULL
    FROM dst_form f
    WHERE NOT EXISTS (
        SELECT 1 FROM dst_event e
        WHERE e.site = f.site AND e.subject = f.subject AND e.event_group = f.event_group
          AND e.event_group_seq = f.event_group_seq AND e.event = f.event
    )
    UNION ALL
    SELECT 'item_group_without_form', g.site, g.subject, g.event_group, g.event, g.form, g.item_group, NULL, NULL
    FROM dst_item_group g
    WHERE NOT EXISTS (
        SELECT 1 FROM dst_form f
        WHERE f.site = g.site AND f.subject = g.subject AND f.event_group = g.event_group
          AND f.event_group_seq = g.event_group_seq AND f.event = g.event AND f.form = g.form
          AND f.form_seq = g.form_seq
    )
    UNION ALL
    SELECT 'item_without_item_group', i.site, i.subject, i.event_group, i.event, i.form, i.item_group, i.item, NULL
    FROM dst_item i
    WHERE NOT EXISTS (
        SELECT 1 FROM dst_item_group g
        WHERE g.site = i.site AND g.subject = i.subject AND g.event_group = i.event_group
          AND g.event_group_seq = i.event_group_seq AND g.event = i.event AND g.form = i.form
          AND g.form_seq = i.form_seq AND g.item_group = i.item_group AND g.item_group_seq = i.item_group_seq
    )
    UNION ALL
    SELECT 'form_attribute_without_form', a.site, a.subject, a.event_group, a.event, a.form, a.item_group, a.item, NULL
    FROM dst_attribute a
    WHERE a.level = 'form' AND NOT EXISTS (
        SELECT 1 FROM dst_form f
        WHERE f.site = a.site AND f.subject = a.subject AND f.event_group = a.event_group
          AND f.event_group_seq = a.event_group_seq AND f.event = a.event AND f.form = a.form
          AND f.form_seq = a.form_seq
    )
    UNION ALL
    SELECT 'subject_attribute_without_subject', a.site, a.subject, NULL, NULL, NULL, NULL, NULL, NULL
    FROM dst_attribute a
    WHERE a.level = 'subject'
      AND NOT EXISTS (SELECT 1 FROM dst_subject s WHERE s.site = a.site AND s.subject = a.subject)
    UNION ALL
    SELECT 'query_message_without_query', NULL, NULL, NULL, NULL, NULL, NULL, NULL, m.query_id
    FROM dst_query_message m
    WHERE NOT EXISTS (SELECT 1 FROM dst_query q WHERE q.query_id = m.query_id)
    UNION ALL
    SELECT 'query_without_subject', q.site, q.subject, q.event_group, q.event, q.form, q.item_group, q.item, q.query_id
    FROM dst_query q
    WHERE q.site IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM dst_subject s WHERE s.site = q.site AND s.subject = q.subject)
    UNION ALL
    SELECT 'query_item_without_item', q.site, q.subject, q.event_group, q.event, q.form, q.item_group, q.item, q.query_id
    FROM dst_query q
    WHERE q.level = 'item' AND q.item IS NOT NULL
      AND NOT EXISTS (
          SELECT 1 FROM dst_item i
          WHERE i.site = q.site AND i.subject = q.subject AND i.event_group = q.event_group
            AND i.event_group_seq = q.event_group_seq AND i.event = q.event AND i.form = q.form
            AND i.form_seq = q.form_seq AND i.item_group = q.item_group
            AND i.item_group_seq = q.item_group_seq AND i.item = q.item
      )
)
SELECT issue, site, subject, event_group, event, form, item_group, item, query_id
FROM orphans
ORDER BY issue, site, subject, query_id
