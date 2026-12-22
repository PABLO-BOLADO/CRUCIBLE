# R_ist: where every IST variable goes

Generated from `gen/crucible_testdata/sets/r_ist/common.py` (the single source of truth); do not edit.

All 112 columns of `IST_corrected.csv` become an ItemData `FORM.COLUMN`; none is dropped. `conditional` = a missing value is not entered at all; otherwise the CRF asks for it and a missing value is `IsNull="Yes"`. Dictionary names that differ from the CSV header: CSV `DIED` = dictionary `ID`, CSV `STRK14` = dictionary `STR14`. Dictionary variables the published CSV does not carry: `RTIME`, `FMETHOD`, `FSOURCE`, `SETASPLT`, `TICH`, `TMAJH`.

## Event `RAND`: Randomisation

### Form `DM`: Demographics and site (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `DM.HOSPNUM` | `HOSPNUM` | integer | no |  | Hospital number (IST site) |
| `DM.COUNTRY` | `COUNTRY` | text | no |  | Country (abbreviated code) |
| `DM.CNTRYNUM` | `CNTRYNUM` | integer | no |  | Country code |
| `DM.SEX` | `SEX` | text | no | SEX | Sex |
| `DM.AGE` | `AGE` | integer | no |  | Age in years |

### Form `RAND`: Randomisation: clinical data (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `RAND.RDELAY` | `RDELAY` | integer | no |  | Delay between stroke and randomisation (hours) |
| `RAND.RCONSC` | `RCONSC` | text | no | CONSC | Conscious state (F fully alert, D drowsy, U unconscious) |
| `RAND.RSLEEP` | `RSLEEP` | text | no | YN | Symptoms noted on waking |
| `RAND.RATRIAL` | `RATRIAL` | text | no | YN | Atrial fibrillation (not coded in the pilot phase) |
| `RAND.RCT` | `RCT` | text | no | YN | CT before randomisation |
| `RAND.RVISINF` | `RVISINF` | text | no | YN | Infarct visible on CT |
| `RAND.RHEP24` | `RHEP24` | text | no | YN | Heparin within 24 hours before randomisation |
| `RAND.RASP3` | `RASP3` | text | no | YN | Aspirin within 3 days before randomisation |
| `RAND.RSBP` | `RSBP` | integer | no |  | Systolic blood pressure (mmHg) |
| `RAND.RDEF1` | `RDEF1` | text | no | YNC | Face deficit |
| `RAND.RDEF2` | `RDEF2` | text | no | YNC | Arm/hand deficit |
| `RAND.RDEF3` | `RDEF3` | text | no | YNC | Leg/foot deficit |
| `RAND.RDEF4` | `RDEF4` | text | no | YNC | Dysphasia |
| `RAND.RDEF5` | `RDEF5` | text | no | YNC | Hemianopia |
| `RAND.RDEF6` | `RDEF6` | text | no | YNC | Visuospatial disorder |
| `RAND.RDEF7` | `RDEF7` | text | no | YNC | Brainstem/cerebellar signs |
| `RAND.RDEF8` | `RDEF8` | text | no | YNC | Other deficit |
| `RAND.STYPE` | `STYPE` | text | no | STYPE | Stroke subtype |

### Form `ALLOC`: Randomisation: date and treatment allocation (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `ALLOC.RDATE` | `RDATE` | partialDate | no |  | Date of randomisation (year-month) |
| `ALLOC.HOURLOCAL` | `HOURLOCAL` | integer | no |  | Local time of randomisation, hours (99 = unknown) |
| `ALLOC.MINLOCAL` | `MINLOCAL` | integer | no |  | Local time of randomisation, minutes (99 = unknown) |
| `ALLOC.DAYLOCAL` | `DAYLOCAL` | integer | no |  | Estimated local day of the week |
| `ALLOC.RXASP` | `RXASP` | text | no | YN | Trial aspirin allocated |
| `ALLOC.RXHEP` | `RXHEP` | text | no | RXHEP | Trial heparin allocated (N none, L low, M medium; H = M in the pilot) |

## Event `D14`: Day 14 / discharge

### Form `TRT14`: Day 14 / discharge: treatment in hospital (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `TRT14.DASP14` | `DASP14` | text | no | YN | Aspirin given for 14 days or until death/discharge |
| `TRT14.DASPLT` | `DASPLT` | text | no | YN | Discharged on long-term aspirin |
| `TRT14.DLH14` | `DLH14` | text | no | YN | Low-dose heparin given for 14 days or until death/discharge |
| `TRT14.DMH14` | `DMH14` | text | no | YN | Medium-dose heparin given for 14 days or until death/discharge |
| `TRT14.DHH14` | `DHH14` | text | yes | YN | Medium-dose heparin (pilot coding; combine with DMH14) |
| `TRT14.ONDRUG` | `ONDRUG` | integer | no |  | Estimated days on trial treatment |
| `TRT14.DSCH` | `DSCH` | text | no | YN | Non-trial subcutaneous heparin |
| `TRT14.DIVH` | `DIVH` | text | no | YN | Non-trial intravenous heparin |
| `TRT14.DAP` | `DAP` | text | no | YN | Non-trial antiplatelet drug |
| `TRT14.DOAC` | `DOAC` | text | no | YN | Other anticoagulants |
| `TRT14.DGORM` | `DGORM` | text | no | YN | Glycerol or mannitol |
| `TRT14.DSTER` | `DSTER` | text | no | YN | Steroids |
| `TRT14.DCAA` | `DCAA` | text | no | YN | Calcium antagonists |
| `TRT14.DHAEMD` | `DHAEMD` | text | no | YN | Haemodilution |
| `TRT14.DCAREND` | `DCAREND` | text | no | YN | Carotid surgery |
| `TRT14.DTHROMB` | `DTHROMB` | text | no | YN | Thrombolysis |

