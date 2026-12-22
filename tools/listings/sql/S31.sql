-- id: S31
-- title: Legacy query at FORM or SUBJECT level
-- purpose: Lists query threads whose level is FORM or SUBJECT; the target migration template carries only ITEM and EVENT queries.
-- severity: WARNING
-- expect: empty

SELECT DISTINCT QUERYID AS query_id, LEVEL AS level, SITEID AS site, SUBJID AS subject,
       EVENTOID AS event_oid, FORMOID AS form, ITEMOID AS item
FROM src_queries
WHERE LEVEL IN ('FORM','SUBJECT')
ORDER BY query_id
