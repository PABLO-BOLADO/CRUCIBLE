-- id: R03
-- title: Close act row outcomes vs final row status aggregation
-- purpose: Cross-checks close_act.row_outcomes against the matching totals derived from close_act.final_row_status (LOADED*, ARCHIVED_ONLY, NOT_SENT, HELD+DEST_REJECTED).
-- severity: ERROR
-- expect: empty

WITH agg AS (
    SELECT
        SUM(CASE WHEN status LIKE 'LOADED_%' THEN rows ELSE 0 END) AS loaded_rows,
        SUM(CASE WHEN status = 'ARCHIVED_ONLY' THEN rows ELSE 0 END) AS archived_rows,
        SUM(CASE WHEN status = 'NOT_SENT' THEN rows ELSE 0 END) AS not_sent_rows,
        SUM(CASE WHEN status IN ('HELD','DEST_REJECTED') THEN rows ELSE 0 END) AS held_rejected_rows
    FROM act_final_row_status
),
outcomes AS (
    SELECT
        COALESCE(SUM(CASE WHEN outcome = 'LOADED' THEN rows ELSE 0 END), 0) AS loaded_rows,
        COALESCE(SUM(CASE WHEN outcome = 'SPONSOR_DECLINED' THEN rows ELSE 0 END), 0) AS sponsor_declined_rows,
        COALESCE(SUM(CASE WHEN outcome = 'NO_INFORMATION' THEN rows ELSE 0 END), 0) AS no_information_rows,
        COALESCE(SUM(CASE WHEN outcome = 'QUARANTINED' THEN rows ELSE 0 END), 0) AS quarantined_rows
    FROM act_row_outcomes
)
SELECT 'LOADED' AS outcome, a.loaded_rows AS from_final_status, o.loaded_rows AS from_row_outcomes
FROM agg a CROSS JOIN outcomes o WHERE a.loaded_rows <> o.loaded_rows
UNION ALL
SELECT 'SPONSOR_DECLINED', a.archived_rows, o.sponsor_declined_rows
FROM agg a CROSS JOIN outcomes o WHERE a.archived_rows <> o.sponsor_declined_rows
UNION ALL
SELECT 'NO_INFORMATION', a.not_sent_rows, o.no_information_rows
FROM agg a CROSS JOIN outcomes o WHERE a.not_sent_rows <> o.no_information_rows
UNION ALL
SELECT 'QUARANTINED', a.held_rejected_rows, o.quarantined_rows
FROM agg a CROSS JOIN outcomes o WHERE a.held_rejected_rows <> o.quarantined_rows
ORDER BY outcome