### Form `EVT14`: Day 14 / discharge: events within 14 days (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `EVT14.DMAJNCH` | `DMAJNCH` | text | no | YN | Major non-cerebral haemorrhage |
| `EVT14.DMAJNCHD` | `DMAJNCHD` | integer | yes |  | Date of the above (days elapsed from randomisation) |
| `EVT14.DMAJNCHX` | `DMAJNCHX` | text | yes |  | Comment on the above |
| `EVT14.DSIDE` | `DSIDE` | text | no | YN | Other side effect |
| `EVT14.DSIDED` | `DSIDED` | integer | yes |  | Date of the above (days elapsed from randomisation) |
| `EVT14.DSIDEX` | `DSIDEX` | text | yes |  | Comment on the above |
| `EVT14.DRSISC` | `DRSISC` | text | no | YN | Recurrent ischaemic stroke |
| `EVT14.DRSISCD` | `DRSISCD` | integer | yes |  | Date of the above (days elapsed from randomisation) |
| `EVT14.DRSH` | `DRSH` | text | no | YN | Recurrent haemorrhagic stroke |
| `EVT14.DRSHD` | `DRSHD` | integer | yes |  | Date of the above (days elapsed from randomisation) |
| `EVT14.DRSUNK` | `DRSUNK` | text | no | YN | Recurrent stroke of unknown type |
| `EVT14.DRSUNKD` | `DRSUNKD` | integer | yes |  | Date of the above (days elapsed from randomisation) |
| `EVT14.DPE` | `DPE` | text | no | YN | Pulmonary embolism |
| `EVT14.DPED` | `DPED` | integer | yes |  | Date of the above (days elapsed from randomisation) |

### Form `DX14`: Day 14 / discharge: final diagnosis of the initial event (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `DX14.DDIAGISC` | `DDIAGISC` | text | no | YN | Ischaemic stroke |
| `DX14.DDIAGHA` | `DDIAGHA` | text | no | YN | Haemorrhagic stroke |
| `DX14.DDIAGUN` | `DDIAGUN` | text | no | YN | Indeterminate stroke |
| `DX14.DNOSTRK` | `DNOSTRK` | text | no | YN | Not a stroke |
| `DX14.DNOSTRKX` | `DNOSTRKX` | text | yes |  | Comment on the above |

### Form `DISCH`: Day 14 / discharge: discharge status (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `DISCH.DALIVE` | `DALIVE` | text | no | YN | Discharged alive from hospital |
| `DISCH.DALIVED` | `DALIVED` | integer | yes |  | Date of the above (days elapsed from randomisation) |
| `DISCH.DPLACE` | `DPLACE` | text | yes | PLACE | Discharge destination |
| `DISCH.DDEAD` | `DDEAD` | text | no | YN | Dead on the discharge form (not necessarily within 14 days) |
| `DISCH.DDEADD` | `DDEADD` | integer | yes |  | Date of the above (days elapsed from randomisation) |
| `DISCH.DDEADC` | `DDEADC` | text | yes | DCAUSE | Cause of death |
| `DISCH.DDEADX` | `DDEADX` | text | yes |  | Comment on death |
| `DISCH.FU1_RECD` | `FU1_RECD` | integer | no |  | Date the discharge form was received (days elapsed from randomisation) |
| `DISCH.FU1_COMP` | `FU1_COMP` | integer | no |  | Date the discharge form was completed (days elapsed from randomisation) |

## Event `M6`: Six-month follow-up

### Form `FU6`: Six-month follow-up (entered by the site CRC)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `FU6.FDEAD` | `FDEAD` | text | no | YN | Dead at six-month follow-up |
| `FU6.FLASTD` | `FLASTD` | integer | yes |  | Date of last contact (days elapsed from randomisation) |
| `FU6.FDEADD` | `FDEADD` | integer | yes |  | Date of death (days elapsed from randomisation) |
| `FU6.FDEADC` | `FDEADC` | text | yes | DCAUSE | Cause of death |
| `FU6.FDEADX` | `FDEADX` | text | yes |  | Comment on death |
| `FU6.FRECOVER` | `FRECOVER` | text | yes | YN | Fully recovered at six months |
| `FU6.FDENNIS` | `FDENNIS` | text | yes | YN | Dependent at six months |
| `FU6.FPLACE` | `FPLACE` | text | yes | PLACE | Place of residence at six months |
| `FU6.FAP` | `FAP` | text | yes | YN | On antiplatelet drugs |
| `FU6.FOAC` | `FOAC` | text | yes | YN | On anticoagulants |
| `FU6.FU2_DONE` | `FU2_DONE` | integer | no |  | Date the six-month follow-up was done (days elapsed from randomisation) |

