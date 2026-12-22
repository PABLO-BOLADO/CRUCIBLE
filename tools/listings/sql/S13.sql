-- id: S13
-- title: Physiological range outlier in vital signs
-- purpose: Unit-aware plausibility ranges for blood pressure, pulse, temperature, weight and height; reports each offending measurement.
-- severity: ERROR
-- expect: empty

WITH checks AS (
    SELECT xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid, FORMOID AS form, RECORDID AS record_id,
           'SYSBP' AS measure, SYSBP AS value, SYSBPU AS unit, '60-260 mmHg' AS allowed_range
    FROM src_VS
    WHERE TRIM(COALESCE(SYSBP, '')) <> '' AND SYSBP NOT GLOB '*[^0-9.-]*'
      AND (CAST(SYSBP AS REAL) < 60 OR CAST(SYSBP AS REAL) > 260)
    UNION ALL
    SELECT xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID,
           'DIABP', DIABP, DIABPU, '30-160 mmHg'
    FROM src_VS
    WHERE TRIM(COALESCE(DIABP, '')) <> '' AND DIABP NOT GLOB '*[^0-9.-]*'
      AND (CAST(DIABP AS REAL) < 30 OR CAST(DIABP AS REAL) > 160)
    UNION ALL
    SELECT xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID,
           'PULSE', PULSE, PULSEU, '30-220 beats/min'
    FROM src_VS
    WHERE TRIM(COALESCE(PULSE, '')) <> '' AND PULSE NOT GLOB '*[^0-9.-]*'
      AND (CAST(PULSE AS REAL) < 30 OR CAST(PULSE AS REAL) > 220)
    UNION ALL
    SELECT xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID,
           'TEMP', TEMP, TEMPU, '30-45 C'
    FROM src_VS
    WHERE TRIM(COALESCE(TEMP, '')) <> '' AND TEMP NOT GLOB '*[^0-9.-]*' AND TEMPU = 'C'
      AND (CAST(TEMP AS REAL) < 30 OR CAST(TEMP AS REAL) > 45)
    UNION ALL
    SELECT xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID,
           'WEIGHT', WEIGHT, WEIGHTU, '25-300 kg / 55-660 LB'
    FROM src_VS
    WHERE TRIM(COALESCE(WEIGHT, '')) <> '' AND WEIGHT NOT GLOB '*[^0-9.-]*'
      AND ((WEIGHTU = 'kg' AND (CAST(WEIGHT AS REAL) < 25 OR CAST(WEIGHT AS REAL) > 300))
        OR (WEIGHTU = 'LB' AND (CAST(WEIGHT AS REAL) < 55 OR CAST(WEIGHT AS REAL) > 660)))
    UNION ALL
    SELECT xpt_row, SITEID, SUBJID, EVENTOID, FORMOID, RECORDID,
           'HEIGHT', HEIGHT, HEIGHTU, '100-230 cm / 40-90 IN'
    FROM src_VS
    WHERE TRIM(COALESCE(HEIGHT, '')) <> '' AND HEIGHT NOT GLOB '*[^0-9.-]*'
      AND ((HEIGHTU = 'cm' AND (CAST(HEIGHT AS REAL) < 100 OR CAST(HEIGHT AS REAL) > 230))
        OR (HEIGHTU = 'IN' AND (CAST(HEIGHT AS REAL) < 40 OR CAST(HEIGHT AS REAL) > 90)))
)
SELECT 'VS' AS dataset, xpt_row, site, subject, event_oid, form, record_id, measure, value, unit, allowed_range
FROM checks
ORDER BY site, subject, xpt_row, measure
