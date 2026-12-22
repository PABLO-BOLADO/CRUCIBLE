# N_nhanes — triage of the source columns outside the plan

Settlement of N_nhanes (2026-12-14), rewritten under **H-265** (`docs/23` §3.7): every source column that
holds at least one non-empty value reaches the vault, either as a casebook item or as an item of its
dataset's **supplemental form** `<FORM>SUPP`. Nothing with information stays in the legacy archive only and
no column is declined.

Every NHANES column that the mapping template does not consume, that is not a structural column of
the `generic_odm` profile and that carries at least one non-empty value is listed below, one row
each, with its NHANES label, its class and the decision that follows from it.

- **a — clinical and the design has a home:** mapped to the existing design item (no design change).
- **b — clinical, no home in the design:** added as a text item by a design change (H-249, after
  reviewing the items of the form; `DC-N_nhanes-02` for the MH questionnaire form `MHQ`, `DC-N_nhanes-03`
  for CM, DM and VS) and mapped by the template.
- **s — supplemental:** loaded RAW-exact into the dataset's supplemental form `<FORM>SUPP` (design change
  `DC-N_nhanes-04`, H-265): interview flags, survey weights and sample design, protocol comment codes,
  derived decodes and labels. The supplemental form carries the same subject, event and repeat keys as
  the source row and no edit checks; the study team sets no queries or SDV on it.

## Also settled: the laboratories

`LB` held 8 563 rows (8 539 in the real set) with `PICKLIST_VALUE_ABSENT`: the design's `LBTESTCD`
and `LBUNIT` lack tests and units that NHANES publishes. `DC-N_nhanes-01` extends both codelists (approved
by `SPN-DC-NN-01`): every laboratory result is loaded. A laboratory result is never declined.

- 18 test codes: 15 are terms of the CDISC test codelist (C65047) with their NCI code; three are the NHANES
  comment codes (`LBDSATLC`, `LBDSGTLC`, `LBDSTBLC`), which CDISC has no term for and stay codes of the study.
- 7 units, each with the NCI code of the CDISC unit codelist (C71620).
- The absolute counts of basophils, eosinophils, lymphocytes and monocytes take the design's `BASO`, `EOS`,
  `LYM` and `MONO`; the percentages take `BASOLE`, `EOSLE`, `LYMLE` and `MONOLE`. The first template gave the
  count codes to the percentages.
- A test NHANES publishes in two units (globulin in `g/dL` and `g/L`) has one code; the unit tells them apart.

## The supplemental forms

| Form | Dataset | Event group(s) | Items |
| --- | --- | --- | ---: |
| `CMSUPP` | `CM` | LOGS | 4 |
| `DMSUPP` | `DM` | SCR | 17 |
| `LBSUPP` | `LB` | BL | 2 |
| `SVSUPP` | `SV` | SCR, BL | 1 |
| `VSSUPP` | `VS` | BL | 13 |

## Table

