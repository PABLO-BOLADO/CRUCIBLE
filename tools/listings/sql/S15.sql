-- id: S15
-- title: Coded value outside the visible code list
-- purpose: Checks coded columns against the code lists of the generic_odm profile (label aliases accepted by the template are allowed here; see S16 for label usage).
-- severity: ERROR
-- expect: empty

WITH coded AS (
    SELECT 'DM' AS dataset, xpt_row, SITEID AS site, SUBJID AS subject, 'SEX' AS column_name, SEX AS value FROM src_DM
    UNION ALL SELECT 'DM', xpt_row, SITEID, SUBJID, 'RACE', RACE FROM src_DM
    UNION ALL SELECT 'DM', xpt_row, SITEID, SUBJID, 'ETHNIC', ETHNIC FROM src_DM
    UNION ALL SELECT 'DM', xpt_row, SITEID, SUBJID, 'COUNTRY', COUNTRY FROM src_DM
    UNION ALL SELECT 'DM', xpt_row, SITEID, SUBJID, 'ARMCD', ARMCD FROM src_DM
    UNION ALL SELECT 'DM', xpt_row, SITEID, SUBJID, 'AGEU', AGEU FROM src_DM
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, 'AESEV', AESEV FROM src_AE
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, 'AESER', AESER FROM src_AE
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, 'AEREL', AEREL FROM src_AE
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, 'AEACN', AEACN FROM src_AE
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, 'AEOUT', AEOUT FROM src_AE
    UNION ALL SELECT 'AE', xpt_row, SITEID, SUBJID, 'AEONGO', AEONGO FROM src_AE
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMDOSU', CMDOSU FROM src_CM
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMDOSFRQ', CMDOSFRQ FROM src_CM
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMROUTE', CMROUTE FROM src_CM
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMONGO', CMONGO FROM src_CM
    UNION ALL SELECT 'CM', xpt_row, SITEID, SUBJID, 'CMPRIOR', CMPRIOR FROM src_CM
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'VSPERF', VSPERF FROM src_VS
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'VSPOS', VSPOS FROM src_VS
    UNION ALL SELECT 'VS', xpt_row, SITEID, SUBJID, 'VSTPT', VSTPT FROM src_VS
    UNION ALL SELECT 'SC', xpt_row, SITEID, SUBJID, 'SCEDU', SCEDU FROM src_SC
    UNION ALL SELECT 'SC', xpt_row, SITEID, SUBJID, 'SCHAND', SCHAND FROM src_SC
    UNION ALL SELECT 'LBLOC', xpt_row, SITEID, SUBJID, 'LBTESTCD', LBTESTCD FROM src_LBLOC
    UNION ALL SELECT 'LBLOC', xpt_row, SITEID, SUBJID, 'LBNRIND', LBNRIND FROM src_LBLOC
    UNION ALL SELECT 'LB', xpt_row, SITEID, SUBJID, 'LBTESTCD', LBTESTCD FROM src_LB
    UNION ALL SELECT 'LB', xpt_row, SITEID, SUBJID, 'LBNRIND', LBNRIND FROM src_LB
)
SELECT dataset, xpt_row, site, subject, column_name, value
FROM coded
WHERE TRIM(COALESCE(value, '')) <> ''
  AND NOT (
       (dataset = 'DM' AND column_name = 'SEX' AND value IN ('M','F','U','Male','Female','Unknown'))
    OR (dataset = 'DM' AND column_name = 'RACE' AND value IN ('AIAN','ASIAN','BLACK','NHPI','WHITE','NOTREP','UNK'))
    OR (dataset = 'DM' AND column_name = 'ETHNIC' AND value IN ('HISP','NOTHISP','NOTREP','UNK'))
    OR (dataset = 'DM' AND column_name = 'COUNTRY' AND value IN ('USA','CAN','GBR','DEU','ESP','POL'))
    OR (dataset = 'DM' AND column_name = 'ARMCD' AND value IN ('PBO','XANL','XANH','SCRNFAIL'))
    OR (dataset = 'DM' AND column_name = 'AGEU' AND value IN ('YEARS'))
    OR (dataset = 'AE' AND column_name = 'AESEV' AND value IN ('MILD','MOD','SEV','Mild','Moderate','Severe'))
    OR (dataset = 'AE' AND column_name = 'AESER' AND value IN ('Y','N'))
    OR (dataset = 'AE' AND column_name = 'AEREL' AND value IN ('NONE','REM','POSS','PROB','DEF'))
    OR (dataset = 'AE' AND column_name = 'AEACN' AND value IN ('DNC','RED','INT','WD','NA','UNK'))
    OR (dataset = 'AE' AND column_name = 'AEOUT' AND value IN ('REC','RECG','NREC','RECSEQ','FATAL','UNK'))
    OR (dataset = 'AE' AND column_name = 'AEONGO' AND value IN ('Y','N'))
    OR (dataset = 'CM' AND column_name = 'CMDOSU' AND value IN ('MG','TAB','IU','PCT','GTT','VIAL','CAP','TBSP','TSP','PUFF','UG','CM','G','IN','SPRAY','ML','MEQ','PCTVV','OZ','NG'))
    OR (dataset = 'CM' AND column_name = 'CMDOSFRQ' AND value IN ('BID','QAM','QPM','ONCE','OTH','PRN','Q3H','Q4H','Q4S','Q6H','QD','QID','QM','QOD','QS','TID','TIS','TWICE'))
    OR (dataset = 'CM' AND column_name = 'CMROUTE' AND value IN ('ORAL','TOPICAL','OPHTHALMIC','INHAL','IM','TD','SC','NASAL','VAGINAL','SL','IV','OTIC','RECTAL'))
    OR (dataset = 'CM' AND column_name IN ('CMONGO','CMPRIOR') AND value IN ('Y','N'))
    OR (dataset = 'VS' AND column_name = 'VSPERF' AND value IN ('Y','N'))
    OR (dataset = 'VS' AND column_name = 'VSPOS' AND value IN ('SUP','STD','SIT'))
    OR (dataset = 'VS' AND column_name = 'VSTPT' AND value IN ('SUP5','STD1','STD3'))
    OR (dataset = 'SC' AND column_name = 'SCEDU' AND value IN ('PRIMARY','SECONDARY','VOCATIONAL','UNIVERSITY','POSTGRADUATE'))
    OR (dataset = 'SC' AND column_name = 'SCHAND' AND value IN ('RIGHT','LEFT','AMBIDEXTROUS'))
    OR (dataset IN ('LB','LBLOC') AND column_name = 'LBTESTCD' AND value IN ('ALB','ALP','ALT','ANISO','AST','BASO','BILI','BUN','CA','CHOL','CK','CL','COLOR','CREAT','EOS','GGT','GLUC','HBA1C','HCT','HGB','K','KETONES','LYM','MACROCY','MCH','MCHC','MCV','MICROCY','MONO','PH','PHOS','PLAT','POIKILO','POLYCHR','PROT','RBC','SODIUM','SPGRAV','TSH','URATE','UROBIL','VITB12','WBC'))
    OR (dataset IN ('LB','LBLOC') AND column_name = 'LBNRIND' AND value IN ('NORMAL','LOW','HIGH','ABNORMAL'))
  )
ORDER BY dataset, site, subject, xpt_row, column_name
