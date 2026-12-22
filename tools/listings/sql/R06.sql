-- id: R06
-- title: Destination migrated subjects absent from source DM
-- purpose: Checks that every subject present on migrated destination forms has a DM record in the source package.
-- severity: ERROR
-- expect: empty

SELECT DISTINCT f.site, f.subject
FROM dst_form f
WHERE f.load_no = 1
  AND NOT EXISTS (
      SELECT 1 FROM src_DM d WHERE d.SITEID = f.site AND d.SUBJID = f.subject
  )
ORDER BY f.site, f.subject
