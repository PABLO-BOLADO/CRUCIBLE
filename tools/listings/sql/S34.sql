-- id: S34
-- title: Attribute references a form absent from source data
-- purpose: Lists source attribute rows whose target form (site, subject, event, form, form_seq) does not exist in any source CRF dataset.
-- severity: WARNING
-- expect: empty

WITH forms AS (
    SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_DM
    UNION ALL SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_VS
    UNION ALL SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_LBLOC
    UNION ALL SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_SC
    UNION ALL SELECT SITEID, SUBJID, COALESCE(NULLIF(EVENTOID,''),'LOGS'), FORMOID, FORMSEQ FROM src_AE
    UNION ALL SELECT SITEID, SUBJID, COALESCE(NULLIF(EVENTOID,''),'LOGS'), FORMOID, FORMSEQ FROM src_CM
)
SELECT a.csv_row, a.SITEID AS site, a.SUBJID AS subject, a.EVENTOID AS event_oid,
       a.FORMOID AS form, a.FORMSEQ AS form_seq, a.IGOID AS item_group,
       a.IGSEQ AS item_group_seq, a.ITEMOID AS item, a.LEVEL AS level,
       a.ATTRIBUTE AS attribute, a.VALUE AS value, a.USER AS attr_user,
       a.DATETIME_LOCAL AS attr_datetime
FROM src_attributes a
WHERE a.LEVEL = 'FORM'
  AND NOT EXISTS (
      SELECT 1 FROM forms f
      WHERE f.SITEID = a.SITEID AND f.SUBJID = a.SUBJID
        AND f.EVENTOID = a.EVENTOID AND f.FORMOID = a.FORMOID
        AND f.FORMSEQ = a.FORMSEQ
  )
ORDER BY a.csv_row
