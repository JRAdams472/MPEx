# FHA source notes

Reference copy: `docs/fha-single-family-housing-policy-handbook-4000-1-2026-08-12.pdf`, FHA Single Family Housing Policy Handbook 4000.1, transmittal issued 2026-08-12 (Update 18). The transmittal is the current HUD handbook text effective 2026-11-10.

Post-transmittal/publication-adjacent Mortgagee Letters reviewed on 2026-12-06:

| Publication | Disposition |
| --- | --- |
| ML 2026-06, Limited 203(k) maximum draw count | Already incorporated in the 2026-08-12 handbook text at II.A.8.a; no separate seed delta. |
| ML 2026-11, alternative credit-score models | Future-effective 2027-01-01. It does not change current MDCS/LTV thresholds; monitor before the effective date. |
| ML 2026-14, child support and federal debt | Future-effective 2027-03-18. It does not change current manual-ratio or liability handling; monitor before the effective date. |
| ML 2026-09, ML 2026-07, ML 2026-02 | Process/administrative scope only; no executable MPEx eligibility or pricing delta. |

## Inventory and implementation disposition

| Handbook row | MPEx artifact | Disposition |
| --- | --- | --- |
| II.A.1.b.ii(A)(3), pp. 151-152 — MDCS definition/selection and below-500 ineligibility | `eligibility.base.fha.fixed`, `eligibility.base.fha.arm` | Executable. Streamline and Sections 247/248 exceptions are handled by overlays. |
| II.A.1.b.iii(A), pp. 159-160 — principal-residence occupancy | FHA base decisions | Executable for standard loans; streamline occupancy treatment is program-specific. |
| II.A.2.a.ii, pp. 177-178 — Nationwide Mortgage Limits | none | **Data gap.** Limits are MSA/county reference data published periodically; no universal county limit is hardcoded. |
| II.A.2.a.iii-iv, p. 178 — base loan amount before financed UFMIP and 3.5% MRI | FHA base decisions; `llpa.fha.ufmip` | Partially executable. LTV rules use caller-supplied base scenario facts; source-of-funds/MRI documentation is process-only and exact base/financed amount splitting is an input-contract gap. |
| II.A.2.b.i, p. 179 — MDCS 580+ maximum financing, 500-579 limited to 90% LTV | FHA base decisions | Executable except streamline/Sections 247/248 exemptions. Nontraditional/insufficient credit remains an input gap because omitting MDCS is not evidence of insufficient credit. |
| II.A.2.b.ii(A), pp. 180-181 — identity-of-interest and tenant/landlord 85% purchase LTV limits and exceptions | `fha203b` additional rules | Executable using `underwriting.identityOfInterest`, `underwriting.tenantLandlordRelationship`, and explicit `underwriting.identityOfInterestException` values: `familyMemberPrincipalResidence`, `builderEmployeePurchase`, `corporateTransfer`, `tenantPurchase6Months`. Documentation remains process-only. |
| II.A.2.b.ii(B), p. 181 — non-occupying borrower 75% LTV limit and one-unit family-member exception | `fha203b` additional rules | Conditionally executable using extension facts `borrower.hasNonOccupyingCoBorrower` and `borrower.nonOccupyingCoBorrowerFamilyMember`; missing relationship is an `input.required` fact. Family-member sale/two-to-four-unit exclusions are conservative rule inputs, not document adjudication. |
| II.A.2.d-e, p. 182 — 30-year maximum term; UFMIP/annual MIP framework | FHA base decisions and FHA MIP matrices | Executable. Financed UFMIP and recurring annual MIP are separate borrower-cost components. |
| II.A.5.vii-viii, pp. 357-360 — manual qualifying ratios and compensating factors | `fha203b` additional rules | Partially executable. Explicit TOTAL `accept`/`approveEligible` outcomes bypass the published manual matrix because TOTAL's proprietary risk algorithm is not a handbook table. Otherwise missing `housingExpenseRatio`/`totalDti` are required inputs. Caller-attested `underwriting.compensatingFactors` entries (`cashReserves`, `minimalHousingPaymentIncrease`, `residualIncome`, `noDiscretionaryDebt`, `significantAdditionalIncome`) select the documented ratio tier; verification/documentation is process-only. `property.energyEfficientHome` selects the EEH stretch tier when no stronger compensating-factor tier applies. |
| II.A.8.a, pp. 390-424 — Standard/Limited 203(k) | `fha203k` | Partially executable. Minimum/maximum renovation-cost checks are executable where facts exist. Consultant, work write-up, escrow, draw, change-order, completion, mixed-use, structural-eligibility, and as-completed-value workflows remain process/input gaps. ML 2026-06 draw-count change is process-only. |
| II.A.8.b, pp. 425-427 — 203(h) disaster victims | `fha203h` | Partially executable. PDMDA classification and 100% LTV relaxation are represented; prior residence destruction/displacement, application deadline dates, and flexible documentation remain input/process gaps. |
| II.A.8.d, pp. 434-455 — cash-out, rate-and-term/simple, and streamline refinances | FHA base decisions; `fhaStreamline` | Partially executable. Outer LTVs, purpose, existing-FHA and six-month seasoning checks are represented. Ownership/occupancy duration, payment history, maximum mortgage calculation, UFMIP refund amount, and closing-cost/payoff components need additional facts. |
| II.A.8.d.v(C), pp. 445-454 — Streamline net tangible benefit | `fhaStreamline` additional rules | Conditional input handling. Eligibility evaluation has no note-rate context, so MPEx requires caller/upstream `transaction.refinanceBenefit.netTangibleBenefit` rather than fabricating a combined-rate result. For term reductions of at least 36 months, `paymentIncreaseAmount` is required and may not exceed $50. The exact combined-rate table inputs (prior/new rate plus MIP, ARM months-to-adjustment, term reduction) remain upstream underwriting facts. |
| II.A.8.f, pp. 456-458 — Section 251 ARMs | `FHA1ARM`, `FHA3ARM`, `FHA5ARM`, `FHA7ARM`, `FHA10ARM`; ARM base/product decisions | Executable representative variants for all five initial fixed periods. Index must be CMT or 30-day average SOFR, temporary buydowns are disallowed, and terms may not exceed 30 years. Margins/caps are product economics, not agency price adjustments; detailed cap configuration remains product/reference data. |
| II.A.8.g, pp. 459-461 — Section 248 Indian Land | `fha248` | Partially executable. Leasehold, principal residence, and cooperative exclusion are executable. Tribal certification/membership, eviction-procedure certification, first-lien/recordation, rider, and assumption approval are process/input gaps. Standard FHA UFMIP is suppressed; Appendix 1.0 annual MIP still applies. |
| II.A.8.h, pp. 462-465 — Section 247 Hawaiian Home Lands | `fha247` | Partially executable. Hawaii leasehold/occupancy, cash-out LTV/use restrictions, and term/financed-dependent upfront MIP are executable. DHHL eligibility, lease/succession, rider, consent, cost-approach appraisal, and recording are process/input gaps. Standard UFMIP and annual MIP are suppressed because Section 247 uses its one-time upfront MIP and assesses no annual MIP. |
| Appendix 1.0, pp. 1749-1750 — UFMIP and annual MIP charts | `llpa.fha.ufmip`, `llpa.fha.annualMip11yr`, `llpa.fha.annualMipTerm`, `llpa.fha.s247.ufmip.financed`, `llpa.fha.s247.ufmip.upfront` | Executable for non-legacy loans using `loan.amount`, `loan.termMonths`, `loan.ltv`, and `transaction.fhaUpfrontMipFinanced`. The chart's $726,200 base-loan-amount threshold is encoded as published. Duration is represented by artifact separation (`11yr` versus mortgage `Term`) and metadata. Loans endorsed on/before 2009-05-31 require legacy endorsement facts and remain an input gap. |

## Legacy compatibility artifact

`fha247248` remains as a legacy umbrella overlay for compatibility with previously seeded catalogs, but it cannot correctly distinguish Section 247 from Section 248 cost treatment. New integrations should select `fha247` or `fha248`; both conflict with the umbrella in variant expansion.

## Intentional gaps that must not become hidden Rust outcomes

- FHA county/MSA Nationwide Mortgage Limit lookup is external reference data.
- Appraisal/property acceptability, citizenship/residency, participant exclusion, source-of-funds, and endorsement workflows are process-only.
- Canonical `loan.amount` remains the sole pricing conversion basis. Exact base-versus-financed loan amount splitting is an input-contract gap even though UFMIP and MIP economics are separately attributed.
- UFMIP refund credits on FHA-to-FHA refinance require prior endorsement date, original UFMIP, and refinance timing facts; they are not approximated.
