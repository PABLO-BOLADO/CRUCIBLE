-- id: S21
-- title: Invalid UTF-8 byte sequence in XPT character data
-- purpose: Lists character cells whose raw XPT bytes are not valid UTF-8; the table values are shown decoded as latin-1.
-- severity: ERROR
-- expect: empty

SELECT dataset, xpt_row, column_name, raw_bytes_hex, latin1_value
FROM src_encoding_issues
ORDER BY dataset, xpt_row, column_name
