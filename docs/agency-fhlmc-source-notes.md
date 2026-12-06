# Freddie Mac baseline source notes — MPE-377 Phase 3

Reference: `docs/freddie-mac-seller-servicer-guide-2026-11-04.pdf`, Bulletin 2026-15, published 2026-11-04.

Baseline sources: Section 4201.3 (amortization/terms, PDF pp. 528-529); Sections 4201.12-4201.13 (second home/investment restrictions, PDF pp. 536-542); Section 4203.1 (ratio matrix and 2026 amounts, PDF pp. 561-564); Section 4301.5(c) (cash-out seasoning, PDF pp. 618-619); Sections 4401.1-4401.2 (SOFR ARM/margin/qualifying-rate requirements, PDF pp. 653-658); Section 5102.2 (LPA/manual treatment, PDF pp. 983-985); Section 5401.2(d) (manual 45% DTI and cash-out capacity presumption, PDF pp. 1358-1359); Exhibit 25 (manual Indicator Score minima). Canonical `loan.hcltv` maps to Freddie HTLTV and `borrower.creditScore` is only a proxy for Indicator Score.

Program sources: Home Possible Chapter 4501 (PDF pp. 742-759); HomeOne Section 4605.1 (PDF pp. 818-823); Refi Possible Sections 4302.1-4302.5 (PDF pp. 636-644); CHOICERenovation Sections 4607.1/4607.4-4607.6 (PDF pp. 862-880); CHOICEHome Section 5703.12 (PDF pp. 1684-1690); GreenCHOICE Sections 4606.1-4606.4 (PDF pp. 824-841); super conforming Sections 4603.1-4603.5 (PDF pp. 812-816).

Known gaps kept as metadata: county/unit-specific high-cost limits; multi-borrower Indicator Score selection; Affordable Second identity and 105% TLTV exceptions; non-occupying borrower facts; financed-property counts; title-duration facts distinct from existing-loan seasoning; 60+ day delinquency severity; HPML/current-index facts; certified CHOICEHome status; renovation completion facts; appraisal/ACE, documentation, escrow, education, project review and delivery workflows.

## MPE-419 Phase 7 completion review — 2026-12-06

Authoritative channel checked: Freddie Mac Single-Family Seller/Servicer Guide and Bulletin 2026-15, published 2026-11-04 (`https://guide.freddiemac.com/`). The local comprehensive PDF is current through that bulletin. Bulletin selling updates were reviewed for eligibility impact: equity-buyout refinances are treated as no-cash-out refinances with process/documentation facts not currently canonical; VantageScore 4.0 is an input model fact and Exhibit 25 states that the same minimum Indicator Score applies regardless of credit-score model; ULDD, rental-income documentation, asset-verification, and system-license updates are process-only or no-impact for the current PII-free eligibility contract.

Artifact completion/corrections in this phase:

| Inventory row | Classification | MPEx treatment |
| --- | --- | --- |
| Fixed and SOFR ARM conforming products | executable-eligibility | `FHLMC30/20/15/10` and `FHLMC5ARM/7ARM/10ARM` retain exact term/ARM dimensions and LPA/manual execution paths. |
| Base purchase/no-cash-out ratio, occupancy, unit, term, DTI, and LPA/manual rules | executable-eligibility | `eligibility.base.fhlmc.fixed` and `.arm`; HTLTV maps to `loan.hcltv`, TLTV to `loan.tltv`. |
| Manual cash-out Indicator Score floor | executable-eligibility | corrected to Exhibit 25 cash-out bands: 620/680 at or below 70% and 720 above 70%, with second-home/investment manual remains ineligible. |
| Home Possible | mixed | corrected Freddie-specific ratio caps: fixed 1-unit 97%, fixed 2+-unit 95%, ARM 1-2-unit 95%, ARM 3-4-unit 75%; manufactured-home/CHOICEHome 97% interaction and Affordable Second 105% TLTV remain input/variant gaps. |
| HomeOne | mixed | fixed-rate LPA-Accept first-time-buyer overlay retained; certified CHOICEHome status is an input gap. |
| Refi Possible | mixed | Freddie-owned/seasoned/benefit/payment-history overlay retained; title duration and exact delinquency severity remain input gaps. |
| CHOICERenovation / GreenCHOICE | mixed | executable cost/purpose gates retained; completion, escrow, appraisal, and as-completed-value work is process-only/input-gap content. |
| CHOICEHome | mixed | purchase/no-cash-out purpose restriction added; LPA Accept, one-unit primary, and manufactured-home requirements retained. Certified label/notice, construction elements, final inspection, appraisal, and program-plus-ARM interaction remain input/process gaps. |
| Super conforming | mixed | mandatory layer retained; county/unit ceilings are reference-data gaps and manufactured homes remain ineligible. |
| Temporary subsidy buydown | partially executable | new `fhlmcTemporaryBuydown` mandatory variant implements cash-out/investment/term/type-term and 5/6 ARM 3-4-unit prohibitions from Section 4204.3. Bought-down-rate schedule, lender-credit-derived funding, qualification rate, custodial-account, documentation, servicing, and delivery facts are input/process gaps. |
| Equity buyout refinance | input-gap/process-only | Bulletin 2026-15 classifies it as no-cash-out, but canonical inputs do not identify equity-buyout proceeds, joint-ownership duration, inheritance exception, or written agreement. No fake executable outcome was added. |