| Dataset.Column | NHANES label | Non-empty | Class | Decision and reason |
| --- | --- | ---: | --- | --- |
| `CM.RXDCOUNT` | Number of prescription medicines taken | 484 | b | clinical, no home in the design: new item CM.RXDCOUNT (design change DC-N_nhanes-03) |
| `CM.RXDDAYS` | Number of days taken medicine | 481 | b | clinical, no home in the design: new item CM.RXDDAYS (design change DC-N_nhanes-03) |
| `CM.RXDDRGID` | Generic drug code | 481 | b | clinical, no home in the design: new item CM.RXDDRGID (design change DC-N_nhanes-03) |
| `CM.RXDRSC1` | ICD-10-CM code 1 | 481 | b | clinical, no home in the design: new item CM.RXDRSC1 (design change DC-N_nhanes-03) |
| `CM.RXDRSC2` | ICD-10-CM code 2 | 40 | b | clinical, no home in the design: new item CM.RXDRSC2 (design change DC-N_nhanes-03) |
| `CM.RXDRSC3` | ICD-10-CM code 3 | 12 | b | clinical, no home in the design: new item CM.RXDRSC3 (design change DC-N_nhanes-03) |
| `CM.RXDRSD2` | ICD-10-CM code 2 description | 40 | s — supplemental | loaded RAW-exact in the supplemental form CMSUPP.RXDRSD2 (design change DC-N_nhanes-04, H-265) |
| `CM.RXDRSD3` | ICD-10-CM code 3 description | 12 | s — supplemental | loaded RAW-exact in the supplemental form CMSUPP.RXDRSD3 (design change DC-N_nhanes-04, H-265) |
| `CM.RXDUSE` | Taken prescription medicine, past month | 646 | s — supplemental | loaded RAW-exact in the supplemental form CMSUPP.RXDUSE (design change DC-N_nhanes-04, H-265): a participant who takes no medicine has an answer and no medication, so the row is in CMSUPP and not in CM |
| `CM.RXQSEEN` | Medicine container seen by interviewer | 481 | s — supplemental | loaded RAW-exact in the supplemental form CMSUPP.RXQSEEN (design change DC-N_nhanes-04, H-265) |
| `DM.AIALANGA` | Language of ACASI Interview | 185 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.AIALANGA (design change DC-N_nhanes-04, H-265) |
| `DM.DMDBORN4` | Country of birth | 300 | b | clinical, no home in the design: new item DM.DMDBORN4 (design change DC-N_nhanes-03) |
| `DM.DMDCITZN` | Citizenship status | 300 | b | clinical, no home in the design: new item DM.DMDCITZN (design change DC-N_nhanes-03) |
| `DM.DMDEDUC2` | Education level - Adults 20+ | 203 | b | clinical, no home in the design: new item DM.DMDEDUC2 (design change DC-N_nhanes-03) |
| `DM.DMDEDUC3` | Education level - Children/Youth 6-19 | 67 | b | clinical, no home in the design: new item DM.DMDEDUC3 (design change DC-N_nhanes-03) |
| `DM.DMDFMSIZ` | Total number of people in the Family | 300 | b | clinical, no home in the design: new item DM.DMDFMSIZ (design change DC-N_nhanes-03) |
| `DM.DMDHHSIZ` | Total number of people in the Household | 300 | b | clinical, no home in the design: new item DM.DMDHHSIZ (design change DC-N_nhanes-03) |
| `DM.DMDHHSZA` | # of children 5 years or younger in HH | 300 | b | clinical, no home in the design: new item DM.DMDHHSZA (design change DC-N_nhanes-03) |
| `DM.DMDHHSZB` | # of children 6-17 years old in HH | 300 | b | clinical, no home in the design: new item DM.DMDHHSZB (design change DC-N_nhanes-03) |
| `DM.DMDHHSZE` | # of adults 60 years or older in HH | 300 | b | clinical, no home in the design: new item DM.DMDHHSZE (design change DC-N_nhanes-03) |
| `DM.DMDHRAGZ` | HH ref person's age in years | 300 | b | clinical, no home in the design: new item DM.DMDHRAGZ (design change DC-N_nhanes-03) |
| `DM.DMDHREDZ` | HH ref person's education level | 283 | b | clinical, no home in the design: new item DM.DMDHREDZ (design change DC-N_nhanes-03) |
| `DM.DMDHRGND` | HH ref person's gender | 300 | b | clinical, no home in the design: new item DM.DMDHRGND (design change DC-N_nhanes-03) |
| `DM.DMDHRMAZ` | HH ref person's marital status | 296 | b | clinical, no home in the design: new item DM.DMDHRMAZ (design change DC-N_nhanes-03) |
| `DM.DMDHSEDZ` | HH ref person's spouse's education level | 159 | b | clinical, no home in the design: new item DM.DMDHSEDZ (design change DC-N_nhanes-03) |
| `DM.DMDMARTL` | Marital status | 203 | b | clinical, no home in the design: new item DM.DMDMARTL (design change DC-N_nhanes-03) |
| `DM.DMDYRSUS` | Length of time in US | 72 | b | clinical, no home in the design: new item DM.DMDYRSUS (design change DC-N_nhanes-03) |
| `DM.DMQADFC` | Served in a foreign country | 21 | b | clinical, no home in the design: new item DM.DMQADFC (design change DC-N_nhanes-03) |
| `DM.DMQMILIZ` | Served active duty in US Armed Forces | 211 | b | clinical, no home in the design: new item DM.DMQMILIZ (design change DC-N_nhanes-03) |
| `DM.FIAINTRP` | Interpreter used in Family Interview? | 283 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.FIAINTRP (design change DC-N_nhanes-04, H-265) |
| `DM.FIALANG` | Language of Family Interview | 283 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.FIALANG (design change DC-N_nhanes-04, H-265) |
| `DM.FIAPROXY` | Proxy used in Family Interview? | 283 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.FIAPROXY (design change DC-N_nhanes-04, H-265) |
| `DM.INDFMIN2` | Annual family income | 283 | b | clinical, no home in the design: new item DM.INDFMIN2 (design change DC-N_nhanes-03) |
| `DM.INDFMPIR` | Ratio of family income to poverty | 261 | b | clinical, no home in the design: new item DM.INDFMPIR (design change DC-N_nhanes-03) |
| `DM.INDHHIN2` | Annual household income | 282 | b | clinical, no home in the design: new item DM.INDHHIN2 (design change DC-N_nhanes-03) |
| `DM.MIAINTRP` | Interpreter used in MEC Interview? | 239 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.MIAINTRP (design change DC-N_nhanes-04, H-265) |
| `DM.MIALANG` | Language of MEC Interview | 239 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.MIALANG (design change DC-N_nhanes-04, H-265) |
| `DM.MIAPROXY` | Proxy used in MEC Interview? | 239 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.MIAPROXY (design change DC-N_nhanes-04, H-265) |
| `DM.RIDAGEMN` | Age in months at screening - 0 to 24 mos | 7 | b | clinical, no home in the design: new item DM.RIDAGEMN (design change DC-N_nhanes-03) |
| `DM.RIDEXAGM` | Age in months at exam - 0 to 19 years | 97 | b | clinical, no home in the design: new item DM.RIDEXAGM (design change DC-N_nhanes-03) |
| `DM.RIDEXMON` | Six month time period | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.RIDEXMON (design change DC-N_nhanes-04, H-265) |
| `DM.RIDEXPRG` | Pregnancy status at exam | 45 | b | clinical, no home in the design: new item DM.RIDEXPRG (design change DC-N_nhanes-03) |
| `DM.RIDRETH3` | Race/Hispanic origin w/ NH Asian | 300 | b | clinical, no home in the design: new item DM.RIDRETH3 (design change DC-N_nhanes-03) |
| `DM.RIDSTATR` | Interview/Examination status | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.RIDSTATR (design change DC-N_nhanes-04, H-265) |
| `DM.SDDSRVYR` | Data release cycle | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.SDDSRVYR (design change DC-N_nhanes-04, H-265) |
| `DM.SDMVPSU` | Masked variance pseudo-PSU | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.SDMVPSU (design change DC-N_nhanes-04, H-265) |
| `DM.SDMVSTRA` | Masked variance pseudo-stratum | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.SDMVSTRA (design change DC-N_nhanes-04, H-265) |
| `DM.SIAINTRP` | Interpreter used in SP Interview? | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.SIAINTRP (design change DC-N_nhanes-04, H-265) |
| `DM.SIALANG` | Language of SP Interview | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.SIALANG (design change DC-N_nhanes-04, H-265) |
| `DM.SIAPROXY` | Proxy used in SP Interview? | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.SIAPROXY (design change DC-N_nhanes-04, H-265) |
| `DM.WTINT2YR` | Full sample 2 year interview weight | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.WTINT2YR (design change DC-N_nhanes-04, H-265) |
| `DM.WTMEC2YR` | Full sample 2 year MEC exam weight | 300 | s — supplemental | loaded RAW-exact in the supplemental form DMSUPP.WTMEC2YR (design change DC-N_nhanes-04, H-265) |
| `LB.LBTEST` | Test name (NHANES label) | 14431 | s — supplemental | loaded RAW-exact in the supplemental form LBSUPP.LBTEST (design change DC-N_nhanes-04, H-265) |
| `LB.LBTESTCD` | Test code (NHANES variable) | 14431 | s — supplemental | record-order key item of the supplemental form LBSUPP (the repeat order of the source rows); also mapped to LB.LBTESTCD |
| `MH.AGQ030` | Did SP have episode of hay fever/past yr | 24 | b | clinical, no home in the design: new item MHQ.AGQ030 (design change DC-N_nhanes-02) |
| `MH.MCD093` | Year receive blood transfusion | 18 | b | clinical, no home in the design: new item MHQ.MCD093 (design change DC-N_nhanes-02) |
| `MH.MCD180A` | Age when told you had arthritis | 59 | b | clinical, no home in the design: new item MHQ.MCD180A (design change DC-N_nhanes-02) |
| `MH.MCD180B` | Age when told you had heart failure | 8 | b | clinical, no home in the design: new item MHQ.MCD180B (design change DC-N_nhanes-02) |
| `MH.MCD180C` | Age when told had coronary heart disease | 8 | b | clinical, no home in the design: new item MHQ.MCD180C (design change DC-N_nhanes-02) |
| `MH.MCD180D` | Age when told you had angina pectoris | 6 | b | clinical, no home in the design: new item MHQ.MCD180D (design change DC-N_nhanes-02) |
| `MH.MCD180E` | Age when told you had heart attack | 10 | b | clinical, no home in the design: new item MHQ.MCD180E (design change DC-N_nhanes-02) |
| `MH.MCD180F` | Age when told you had a stroke | 17 | b | clinical, no home in the design: new item MHQ.MCD180F (design change DC-N_nhanes-02) |
| `MH.MCD180G` | Age when told you had emphysema | 3 | b | clinical, no home in the design: new item MHQ.MCD180G (design change DC-N_nhanes-02) |
| `MH.MCD180K` | Age when told you had chronic bronchitis | 12 | b | clinical, no home in the design: new item MHQ.MCD180K (design change DC-N_nhanes-02) |
| `MH.MCD180L` | Age when told you had a liver condition | 8 | b | clinical, no home in the design: new item MHQ.MCD180L (design change DC-N_nhanes-02) |
| `MH.MCD180M` | Age when told you had thyroid problem | 25 | b | clinical, no home in the design: new item MHQ.MCD180M (design change DC-N_nhanes-02) |
| `MH.MCD180N` | Age when told you had gout | 10 | b | clinical, no home in the design: new item MHQ.MCD180N (design change DC-N_nhanes-02) |
| `MH.MCD240A` | Age 1st cancer (MCQ230a) diagnosed | 17 | b | clinical, no home in the design: new item MHQ.MCD240A (design change DC-N_nhanes-02) |
| `MH.MCD240B` | Age 2nd cancer (MCQ230b) diagnosed | 2 | b | clinical, no home in the design: new item MHQ.MCD240B (design change DC-N_nhanes-02) |
| `MH.MCQ010` | Ever been told you have asthma | 300 | b | clinical, no home in the design: new item MHQ.MCQ010 (design change DC-N_nhanes-02) |
| `MH.MCQ025` | Age when first had asthma | 41 | b | clinical, no home in the design: new item MHQ.MCQ025 (design change DC-N_nhanes-02) |
| `MH.MCQ035` | Still have asthma | 41 | b | clinical, no home in the design: new item MHQ.MCQ035 (design change DC-N_nhanes-02) |
| `MH.MCQ040` | Had asthma attack in past year | 24 | b | clinical, no home in the design: new item MHQ.MCQ040 (design change DC-N_nhanes-02) |
| `MH.MCQ050` | Emergency care visit for asthma/past yr | 24 | b | clinical, no home in the design: new item MHQ.MCQ050 (design change DC-N_nhanes-02) |
| `MH.MCQ053` | Taking treatment for anemia/past 3 mos | 300 | b | clinical, no home in the design: new item MHQ.MCQ053 (design change DC-N_nhanes-02) |
| `MH.MCQ080` | Doctor ever said you were overweight | 214 | b | clinical, no home in the design: new item MHQ.MCQ080 (design change DC-N_nhanes-02) |
| `MH.MCQ092` | Ever receive blood transfusion | 270 | b | clinical, no home in the design: new item MHQ.MCQ092 (design change DC-N_nhanes-02) |
| `MH.MCQ149` | Menstrual periods started yet? | 13 | b | clinical, no home in the design: new item MHQ.MCQ149 (design change DC-N_nhanes-02) |
| `MH.MCQ151` | Age in years at first menstrual period | 4 | b | clinical, no home in the design: new item MHQ.MCQ151 (design change DC-N_nhanes-02) |
| `MH.MCQ160A` | Doctor ever said you had arthritis | 203 | b | clinical, no home in the design: new item MHQ.MCQ160A (design change DC-N_nhanes-02) |
| `MH.MCQ160B` | Ever told had congestive heart failure | 203 | b | clinical, no home in the design: new item MHQ.MCQ160B (design change DC-N_nhanes-02) |
| `MH.MCQ160C` | Ever told you had coronary heart disease | 203 | b | clinical, no home in the design: new item MHQ.MCQ160C (design change DC-N_nhanes-02) |
| `MH.MCQ160D` | Ever told you had angina/angina pectoris | 203 | b | clinical, no home in the design: new item MHQ.MCQ160D (design change DC-N_nhanes-02) |
| `MH.MCQ160E` | Ever told you had heart attack | 203 | b | clinical, no home in the design: new item MHQ.MCQ160E (design change DC-N_nhanes-02) |
| `MH.MCQ160F` | Ever told you had a stroke | 203 | b | clinical, no home in the design: new item MHQ.MCQ160F (design change DC-N_nhanes-02) |
| `MH.MCQ160G` | Ever told you had emphysema | 203 | b | clinical, no home in the design: new item MHQ.MCQ160G (design change DC-N_nhanes-02) |
| `MH.MCQ160K` | Ever told you had chronic bronchitis | 203 | b | clinical, no home in the design: new item MHQ.MCQ160K (design change DC-N_nhanes-02) |
| `MH.MCQ160L` | Ever told you had any liver condition | 203 | b | clinical, no home in the design: new item MHQ.MCQ160L (design change DC-N_nhanes-02) |
| `MH.MCQ160M` | Ever told you had thyroid problem | 203 | b | clinical, no home in the design: new item MHQ.MCQ160M (design change DC-N_nhanes-02) |
| `MH.MCQ160N` | Doctor ever told you that you had gout? | 203 | b | clinical, no home in the design: new item MHQ.MCQ160N (design change DC-N_nhanes-02) |
| `MH.MCQ160O` | Ever told you had COPD? | 203 | b | clinical, no home in the design: new item MHQ.MCQ160O (design change DC-N_nhanes-02) |
| `MH.MCQ170K` | Do you still have chronic bronchitis | 12 | b | clinical, no home in the design: new item MHQ.MCQ170K (design change DC-N_nhanes-02) |
| `MH.MCQ170L` | Do you still have a liver condition | 8 | b | clinical, no home in the design: new item MHQ.MCQ170L (design change DC-N_nhanes-02) |
| `MH.MCQ170M` | Do you still have thyroid problem | 25 | b | clinical, no home in the design: new item MHQ.MCQ170M (design change DC-N_nhanes-02) |
| `MH.MCQ195` | Which type of arthritis was it? | 59 | b | clinical, no home in the design: new item MHQ.MCQ195 (design change DC-N_nhanes-02) |
| `MH.MCQ203` | Ever been told you have jaundice? | 270 | b | clinical, no home in the design: new item MHQ.MCQ203 (design change DC-N_nhanes-02) |
| `MH.MCQ206` | Age when told you have jaundice? | 6 | b | clinical, no home in the design: new item MHQ.MCQ206 (design change DC-N_nhanes-02) |
| `MH.MCQ220` | Ever told you had cancer or malignancy | 203 | b | clinical, no home in the design: new item MHQ.MCQ220 (design change DC-N_nhanes-02) |
| `MH.MCQ230A` | 1st cancer - what kind was it? | 17 | b | clinical, no home in the design: new item MHQ.MCQ230A (design change DC-N_nhanes-02) |
| `MH.MCQ230B` | 2nd cancer - what kind was it? | 2 | b | clinical, no home in the design: new item MHQ.MCQ230B (design change DC-N_nhanes-02) |
| `MH.MCQ300A` | Close relative had heart attack? | 203 | b | clinical, no home in the design: new item MHQ.MCQ300A (design change DC-N_nhanes-02) |
| `MH.MCQ300B` | Close relative had asthma? | 270 | b | clinical, no home in the design: new item MHQ.MCQ300B (design change DC-N_nhanes-02) |
| `MH.MCQ300C` | Close relative had diabetes? | 203 | b | clinical, no home in the design: new item MHQ.MCQ300C (design change DC-N_nhanes-02) |
| `MH.MCQ366A` | Doctor told you to control/lose weight | 214 | b | clinical, no home in the design: new item MHQ.MCQ366A (design change DC-N_nhanes-02) |
| `MH.MCQ366B` | Doctor told you to exercise | 214 | b | clinical, no home in the design: new item MHQ.MCQ366B (design change DC-N_nhanes-02) |
| `MH.MCQ366C` | Doctor told you to reduce salt in diet | 214 | b | clinical, no home in the design: new item MHQ.MCQ366C (design change DC-N_nhanes-02) |
| `MH.MCQ366D` | Doctor told you to reduce fat/calories | 214 | b | clinical, no home in the design: new item MHQ.MCQ366D (design change DC-N_nhanes-02) |
| `MH.MCQ371A` | Are you now controlling or losing weight | 214 | b | clinical, no home in the design: new item MHQ.MCQ371A (design change DC-N_nhanes-02) |
| `MH.MCQ371B` | Are you now increasing exercise | 214 | b | clinical, no home in the design: new item MHQ.MCQ371B (design change DC-N_nhanes-02) |
| `MH.MCQ371C` | Are you now reducing salt in diet | 214 | b | clinical, no home in the design: new item MHQ.MCQ371C (design change DC-N_nhanes-02) |
| `MH.MCQ371D` | Are you now reducing fat in diet | 214 | b | clinical, no home in the design: new item MHQ.MCQ371D (design change DC-N_nhanes-02) |
| `MH.MCQ500` | Ever told you had any liver condition | 33 | b | clinical, no home in the design: new item MHQ.MCQ500 (design change DC-N_nhanes-02) |
| `MH.MCQ510A` | Liver condition: Fatty liver | 3 | b | clinical, no home in the design: new item MHQ.MCQ510A (design change DC-N_nhanes-02) |
| `MH.MCQ510C` | Liver condition: Liver cirrhosis | 1 | b | clinical, no home in the design: new item MHQ.MCQ510C (design change DC-N_nhanes-02) |
| `MH.MCQ510F` | Liver condition: Other liver disease | 4 | b | clinical, no home in the design: new item MHQ.MCQ510F (design change DC-N_nhanes-02) |
| `MH.MCQ520` | Abdominal pain during past 12 months? | 203 | b | clinical, no home in the design: new item MHQ.MCQ520 (design change DC-N_nhanes-02) |
| `MH.MCQ530` | Where was the most uncomfortable pain | 42 | b | clinical, no home in the design: new item MHQ.MCQ530 (design change DC-N_nhanes-02) |
| `MH.MCQ540` | Ever seen a DR about this pain | 42 | b | clinical, no home in the design: new item MHQ.MCQ540 (design change DC-N_nhanes-02) |
| `MH.MCQ550` | Has DR ever said you have gallstones | 203 | b | clinical, no home in the design: new item MHQ.MCQ550 (design change DC-N_nhanes-02) |
| `MH.MCQ560` | Ever had gallbladder surgery? | 203 | b | clinical, no home in the design: new item MHQ.MCQ560 (design change DC-N_nhanes-02) |
| `MH.MCQ570` | Age when 1st had gallbladder surgery? | 19 | b | clinical, no home in the design: new item MHQ.MCQ570 (design change DC-N_nhanes-02) |
| `MH.OSQ230` | Any metal objects inside your body? | 143 | b | clinical, no home in the design: new item MHQ.OSQ230 (design change DC-N_nhanes-02) |
| `MH.RHD018` | Estimated age in months at menarche | 4 | b | clinical, no home in the design: new item MHQ.RHD018 (design change DC-N_nhanes-02) |
| `SV.VISIT` | Visit name (legacy) | 600 | s — supplemental | loaded RAW-exact in the supplemental form SVSUPP.VISIT (design change DC-N_nhanes-04, H-265) |
| `VS.BMDSTATS` | Body Measures Component Status Code | 300 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMDSTATS (design change DC-N_nhanes-04, H-265) |
| `VS.BMIARMC` | Arm Circumference Comment | 5 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMIARMC (design change DC-N_nhanes-04, H-265) |
| `VS.BMIARML` | Upper Arm Length Comment | 5 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMIARML (design change DC-N_nhanes-04, H-265) |
| `VS.BMIHIP` | Hip Circumference Comment | 5 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMIHIP (design change DC-N_nhanes-04, H-265) |
| `VS.BMIHT` | Standing Height Comment | 1 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMIHT (design change DC-N_nhanes-04, H-265) |
| `VS.BMILEG` | Upper Leg Length Comment | 5 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMILEG (design change DC-N_nhanes-04, H-265) |
| `VS.BMIWAIST` | Waist Circumference Comment | 7 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMIWAIST (design change DC-N_nhanes-04, H-265) |
| `VS.BMIWT` | Weight Comment | 6 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BMIWT (design change DC-N_nhanes-04, H-265) |
| `VS.BMXARMC` | Arm Circumference (cm) | 290 | b | clinical, no home in the design: new item VS.BMXARMC (design change DC-N_nhanes-03) |
| `VS.BMXARML` | Upper Arm Length (cm) | 290 | b | clinical, no home in the design: new item VS.BMXARML (design change DC-N_nhanes-03) |
| `VS.BMXBMI` | Body Mass Index (kg/m**2) | 289 | b | clinical, no home in the design: new item VS.BMXBMI (design change DC-N_nhanes-03) |
| `VS.BMXHIP` | Hip Circumference (cm) | 226 | b | clinical, no home in the design: new item VS.BMXHIP (design change DC-N_nhanes-03) |
| `VS.BMXLEG` | Upper Leg Length (cm) | 249 | b | clinical, no home in the design: new item VS.BMXLEG (design change DC-N_nhanes-03) |
| `VS.BMXRECUM` | Recumbent Length (cm) | 22 | b | clinical, no home in the design: new item VS.BMXRECUM (design change DC-N_nhanes-03) |
| `VS.BMXWAIST` | Waist Circumference (cm) | 281 | b | clinical, no home in the design: new item VS.BMXWAIST (design change DC-N_nhanes-03) |
| `VS.BPAARM` | Arm selected | 246 | b | clinical, no home in the design: new item VS.BPAARM (design change DC-N_nhanes-03) |
| `VS.BPACSZ` | Coded cuff size | 245 | b | clinical, no home in the design: new item VS.BPACSZ (design change DC-N_nhanes-03) |
| `VS.BPAEN1` | Enhancement used first reading | 220 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BPAEN1 (design change DC-N_nhanes-04, H-265) |
| `VS.BPAEN2` | Enhancement used second reading | 234 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BPAEN2 (design change DC-N_nhanes-04, H-265) |
| `VS.BPAEN3` | Enhancement used third reading | 235 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BPAEN3 (design change DC-N_nhanes-04, H-265) |
| `VS.BPAEN4` | Enhancement used fourth reading | 21 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.BPAEN4 (design change DC-N_nhanes-04, H-265) |
| `VS.BPXCHR` | 60 sec HR (30 sec HR * 2) | 41 | b | clinical, no home in the design: new item VS.BPXCHR (design change DC-N_nhanes-03) |
| `VS.BPXDI1` | Diastolic: Blood pres (1st rdg) mm Hg | 220 | a | clinical; the design's VS.VSORRES_DIABP has a home: mapped to it (unit MMHG) |
| `VS.BPXDI2` | Diastolic: Blood pres (2nd rdg) mm Hg | 234 | b | clinical, no home in the design: new item VS.BPXDI2 (design change DC-N_nhanes-03) |
| `VS.BPXDI3` | Diastolic: Blood pres (3rd rdg) mm Hg | 235 | b | clinical, no home in the design: new item VS.BPXDI3 (design change DC-N_nhanes-03) |
| `VS.BPXDI4` | Diastolic: Blood pres (4th rdg) mm Hg | 21 | b | clinical, no home in the design: new item VS.BPXDI4 (design change DC-N_nhanes-03) |
| `VS.BPXML1` | MIL: maximum inflation levels (mm Hg) | 242 | b | clinical, no home in the design: new item VS.BPXML1 (design change DC-N_nhanes-03) |
| `VS.BPXPTY` | Pulse type | 242 | b | clinical, no home in the design: new item VS.BPXPTY (design change DC-N_nhanes-03) |
| `VS.BPXPULS` | Pulse regular or irregular? | 283 | b | clinical, no home in the design: new item VS.BPXPULS (design change DC-N_nhanes-03) |
| `VS.BPXSY2` | Systolic: Blood pres (2nd rdg) mm Hg | 234 | b | clinical, no home in the design: new item VS.BPXSY2 (design change DC-N_nhanes-03) |
| `VS.BPXSY3` | Systolic: Blood pres (3rd rdg) mm Hg | 235 | b | clinical, no home in the design: new item VS.BPXSY3 (design change DC-N_nhanes-03) |
| `VS.BPXSY4` | Systolic: Blood pres (4th rdg) mm Hg | 21 | b | clinical, no home in the design: new item VS.BPXSY4 (design change DC-N_nhanes-03) |
| `VS.PEASCCT1` | Blood Pressure Comment | 19 | s — supplemental | loaded RAW-exact in the supplemental form VSSUPP.PEASCCT1 (design change DC-N_nhanes-04, H-265) |

## Counts

- class a: 1 column
- class b: 119 columns (69 on the new form `MHQ`, 50 on CM, DM and VS)
- class s: 37 columns (one of them, `LBSUPP.LBTESTCD`, is the record-order key item of `LBSUPP` next to `LB.LBTEST`)
- total: 157 columns

