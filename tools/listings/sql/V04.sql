-- id: V04
-- title: Destination load report rejection rows
-- purpose: Lists any rejection or warning rows recorded in destination load_report.
-- severity: ERROR
-- expect: empty

SELECT load_no, sheet, seq, object_level, object_key, reason, detail
FROM dst_load_report
ORDER BY load_no, sheet, seq
