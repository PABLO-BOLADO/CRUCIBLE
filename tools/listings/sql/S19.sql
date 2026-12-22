-- id: S19
-- title: AETERM continuation exceeds the 200-character field width
-- purpose: Lists AE rows where the free-text term plus its continuation column is longer than 200 characters; the term is truncated across columns.
-- severity: ERROR
-- expect: empty

SELECT xpt_row, SITEID AS site, SUBJID AS subject, EVENTOID AS event_oid,
       FORMOID AS form, FORMSEQ AS form_seq, RECORDID AS record_id,
       length(AETERM) AS aeterm_length, length(AETERM2) AS aeterm2_length,
       length(AETERM) + length(AETERM2) AS combined_length
FROM src_AE
WHERE length(AETERM) + length(AETERM2) > 200
ORDER BY site, subject, xpt_row
