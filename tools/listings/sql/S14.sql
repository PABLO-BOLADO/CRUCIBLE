-- id: S14
-- title: Non-metric weight or height unit (LB / IN)
-- purpose: Lists VS rows where weight is in pounds or height in inches; these sites need unit normalisation before metric comparison.
-- severity: WARNING
-- expect: empty

SELECT xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid,
       FORMOID AS form, FORMSEQ AS form_seq, RECORDID AS record_id,
       WEIGHT, WEIGHTU AS weight_unit, HEIGHT, HEIGHTU AS height_unit
FROM src_VS
WHERE WEIGHTU = 'LB' OR HEIGHTU = 'IN'
ORDER BY site, subject, xpt_row
