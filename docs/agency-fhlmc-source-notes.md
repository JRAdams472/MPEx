# Freddie Mac baseline source notes — MPE-377 Phase 3

Reference: `docs/freddie-mac-seller-servicer-guide-2026-11-04.pdf`, Bulletin 2026-15, published 2026-11-04.

Baseline sources: Section 4201.3 (amortization/terms, PDF pp. 528-529); Sections 4201.12-4201.13 (second home/investment restrictions, PDF pp. 536-542); Section 4203.1 (ratio matrix and 2026 amounts, PDF pp. 561-564); Section 4301.5(c) (cash-out seasoning, PDF pp. 618-619); Sections 4401.1-4401.2 (SOFR ARM/margin/qualifying-rate requirements, PDF pp. 653-658); Section 5102.2 (LPA/manual treatment, PDF pp. 983-985); Section 5401.2(d) (manual 45% DTI and cash-out capacity presumption, PDF pp. 1358-1359); Exhibit 25 (manual Indicator Score minima). Canonical `loan.hcltv` maps to Freddie HTLTV and `borrower.creditScore` is only a proxy for Indicator Score.

Program sources: Home Possible Chapter 4501 (PDF pp. 742-759); HomeOne Section 4605.1 (PDF pp. 818-823); Refi Possible Sections 4302.1-4302.5 (PDF pp. 636-644); CHOICERenovation Sections 4607.1/4607.4-4607.6 (PDF pp. 862-880); CHOICEHome Section 5703.12 (PDF pp. 1684-1690); GreenCHOICE Sections 4606.1-4606.4 (PDF pp. 824-841); super conforming Sections 4603.1-4603.5 (PDF pp. 812-816).

Known gaps kept as metadata: county/unit-specific high-cost limits; multi-borrower Indicator Score selection; Affordable Second identity and 105% TLTV exceptions; non-occupying borrower facts; financed-property counts; title-duration facts distinct from existing-loan seasoning; 60+ day delinquency severity; HPML/current-index facts; certified CHOICEHome status; renovation completion facts; appraisal/ACE, documentation, escrow, education, project review and delivery workflows.
