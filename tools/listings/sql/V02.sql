-- id: V02
-- title: did_not_occur event with data or inconsistent attributes
-- purpose: Lists destination events flagged did_not_occur that still have an event date, a form, an item group, an item, or no dno_reason.
-- severity: ERROR
-- expect: empty

WITH bad AS (
    SELECT 'dno_with_event_date' AS issue, e.site, e.subject, e.event_group, e.event_group_seq, e.event, e.event_date, e.dno_reason
    FROM dst_event e WHERE e.did_not_occur = 1 AND e.event_date IS NOT NULL
    UNION ALL
    SELECT 'dno_with_form', e.site, e.subject, e.event_group, e.event_group_seq, e.event, e.event_date, e.dno_reason
    FROM dst_event e WHERE e.did_not_occur = 1 AND EXISTS (
        SELECT 1 FROM dst_form f WHERE f.site = e.site AND f.subject = e.subject
          AND f.event_group = e.event_group AND f.event_group_seq = e.event_group_seq AND f.event = e.event)
    UNION ALL
    SELECT 'dno_with_item_group', e.site, e.subject, e.event_group, e.event_group_seq, e.event, e.event_date, e.dno_reason
    FROM dst_event e WHERE e.did_not_occur = 1 AND EXISTS (
        SELECT 1 FROM dst_item_group g WHERE g.site = e.site AND g.subject = e.subject
          AND g.event_group = e.event_group AND g.event_group_seq = e.event_group_seq AND g.event = e.event)
    UNION ALL
    SELECT 'dno_with_item', e.site, e.subject, e.event_group, e.event_group_seq, e.event, e.event_date, e.dno_reason
    FROM dst_event e WHERE e.did_not_occur = 1 AND EXISTS (
        SELECT 1 FROM dst_item i WHERE i.site = e.site AND i.subject = e.subject
          AND i.event_group = e.event_group AND i.event_group_seq = e.event_group_seq AND i.event = e.event)
    UNION ALL
    SELECT 'dno_without_reason', e.site, e.subject, e.event_group, e.event_group_seq, e.event, e.event_date, e.dno_reason
    FROM dst_event e WHERE e.did_not_occur = 1 AND (e.dno_reason IS NULL OR TRIM(e.dno_reason) = '')
)
SELECT issue, site, subject, event_group, event_group_seq, event, event_date, dno_reason
FROM bad
ORDER BY issue, site, subject, event