## Event `ANL`: Analysis variables (derived)

### Form `DERIV`: Derived and analysis-only variables (entered by the derivation job)

| ItemOID | CSV column | ODM type | conditional | code list | label |
| --- | --- | --- | --- | --- | --- |
| `DERIV.NCCODE` | `NCCODE` | integer | yes |  | Coding of compliance (derived) |
| `DERIV.CMPLASP` | `CMPLASP` | text | no | YN | Compliant for aspirin (derived) |
| `DERIV.CMPLHEP` | `CMPLHEP` | text | no | YN | Compliant for heparin (derived) |
| `DERIV.DIED` | `DIED` | integer | no |  | Indicator of death (1 died, 0 did not); 'ID' in the IST dictionary |
| `DERIV.TD` | `TD` | integer | no |  | Time of death or censoring in days |
| `DERIV.EXPDD` | `EXPDD` | float | no |  | Predicted probability of death/dependence at six months |
| `DERIV.EXPD6` | `EXPD6` | float | no |  | Predicted probability of death at six months |
| `DERIV.EXPD14` | `EXPD14` | float | no |  | Predicted probability of death at 14 days |
| `DERIV.SET14D` | `SET14D` | integer | no |  | Known to be dead or alive at 14 days (1 yes, 0 no) |
| `DERIV.ID14` | `ID14` | integer | no |  | Indicator of death at 14 days |
| `DERIV.OCCODE` | `OCCODE` | integer | no |  | Six-month outcome (1 dead, 2 dependent, 3 not recovered, 4 recovered, 0/8/9 missing) |
| `DERIV.DEAD1` | `DEAD1` | integer | no |  | Death from initial stroke (indicator) |
| `DERIV.DEAD2` | `DEAD2` | integer | no |  | Death from recurrent ischaemic/unknown stroke (indicator) |
| `DERIV.DEAD3` | `DEAD3` | integer | no |  | Death from recurrent haemorrhagic stroke (indicator) |
| `DERIV.DEAD4` | `DEAD4` | integer | no |  | Death from pneumonia (indicator) |
| `DERIV.DEAD5` | `DEAD5` | integer | no |  | Death from coronary heart disease (indicator) |
| `DERIV.DEAD6` | `DEAD6` | integer | no |  | Death from pulmonary embolism (indicator) |
| `DERIV.DEAD7` | `DEAD7` | integer | no |  | Death from other vascular or unknown cause (indicator) |
| `DERIV.DEAD8` | `DEAD8` | integer | no |  | Death from non-vascular cause (indicator) |
| `DERIV.H14` | `H14` | integer | no |  | Cerebral bleed / haemorrhagic stroke within 14 days (analysis definition) |
| `DERIV.ISC14` | `ISC14` | integer | no |  | Ischaemic stroke within 14 days (indicator) |
| `DERIV.NK14` | `NK14` | integer | no |  | Indeterminate stroke within 14 days (indicator) |
| `DERIV.STRK14` | `STRK14` | integer | no |  | Any stroke within 14 days (indicator); 'STR14' in the IST dictionary |
| `DERIV.HTI14` | `HTI14` | integer | no |  | Haemorrhagic transformation within 14 days (indicator) |
| `DERIV.PE14` | `PE14` | integer | no |  | Pulmonary embolism within 14 days (indicator) |
| `DERIV.DVT14` | `DVT14` | integer | no |  | Deep vein thrombosis on the discharge form (indicator) |
| `DERIV.TRAN14` | `TRAN14` | integer | no |  | Major non-cerebral bleed within 14 days (indicator) |
| `DERIV.NCB14` | `NCB14` | integer | no |  | Any non-cerebral bleed within 14 days (indicator) |

## Representation notes

* `RDATE`: the corrected file spells it with Polish month abbreviations (`sty-91`, `paź-95`, Windows-1250), the original as `1991-01`. R_ist stores the ISO year-month; the generator checks the mapping against all 19,435 rows. It is a spreadsheet-locale artefact, not a v2 correction, and gets no audit history.
* The 13 date-of-event columns (`DMAJNCHD`, `DSIDED`, `DRSISCD`, `DRSHD`, `DRSUNKD`, `DPED`, `DALIVED`, `DDEADD`, `FLASTD`, `FDEADD`, `FU1_RECD`, `FU2_DONE`, `FU1_COMP`) hold *days elapsed from randomisation* (the dictionary says yyyy/mm/dd). They are stored as published; they are the columns version 2 corrected.
* Values are kept as published, including the oddities (`y`, `n`, `u` lowercase, `U` in Y/N fields, `H` heparin from the pilot, `99` for unknown local time).
* `HOSPNUM` is also the site (`SITE.<HOSPNUM>`) and part of the SubjectKey `IST-<HOSPNUM>-<row>`, where `<row>` is the 1-based data row of `IST_corrected.csv` (the CSV has no patient id).
