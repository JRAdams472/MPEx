/** Canonical PII-free loan scenario contract shared by eligibility and pricing.
 *  Mirrors `LoanScenario` in src/domain/loan.rs. Every field is optional;
 *  index signatures preserve forward-compatible extension facts. */

export type OpenString<T extends string> = T | (string & {});

export type LoanPurpose =
  | "purchase"
  | "rateTermRefi"
  | "streamlineRefi"
  | "cashOutRefi";
export type LoanType = "conventional" | "fha" | "va" | "usda" | "jumbo";
export type Amortization = "fixed" | "arm";
export type PropertyType =
  | "sfr"
  | "condo"
  | "townhouse"
  | "multiUnit2_4"
  | "manufactured"
  | "pud";
export type Occupancy = "primary" | "secondHome" | "investment";
export type CreditModel = OpenString<"FICO" | "VantageScore" | "F10T">;
export type CreditScoreSource = OpenString<
  "triMerge" | "singleBureau" | "jointMerged"
>;
export type UnderwritingPath = OpenString<"manual" | "du" | "lpa" | "streamline" | "gus">;
export type AusRecommendation = OpenString<
  | "approveEligible"
  | "approveIneligible"
  | "accept"
  | "caution"
  | "refer"
  | "referWithCaution"
  | "ineligible"
  | "outOfScope"
>;
export type ProjectApprovalStatus = OpenString<
  "approved" | "conditionallyApproved" | "notApproved" | "notRequired"
>;
export type TemporaryBuydownType = OpenString<"1-0" | "2-1" | "3-2-1">;
export type ExistingLoanAgency = OpenString<
  "fnma" | "fhlmc" | "fha" | "va" | "usda" | "nonAgency"
>;
export type VaCoeStatus = OpenString<"confirmed" | "notConfirmed" | "notRequired">;

export interface ArmDetails {
  initialFixedMonths?: number;
  index?: string;
  margin?: number;
  adjustmentIntervalMonths?: number;
  initialAdjustmentCapPercent?: number;
  periodicAdjustmentCapPercent?: number;
  lifetimeCapPercent?: number;
  [key: string]: unknown;
}

export interface LoanSection {
  purpose?: LoanPurpose;
  type?: LoanType;
  amount?: number;
  /** Base loan amount before any financed agency fee/premium. */
  baseAmount?: number;
  termMonths?: number;
  amortization?: Amortization;
  arm?: ArmDetails;
  interestOnly?: boolean;
  ltv?: number;
  cltv?: number;
  hcltv?: number;
  tltv?: number;
  /** Legacy total-DTI alias retained for backwards compatibility. */
  dti?: number;
  totalDti?: number;
  housingExpenseRatio?: number;
  residualIncome?: number;
  units?: number;
  [key: string]: unknown;
}

export interface PropertySection {
  type?: PropertyType;
  occupancy?: Occupancy;
  state?: string;
  county?: string;
  appraisedValue?: number;
  purchasePrice?: number;
  ruralEligible?: boolean;
  projectApprovalStatus?: ProjectApprovalStatus;
  projectApprovalSource?: string;
  manufacturedHomeClass?: string;
  aduCount?: number;
  leasehold?: boolean;
  energyEfficientHome?: boolean;
  declaredDisasterArea?: boolean;
  disasterType?: string;
  [key: string]: unknown;
}

export interface VaBorrowerFacts {
  entitlementAmount?: number;
  entitlementUsed?: number;
  coeStatus?: VaCoeStatus;
  fundingFeeExempt?: boolean;
  [key: string]: unknown;
}

export interface BorrowerSection {
  /** Representative credit score (legacy canonical flat field). */
  creditScore?: number;
  creditModel?: CreditModel;
  minimumDecisionCreditScore?: number;
  creditScoreSource?: CreditScoreSource;
  householdIncome?: number;
  householdSize?: number;
  amiRatio?: number;
  firstTimeBuyer?: boolean;
  selfEmployed?: boolean;
  reservesMonths?: number;
  escrowWaiver?: boolean;
  homeownershipEducationComplete?: boolean;
  housingCounselingComplete?: boolean;
  hasNonOccupyingCoBorrower?: boolean;
  nonOccupyingCoBorrowerFamilyMember?: boolean;
  va?: VaBorrowerFacts;
  [key: string]: unknown;
}

export interface ScenarioSection {
  lockTermDays?: number;
  programs?: string[];
  asOf?: string;
  [key: string]: unknown;
}

export interface UnderwritingSection {
  path?: UnderwritingPath;
  ausRecommendation?: AusRecommendation;
  identityOfInterest?: boolean;
  tenantLandlordRelationship?: boolean;
  identityOfInterestException?: string;
  compensatingFactors?: string[];
  usdaRatioWaiverApproved?: boolean;
  [key: string]: unknown;
}

export interface TemporaryBuydown {
  type?: TemporaryBuydownType;
  termMonths?: number;
  fundingSource?: string;
  [key: string]: unknown;
}

export interface RefinanceBenefitInputs {
  rateReductionPercent?: number;
  paymentReductionAmount?: number;
  paymentReductionPercent?: number;
  netTangibleBenefit?: boolean;
  termReductionMonths?: number;
  paymentIncreaseAmount?: number;
  recoupmentMonths?: number;
  [key: string]: unknown;
}

export interface TransactionSection {
  temporaryBuydown?: TemporaryBuydown;
  renovationCost?: number;
  renovationType?: string;
  energyImprovementCost?: number;
  downPaymentPercent?: number;
  vaFundingFeeFinanced?: boolean;
  fhaUpfrontMipFinanced?: boolean;
  documentedHomeImprovementUse?: boolean;
  debtConsolidationCashOut?: boolean;
  usdaRefinanceType?: OpenString<"nonStreamlined" | "streamlined" | "streamlinedAssist">;
  usdaGuaranteeFeeFinanced?: boolean;
  refinanceBenefit?: RefinanceBenefitInputs;
  [key: string]: unknown;
}

export interface PaymentHistory {
  latePayments180Days?: number;
  latePayments12Months?: number;
  latePayments24Months?: number;
  monthsSinceLastLatePayment?: number;
  current?: boolean;
  [key: string]: unknown;
}

export interface ExistingLoanSection {
  agency?: ExistingLoanAgency;
  type?: LoanType;
  monthsSeasoned?: number;
  paymentHistory?: PaymentHistory;
  currentPayment?: number;
  proposedPayment?: number;
  [key: string]: unknown;
}

export interface LoanScenario {
  loan?: LoanSection;
  property?: PropertySection;
  borrower?: BorrowerSection;
  scenario?: ScenarioSection;
  underwriting?: UnderwritingSection;
  transaction?: TransactionSection;
  existingLoan?: ExistingLoanSection;
  [key: string]: unknown;
}
