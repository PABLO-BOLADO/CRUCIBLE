-- id: V03
-- title: Duplicate destination records or source identifiers
-- purpose: Checks destination tables for duplicated source identifiers, duplicated attribute keys and duplicated query message keys.
-- severity: ERROR
-- expect: empty

WITH dups AS (
    SELECT 'dst_form' AS table_name, form || '|' || site || '|' || subject || '|' || source_id AS duplicate_key, COUNT(*) AS rows_found
    FROM dst_form
    WHERE load_no = 1 AND source_id IS NOT NULL
    GROUP BY form, site, subject, source_id HAVING COUNT(*) > 1
    UNION ALL
    SELECT 'dst_item', form || '|' || site || '|' || subject || '|' || item || '|' || source_id, COUNT(*)
    FROM dst_item
    WHERE load_no = 1 AND source_id IS NOT NULL
    GROUP BY form, site, subject, item, source_id HAVING COUNT(*) > 1
    UNION ALL
    SELECT 'dst_attribute', object_key || '|' || attribute, COUNT(*)
    FROM dst_attribute
    GROUP BY object_key, attribute HAVING COUNT(*) > 1
    UNION ALL
    SELECT 'dst_query_message', query_id || '|' || seq, COUNT(*)
    FROM dst_query_message
    GROUP BY query_id, seq HAVING COUNT(*) > 1
    UNION ALL
    SELECT 'dst_query', query_id, COUNT(*)
    FROM dst_query
    GROUP BY query_id HAVING COUNT(*) > 1
)
SELECT table_name, duplicate_key, rows_found
FROM dups
ORDER BY table_name, duplicate_key
