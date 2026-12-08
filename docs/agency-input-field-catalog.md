# Agency input-field dependency catalog

This catalog maps canonical PII-free input facts to the seeded agency baseline.
The schema contract remains `docs/loan-model.md`; this file is the rule-author
dependency reference.

The rules engine does not perform I/O, geocode, calculate residual income,
inspect AUS output, or infer agency outcomes in Rust. Product search has a
separate pre-evaluation preparation layer for the narrow generic arithmetic in
`docs/product-input-preparation.md`; it never supplies the agency-specific
facts in this catalog unless the caller or a versioned upstream resolver did.

## Core loan and product facts

| Input path | Used by | Notes / gaps |
|---|---|---|
| `loan.type` | all agency bases and `appliesTo` filters | conventional, FHA, VA, USDA, jumbo |
| `loan.purpose` | all agency bases and overlays | purchase, rate/term, streamline, and cash-out behavior is agency-specific |
| `loan.amount` | conforming/high-balance logic and default cost-component amount basis | county/MSA high-cost limits are reference-data gaps |
| `loan.baseAmount` | VA/USDA financed-fee cost-component basis | explicit caller input; MPEx can add explicit financed-fee inputs when `loan.amount` is absent, but never infers whether a supplied amount is base or gross |
| `loan.termMonths` + injected `product.termMonths` | term buckets in base decisions | product term is a bucket anchor, not user input |
| `loan.amortization`, `loan.arm.initialFixedMonths` | fixed/ARM bases, ARM constraints, buydown rules | margin/index/cap details remain gaps where agencies require them |
| `loan.interestOnly` | product restrictions where applicable | consume as a fact; do not infer it from amortization |
| `loan.ltv`, `loan.cltv`, `loan.hcltv`, `loan.tltv` | maximum-ratio matrices | independent caller-supplied facts; TLTV is primarily Freddie-oriented |
| `loan.dti`, `loan.totalDti` | DTI caps and manual/AUS distinctions | `dti` is legacy; product search normalizes it to `totalDti` or derives total DTI only from explicit payment/debt/income inputs |
| `loan.housingExpenseRatio` | USDA front-end ratio rules | caller supplied or transparently derived from explicit proposed housing payment and monthly income |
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
| `borrower.amiRatio` | HomeReady, RefiNow, HomePossible, RefiPossible, USDA moderate-income test | caller computes against correct county/MSA/household limit; tables remain data gaps |
| `borrower.householdIncome`, `borrower.householdSize` | household/income-limit evidence inputs | insufficient without household/location reference data; USDA rules consume the computed AMI ratio rather than deriving it |
| `borrower.firstTimeBuyer` | first-time-buyer rules | all-occupying-borrower composition is a separate input gap |
| `borrower.reservesMonths` | manual-underwriting reserve rules | asset verification remains process-only |
| `borrower.homeownershipEducationComplete`, `borrower.housingCounselingComplete` | education/counseling requirements | provider, course type, and timing details are not modeled |
| `borrower.va.coeStatus` | VA COE gates | supplied after VA evidence review |
| `borrower.va.entitlementAmount`, `borrower.va.entitlementUsed` | VA entitlement checks | restoration/down-payment calculations are not fully derived |
| `borrower.va.fundingFeeExempt` | VA funding-fee matrices | exempt rows are mutually exclusive from non-exempt rows |

## Underwriting, transaction, and existing-loan facts

| Input path | Used by | Notes / gaps |
|---|---|---|
| `underwriting.path` | DU/LPA/manual/streamline/GUS distinctions | normalized transport fact only |
| `underwriting.ausRecommendation` | AUS-dependent rules | raw DU/LPA/GUS findings interpretation is follow-up automation |
| `underwriting.identityOfInterest`, `underwriting.tenantLandlordRelationship` | FHA transaction-risk rules | booleans exist, but exception facts are insufficient for faithful execution |
| `transaction.temporaryBuydown.*` | FNMA/FHLMC buydown overlays | escrow administration is process-only |
| `transaction.renovationCost`, `transaction.renovationType` | renovation programs | as-completed-value ratios, draw approvals, and structural classification remain gaps |
| `transaction.energyImprovementCost` | energy programs | audit/report type and completion evidence remain gaps |
| `transaction.refinanceBenefit.*` | RefiNow/RefiPossible/IRRRL/USDA streamline benefit rules | caller/upstream supplied; MPEx does not calculate benefit facts during eligibility |
| `transaction.usdaRefinanceType` | USDA non-streamlined/streamlined/streamlined-assist variant selection | explicit input; not inferred from the generic streamline execution path |
| `transaction.usdaGuaranteeFeeFinanced` | USDA upfront guarantee-fee election and max-LTV branch | binary financed/cash-paid election; partial financing is not canonical |
| `underwriting.usdaRatioWaiverApproved` | USDA 29-32/41-44 ratio-waiver branch | upstream approval fact; compensating-factor adjudication remains process-only |
| `existingLoan.agency`, `existingLoan.type` | RefiNow, RefiPossible, FHA/VA/USDA streamline logic | canonical casing is camelCase `existingLoan`; lowercase `existingloan.*` strings are reason ids, not paths |
| `existingLoan.monthsSeasoned` | refinance seasoning rules | caller supplied; note dates/loan numbers are excluded as identifiers |
| `existingLoan.paymentHistory.*` | streamline/refinance payment rules | includes 180-day and 12-month counts; detailed delinquency distribution/severity can require additional facts |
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
MDCS/ratio/payment-history derivation, exact serviced recurring-fee
amortization schedules, and fixed-dollar credit eligibility evidence.
