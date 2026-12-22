-- id: S35
-- title: ODM latest transaction value differs from XPT value
-- purpose: Compares the last ItemData transaction per record/item in odm.xml with the XPT source cell (AETERM includes AETERM2); cells with invalid UTF-8 bytes are excluded (see S21).
-- severity: ERROR
-- expect: empty

WITH odm_last AS (
    SELECT o.*
    FROM src_odm_items o
    WHERE o.seq = (
        SELECT MAX(o2.seq) FROM src_odm_items o2
        WHERE o2.record_id = o.record_id AND o2.item_oid = o.item_oid
    )
),
vals AS (
    SELECT 'DM' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, o.item_oid, CASE o.item_oid
             WHEN 'AGE' THEN s.AGE WHEN 'AGEU' THEN s.AGEU WHEN 'ARMCD' THEN s.ARMCD
             WHEN 'BRTHDAT' THEN s.BRTHDAT WHEN 'COUNTRY' THEN s.COUNTRY
             WHEN 'ETHNIC' THEN s.ETHNIC WHEN 'ETHNIC_OTHER_TEXT' THEN s.ETHOTH
             WHEN 'RACE' THEN s.RACE WHEN 'RFICDAT' THEN s.RFICDAT WHEN 'SEX' THEN s.SEX
           END AS xpt_value,
           o.value_latin1 AS odm_last_value, o.value AS odm_value_display,
           o.transaction_type AS odm_transaction_type, CASE o.item_oid WHEN 'ETHNIC_OTHER_TEXT' THEN 'ETHOTH' ELSE o.item_oid END AS source_column
    FROM src_DM s
    JOIN odm_last o ON o.record_id = s.RECORDID AND o.dataset = 'DM' UNION ALL 
    SELECT 'VS' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, o.item_oid, CASE o.item_oid
             WHEN 'DIABP' THEN s.DIABP WHEN 'DIABPU' THEN s.DIABPU
             WHEN 'HEIGHT' THEN s.HEIGHT WHEN 'HEIGHTU' THEN s.HEIGHTU
             WHEN 'PULSE' THEN s.PULSE WHEN 'PULSEU' THEN s.PULSEU
             WHEN 'SYSBP' THEN s.SYSBP WHEN 'SYSBPU' THEN s.SYSBPU
             WHEN 'TEMP' THEN s.TEMP WHEN 'TEMPU' THEN s.TEMPU
             WHEN 'VSPERF' THEN s.VSPERF WHEN 'VSPOS' THEN s.VSPOS
             WHEN 'VSTIM' THEN s.VSTIM WHEN 'WEIGHT' THEN s.WEIGHT WHEN 'WEIGHTU' THEN s.WEIGHTU
           END AS xpt_value,
           o.value_latin1 AS odm_last_value, o.value AS odm_value_display,
           o.transaction_type AS odm_transaction_type, o.item_oid AS source_column
    FROM src_VS s
    JOIN odm_last o ON o.record_id = s.RECORDID AND o.dataset = 'VS' UNION ALL 
    SELECT 'AE' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, o.item_oid, CASE o.item_oid
             WHEN 'AEACN' THEN s.AEACN WHEN 'AECONTRT' THEN s.AECONTRT
             WHEN 'AEENDAT' THEN s.AEENDAT WHEN 'AEONGO' THEN s.AEONGO
             WHEN 'AEOUT' THEN s.AEOUT WHEN 'AEREL' THEN s.AEREL
             WHEN 'AESCONG' THEN s.AESCONG WHEN 'AESDISAB' THEN s.AESDISAB
             WHEN 'AESDTH' THEN s.AESDTH WHEN 'AESER' THEN s.AESER
             WHEN 'AESEV' THEN s.AESEV WHEN 'AESHOSP' THEN s.AESHOSP
             WHEN 'AESLIFE' THEN s.AESLIFE WHEN 'AESMIE' THEN s.AESMIE
             WHEN 'AESPID' THEN s.AESPID WHEN 'AESTDAT' THEN s.AESTDAT
             WHEN 'AETERM' THEN COALESCE(s.AETERM,'') || COALESCE(s.AETERM2,'')
           END AS xpt_value,
           o.value_latin1 AS odm_last_value, o.value AS odm_value_display,
           o.transaction_type AS odm_transaction_type, o.item_oid AS source_column
    FROM src_AE s
    JOIN odm_last o ON o.record_id = s.RECORDID AND o.dataset = 'AE' UNION ALL 
    SELECT 'CM' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, o.item_oid, CASE o.item_oid
             WHEN 'CMDOSE' THEN s.CMDOSE WHEN 'CMDOSFRQ' THEN s.CMDOSFRQ
             WHEN 'CMDOSU' THEN s.CMDOSU WHEN 'CMENDAT' THEN s.CMENDAT
             WHEN 'CMINDC' THEN s.CMINDC WHEN 'CMONGO' THEN s.CMONGO
             WHEN 'CMPRIOR' THEN s.CMPRIOR WHEN 'CMROUTE' THEN s.CMROUTE
             WHEN 'CMSTDAT' THEN s.CMSTDAT WHEN 'CMTRT' THEN s.CMTRT
           END AS xpt_value,
           o.value_latin1 AS odm_last_value, o.value AS odm_value_display,
           o.transaction_type AS odm_transaction_type, o.item_oid AS source_column
    FROM src_CM s
    JOIN odm_last o ON o.record_id = s.RECORDID AND o.dataset = 'CM' UNION ALL 
    SELECT 'SC' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, o.item_oid, CASE o.item_oid WHEN 'SCEDU' THEN s.SCEDU WHEN 'SCHAND' THEN s.SCHAND END AS xpt_value,
           o.value_latin1 AS odm_last_value, o.value AS odm_value_display,
           o.transaction_type AS odm_transaction_type, o.item_oid AS source_column
    FROM src_SC s
    JOIN odm_last o ON o.record_id = s.RECORDID AND o.dataset = 'SC' UNION ALL 
    SELECT 'SV' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, o.item_oid, CASE o.item_oid WHEN 'SVSTDAT' THEN s.SVSTDAT END AS xpt_value,
           o.value_latin1 AS odm_last_value, o.value AS odm_value_display,
           o.transaction_type AS odm_transaction_type, o.item_oid AS source_column
    FROM src_SV s
    JOIN odm_last o ON o.record_id = s.RECORDID AND o.dataset = 'SV' UNION ALL 
    SELECT 'LBLOC' AS dataset, s.xpt_row, s.SITEID AS site, s.SUBJID AS subject,
           s.RECORDID AS record_id, o.item_oid, CASE o.item_oid
                WHEN 'LBDAT' THEN s.LBDAT WHEN 'LBNRIND' THEN s.LBNRIND
                WHEN 'LBORNRHI' THEN s.LBORNRHI WHEN 'LBORNRLO' THEN s.LBORNRLO
                WHEN 'LBORRES' THEN s.LBORRES WHEN 'LBORRESU' THEN s.LBORRESU
                WHEN 'LBTESTCD' THEN s.LBTESTCD
              END AS xpt_value,
           o.value_latin1 AS odm_last_value, o.value AS odm_value_display,
           o.transaction_type AS odm_transaction_type, o.item_oid AS source_column
    FROM src_LBLOC s
    JOIN odm_last o ON o.record_id = s.RECORDID AND o.dataset = 'LBLOC'
)
SELECT v.dataset, v.xpt_row, v.site, v.subject, v.record_id, v.item_oid,
       v.source_column, v.xpt_value, v.odm_value_display AS odm_last_value,
       v.odm_transaction_type
FROM vals v
WHERE TRIM(COALESCE(v.xpt_value, '')) <> TRIM(COALESCE(v.odm_last_value, ''))
  AND NOT EXISTS (
      SELECT 1 FROM src_encoding_issues e
      WHERE e.dataset = v.dataset AND e.xpt_row = v.xpt_row AND e.column_name = v.source_column
  )
ORDER BY v.dataset, v.site, v.subject, v.xpt_row, v.item_oid
