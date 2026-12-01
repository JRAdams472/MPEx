# Agency input-field dependency catalog

This catalog maps canonical PII-free input facts to the seeded agency baseline.
The schema contract remains `docs/loan-model.md`; this file is the rule-author
dependency reference.

Evaluation does not derive missing facts, perform I/O, geocode, calculate
residual income, inspect AUS output, or infer agency outcomes in Rust. Callers
or upstream services supply facts; rules consume those facts explicitly.

## Core loan and product facts

| Input path | Used by | Notes / gaps |
|---|---|---|
| `loan.type` | all agency bases and `appliesTo` filters | conventional, FHA, VA, USDA, jumbo |
| `loan.purpose` | all agency bases and overlays | purchase, rate/term, streamline, and cash-out behavior is agency-specific |
| `loan.amount` | conforming/high-balance logic | county/MSA high-cost limits are reference-data gaps |
| `loan.termMonths` + injected `product.termMonths` | term buckets in base decisions | product term is a bucket anchor, not user input |
| `loan.amortization`, `loan.arm.initialFixedMonths` | fixed/ARM bases, ARM constraints, buydown rules | margin/index/cap details remain gaps where agencies require them |
| `loan.interestOnly` | product restrictions where applicable | consume as a fact; do not infer it from amortization |
| `loan.ltv`, `loan.cltv`, `loan.hcltv`, `loan.tltv` | maximum-ratio matrices | independent caller-supplied facts; TLTV is primarily Freddie-oriented |
| `loan.dti`, `loan.totalDti` | DTI caps and manual/AUS distinctions | `dti` is legacy; new rules prefer `totalDti` |
| `loan.housingExpenseRatio` | USDA front-end ratio rules | caller supplied, not calculated |
| `loan.units` | one- to four-unit caps | detailed exceptions can require additional transaction facts |

## Property facts

| Input path | Used by | Notes / gaps |
|---|---|---|
| `property.occupancy` | all agency bases and overlays | primary/second-home/investment distinctions drive ratio and program eligibility |
| `property.type` | manufactured, renovation, tenant, FHA/USDA constraints | program-specific manufactured features are not fully granular |
| `property.state` | tenant demonstrations and future geographic rules | no agency state matrix is hardcoded |
| `property.county` | reserved for county-limit rules | no versioned county-limit reference dataset yet |
| `property.appraisedValue`, `property.purchasePrice` | renovation/maximum-mortgage logic where representable | as-completed and adjusted value are not distinct canonical facts |
| `property.ruralEligible` | USDA base/streamline logic | caller supplied; rural-map geocoding is follow-up automation |
| `property.projectApprovalStatus`, `property.projectApprovalSource` | project rules/process metadata | seeded rules do not fabricate project-review outcomes |
| `property.manufacturedHomeClass` | manufactured-housing constraints | MH Advantage/CHOICE feature facts remain gaps |
| `property.aduCount` | accessory-unit dependent rules | mostly reserved for future refinements |
| `property.leasehold` | FHA Sections 247/248 and leasehold restrictions | tribal/Hawaiian program variant facts remain gaps |
| `property.declaredDisasterArea`, `property.disasterType` | FHA 203(h) and disaster logic | declaration verification is process/data automation |

## Borrower facts

| Input path | Used by | Notes / gaps |
|---|---|---|
| `borrower.creditScore` | representative credit rules and legacy matrices | retained for compatibility |
| `borrower.minimumDecisionCreditScore` | FHA MDCS/max-financing logic | caller supplied; MPEx does not calculate it from bureau data |
| `borrower.creditModel`, `borrower.creditScoreSource` | provenance/future score logic | facts only, not outcomes |
| `borrower.amiRatio` | HomeReady, RefiNow, HomePossible, RefiPossible, USDA income proxy | county/MSA income tables remain data gaps |
| `borrower.householdIncome` | future income-limit logic | insufficient without household/location reference data |
| `borrower.firstTimeBuyer` | first-time-buyer rules | all-occupying-borrower composition is a separate input gap |
| `borrower.reservesMonths` | manual-underwriting reserve rules | asset verification remains process-only |
| `borrower.homeownershipEducationComplete`, `borrower.housingCounselingComplete` | education/counseling requirements | provider, course type, and timing details are not modeled |
| `borrower.va.coeStatus` | VA COE gates | supplied after VA evidence review |
| `borrower.va.entitlementAmount`, `borrower.va.entitlementUsed` | VA entitlement checks | restoration/down-payment calculations are not fully derived |
| `borrower.va.fundingFeeExempt` | VA funding-fee matrices | exempt rows are mutually exclusive from non-exempt rows |

## Underwriting, transaction, and existing-loan facts

| Input path | Used by | Notes / gaps |
|---|---|---|
| `underwriting.path` | DU/LPA/manual/streamline distinctions | normalized transport fact only |
| `underwriting.ausRecommendation` | AUS-dependent rules | raw DU/LPA/GUS findings interpretation is follow-up automation |
| `underwriting.identityOfInterest`, `underwriting.tenantLandlordRelationship` | FHA transaction-risk rules | booleans exist, but exception facts are insufficient for faithful execution |
| `transaction.temporaryBuydown.*` | FNMA/FHLMC buydown overlays | escrow administration is process-only |
| `transaction.renovationCost`, `transaction.renovationType` | renovation programs | as-completed-value ratios, draw approvals, and structural classification remain gaps |
| `transaction.energyImprovementCost` | energy programs | audit/report type and completion evidence remain gaps |
| `transaction.refinanceBenefit.*` | RefiNow/RefiPossible/IRRRL benefit rules | caller/upstream supplied; MPEx does not calculate benefit facts during eligibility |
| `existingLoan.agency`, `existingLoan.type` | RefiNow, RefiPossible, FHA/VA/USDA streamline logic | canonical casing is camelCase `existingLoan`; lowercase `existingloan.*` strings are reason ids, not paths |
| `existingLoan.monthsSeasoned` | refinance seasoning rules | caller supplied; note dates/loan numbers are excluded as identifiers |
| `existingLoan.paymentHistory.*` | streamline/refinance payment rules | detailed delinquency distribution can require additional facts |
| `existingLoan.currentPayment`, `existingLoan.proposedPayment` | payment-benefit checks | upstream calculations may be required for exact comparisons |

## Scenario and injected facts

| Input path | Used by | Notes |
|---|---|---|
| `scenario.programs[]` | manual program attachment, including tenant overlays | tenant selection is explicit; there is no hidden tenant-resolution service |
| `scenario.lockTermDays` | pricing rate-sheet lookup | not an eligibility fact |
| `product.*` | injected per-product context | `product.agency` scopes same-loan conventional execution |
| `limits.conforming` | high-balance logic | county-specific high-cost limits are not yet reference data |

## Explicit derivation/automation boundaries

Keep these outside the idempotent evaluation path until designed as versioned
inputs or pre-evaluation services: county/MSA limit lookup, USDA rural-map
geocoding, VA residual-income calculation, raw AUS findings interpretation,
MDCS/ratio/payment-history derivation, recurring annual fees, and fixed-dollar
credits.
