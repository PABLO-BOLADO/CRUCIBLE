-- id: R15
-- title: Source attributes vs destination loaded attributes
-- purpose: Compares source attribute rows (whose target form exists in source data) with destination attributes loaded by the migration (load_no=1), in both directions.
-- severity: ERROR
-- expect: empty

WITH source_forms AS (
    SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_DM
    UNION ALL SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_VS
    UNION ALL SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_LBLOC
    UNION ALL SELECT SITEID, SUBJID, EVENTOID, FORMOID, FORMSEQ FROM src_SC
    UNION ALL SELECT SITEID, SUBJID, COALESCE(NULLIF(EVENTOID,''),'LOGS'), FORMOID, FORMSEQ FROM src_AE
    UNION ALL SELECT SITEID, SUBJID, COALESCE(NULLIF(EVENTOID,''),'LOGS'), FORMOID, FORMSEQ FROM src_CM
),
valid_src AS (
    SELECT a.SITEID AS site, a.SUBJID AS subject, LOWER(a.LEVEL) AS level,
           a.EVENTOID AS event_oid, a.FORMOID AS form, a.FORMSEQ AS form_seq,
           a.ATTRIBUTE AS attribute, a.VALUE AS value
    FROM src_attributes a
    WHERE (a.LEVEL = 'SUBJECT'
           AND EXISTS (SELECT 1 FROM src_DM d WHERE d.SITEID = a.SITEID AND d.SUBJID = a.SUBJID))
       OR (a.LEVEL = 'FORM'
           AND EXISTS (SELECT 1 FROM source_forms f
                       WHERE f.SITEID = a.SITEID AND f.SUBJID = a.SUBJID
                         AND f.EVENTOID = a.EVENTOID AND f.FORMOID = a.FORMOID
                         AND f.FORMSEQ = a.FORMSEQ))
),
dst_attrs AS (
    SELECT site, subject, level, event_group, form, form_seq, attribute, value
    FROM dst_attribute WHERE load_no = 1
)
SELECT 'SRC_ONLY' AS side, s.site, s.subject, s.level, s.event_oid, s.form, s.form_seq, s.attribute
FROM valid_src s
WHERE NOT EXISTS (
    SELECT 1 FROM dst_attrs d
    WHERE d.site = s.site AND d.subject = s.subject AND d.level = s.level
      AND d.attribute = s.attribute
      AND (s.level = 'subject'
           OR (d.event_group = s.event_oid AND d.form = s.form AND d.form_seq = CAST(s.form_seq AS INTEGER)))
)
UNION ALL
SELECT 'DST_ONLY', d.site, d.subject, d.level, d.event_group, d.form, d.form_seq, d.attribute
FROM dst_attrs d
WHERE NOT EXISTS (
    SELECT 1 FROM valid_src s
    WHERE s.site = d.site AND s.subject = d.subject AND s.level = d.level
      AND s.attribute = d.attribute
      AND (s.level = 'subject'
           OR (s.event_oid = d.event_group AND s.form = d.form AND CAST(s.form_seq AS INTEGER) = d.form_seq))
)
ORDER BY side, site, subject, form, form_seq, attribute
