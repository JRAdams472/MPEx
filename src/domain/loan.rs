use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// PII-free loan scenario submitted to eligibility/pricing evaluation.
/// All sections/fields are optional; unknown extension fields are preserved
/// verbatim so rules can reference them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanScenario {
    #[serde(default)]
    pub loan: LoanSection,
    #[serde(default)]
    pub property: PropertySection,
    #[serde(default)]
    pub borrower: BorrowerSection,
    #[serde(default)]
    pub scenario: ScenarioSection,
    #[serde(default)]
    pub underwriting: UnderwritingSection,
    #[serde(default)]
    pub transaction: TransactionSection,
    #[serde(default)]
    pub existing_loan: ExistingLoanSection,
    /// Caller/pre-evaluation resolver supplied reference-data snapshot. These
    /// are inputs with provenance, not facts looked up inside the rules engine.
    #[serde(default)]
    pub reference_data: ReferenceDataSection,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl LoanScenario {
    /// Validates the payload shape, then returns the original JSON value so
    /// the engine context keeps every field (typed + extension).
    pub fn parse(value: &Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanSection {
    pub purpose: Option<LoanPurpose>,
    pub r#type: Option<LoanType>,
    pub amount: Option<f64>,
    /// Base loan amount before any financed agency fee/premium. This is an
    /// explicit transport input; the eval pipeline never derives it from
    /// `amount` because callers may supply either the base or gross note amount
    /// depending on their upstream accounting boundary.
    pub base_amount: Option<f64>,
    /// Borrower note rate in percent, when known. Fixed-rate derivations may
    /// use it; ARM qualifying-rate policy is not inferred from it.
    pub note_rate: Option<f64>,
    /// Explicit qualifying rate in percent supplied by upstream underwriting
    /// or a future versioned derivation artifact.
    pub qualifying_rate: Option<f64>,
    /// Monthly principal-and-interest payment used for underwriting. Caller
    /// supplied values always win over product-scoped derivation.
    pub principal_interest_payment: Option<f64>,
    /// Total proposed monthly housing payment used in ratio calculations.
    pub proposed_housing_payment: Option<f64>,
    /// Monthly housing cost other than principal and interest (for example
    /// taxes, insurance, HOA, and recurring mortgage insurance when those are
    /// product-independent inputs). Required before MPEx derives housing payment.
    pub additional_monthly_housing_cost: Option<f64>,
    pub term_months: Option<u32>,
    pub amortization: Option<Amortization>,
    pub arm: Option<ArmDetails>,
    pub interest_only: Option<bool>,
    pub ltv: Option<f64>,
    pub cltv: Option<f64>,
    pub hcltv: Option<f64>,
    pub tltv: Option<f64>,
    /// Legacy total-DTI field retained for backwards compatibility. New rules
    /// should prefer `totalDti`. Product-search input preparation normalizes
    /// this alias to `totalDti` when the newer field is absent.
    pub dti: Option<f64>,
    pub total_dti: Option<f64>,
    pub housing_expense_ratio: Option<f64>,
    pub residual_income: Option<f64>,
    pub units: Option<u32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmDetails {
    pub initial_fixed_months: Option<u32>,
    pub index: Option<String>,
    pub margin: Option<f64>,
    /// Months between post-fixed-period rate adjustments.
    pub adjustment_interval_months: Option<u32>,
    /// Maximum first adjustment in percentage points, from the note/product terms.
    pub initial_adjustment_cap_percent: Option<f64>,
    /// Maximum each subsequent periodic adjustment in percentage points.
    pub periodic_adjustment_cap_percent: Option<f64>,
    /// Maximum lifetime increase over the initial rate in percentage points.
    pub lifetime_cap_percent: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertySection {
    pub r#type: Option<PropertyType>,
    pub occupancy: Option<Occupancy>,
    pub state: Option<String>,
    /// County name — schema placeholder for future county-level loan-limit
    /// granularity (no consumer yet).
    pub county: Option<String>,
    pub appraised_value: Option<f64>,
    pub purchase_price: Option<f64>,
    pub rural_eligible: Option<bool>,
    pub project_approval_status: Option<ProjectApprovalStatus>,
    /// Source/system that supplied the project approval classification
    /// (for example fnma, fha, va, hud, lender, or a future source string).
    pub project_approval_source: Option<String>,
    /// Source-supplied manufactured-home classification. Canonical examples:
    /// singleWide, multiWide, modular; source-specific classes pass through.
    pub manufactured_home_class: Option<String>,
    pub adu_count: Option<u32>,
    pub leasehold: Option<bool>,
    /// Caller/source-certified energy-efficient-home eligibility fact.
    pub energy_efficient_home: Option<bool>,
    pub declared_disaster_area: Option<bool>,
    /// Disaster classification supplied by the source data (for example
    /// femaMajor, femaEmergency, state, local, or a future source string).
    pub disaster_type: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BorrowerSection {
    /// Representative credit score. Kept flat for backwards compatibility;
    /// agency rules that need the decision-score variant use
    /// `minimumDecisionCreditScore` instead.
    pub credit_score: Option<u32>,
    pub credit_model: Option<CreditModel>,
    pub minimum_decision_credit_score: Option<u32>,
    pub credit_score_source: Option<CreditScoreSource>,
    pub household_income: Option<f64>,
    /// Monthly qualifying income used for ratio derivation. This is separate
    /// from annual household income and must already reflect source inclusion rules.
    pub monthly_income: Option<f64>,
    /// Recurring monthly debt obligations excluding the proposed housing payment.
    pub monthly_debt: Option<f64>,
    /// Household-member count used by VA residual-income tables. The count is
    /// supplied by the caller after applying VA underwriting inclusion/exclusion rules.
    pub household_size: Option<u32>,
    /// Area median income ratio (percent) — drives program overlays
    /// (HomeReady/HomePossible attachment and eligibility).
    pub ami_ratio: Option<f64>,
    pub first_time_buyer: Option<bool>,
    pub self_employed: Option<bool>,
    pub reserves_months: Option<f64>,
    pub escrow_waiver: Option<bool>,
    pub homeownership_education_complete: Option<bool>,
    pub housing_counseling_complete: Option<bool>,
    /// Whether any co-borrower will not occupy the property.
    pub has_non_occupying_co_borrower: Option<bool>,
    /// Family-relationship fact used by agency non-occupying borrower exceptions.
    pub non_occupying_co_borrower_family_member: Option<bool>,
    pub va: Option<VaBorrowerFacts>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioSection {
    pub lock_term_days: Option<u32>,
    /// Explicitly requested program/feature overlay codes (manual attachment).
    pub programs: Option<Vec<String>>,
    pub as_of: Option<DateTime<Utc>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnderwritingSection {
    pub path: Option<UnderwritingPath>,
    pub aus_recommendation: Option<AusRecommendation>,
    pub identity_of_interest: Option<bool>,
    pub tenant_landlord_relationship: Option<bool>,
    /// Documented exception classification supplied by the source system.
    pub identity_of_interest_exception: Option<String>,
    /// Caller-attested compensating-factor classifications for manual underwriting.
    pub compensating_factors: Option<Vec<String>>,
    /// Whether the applicable USDA debt-ratio waiver, including compensating
    /// factors and Agency concurrence, has been approved upstream.
    pub usda_ratio_waiver_approved: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionSection {
    pub temporary_buydown: Option<TemporaryBuydown>,
    pub renovation_cost: Option<f64>,
    /// Renovation classification supplied by the caller/source system. Use a
    /// stable source taxonomy (for example standard, limited, structural,
    /// nonStructural); unknown future strings pass through as data.
    pub renovation_type: Option<String>,
    pub energy_improvement_cost: Option<f64>,
    /// Down payment as a percentage of the purchase price. VA funding-fee bands
    /// use this purchase-price percentage, which is intentionally distinct from LTV.
    pub down_payment_percent: Option<f64>,
    /// Whether the VA funding fee is financed into the note rather than paid in cash.
    pub va_funding_fee_financed: Option<bool>,
    /// Whether an FHA upfront premium is financed (true) or paid in cash (false).
    pub fha_upfront_mip_financed: Option<bool>,
    /// Cash-out proceeds use attestation for program-specific home-improvement tiers.
    pub documented_home_improvement_use: Option<bool>,
    /// Whether cash-out proceeds are used for debt consolidation.
    pub debt_consolidation_cash_out: Option<bool>,
    /// USDA refinance execution selected by the caller: nonStreamlined,
    /// streamlined, or streamlinedAssist. Source-specific future labels pass through.
    pub usda_refinance_type: Option<String>,
    /// Whether the USDA upfront guarantee fee is financed into the note rather than paid in cash.
    pub usda_guarantee_fee_financed: Option<bool>,
    /// Explicit financed-fee input bundle used by the pre-evaluation amount
    /// derivation. Individual fee identity remains visible rather than being
    /// smuggled into agency-specific Rust branches.
    pub financed_fees: Option<FinancedFees>,
    pub refinance_benefit: Option<RefinanceBenefitInputs>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinancedFees {
    /// Total financed fees/premiums added to `loan.baseAmount`.
    pub total: Option<f64>,
    pub upfront_mip: Option<f64>,
    pub va_funding_fee: Option<f64>,
    pub usda_guarantee_fee: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceDataSection {
    /// Resolver/source system that produced this snapshot (for example
    /// county-limit-service, income-limit-service, or caller).
    pub source: Option<String>,
    /// Source data version or publication identifier.
    pub version: Option<String>,
    /// RFC3339/business-date string for the resolved data snapshot.
    pub as_of: Option<String>,
    pub county_loan_limit: Option<f64>,
    pub high_cost_ceiling: Option<f64>,
    pub household_income_limit: Option<f64>,
    pub va_residual_income_requirement: Option<f64>,
    /// Resolver result for rural location eligibility. `property.ruralEligible`
    /// remains the rule-facing fact; this value documents the reference-data result.
    pub usda_rural_eligible: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemporaryBuydown {
    pub r#type: Option<TemporaryBuydownType>,
    pub term_months: Option<u32>,
    /// Party/source funding the buydown (seller, lender, borrower, builder,
    /// or a future source string).
    pub funding_source: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinanceBenefitInputs {
    pub rate_reduction_percent: Option<f64>,
    pub payment_reduction_amount: Option<f64>,
    pub payment_reduction_percent: Option<f64>,
    /// Caller/upstream net-tangible-benefit determination for agency streamline rules.
    pub net_tangible_benefit: Option<bool>,
    pub term_reduction_months: Option<u32>,
    /// Increase in combined principal, interest, and mortgage-insurance payment.
    pub payment_increase_amount: Option<f64>,
    /// Caller-calculated months required for allowable fees/closing costs to be
    /// recouped through reduced regular monthly payments (VA IRRRL).
    pub recoupment_months: Option<u32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingLoanSection {
    pub agency: Option<ExistingLoanAgency>,
    pub r#type: Option<LoanType>,
    pub months_seasoned: Option<u32>,
    pub payment_history: Option<PaymentHistory>,
    pub current_payment: Option<f64>,
    pub proposed_payment: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentHistory {
    /// Count of 30-day-or-worse late payments in the most recent 180 days.
    pub late_payments_180_days: Option<u32>,
    pub late_payments_12_months: Option<u32>,
    pub late_payments_24_months: Option<u32>,
    pub months_since_last_late_payment: Option<u32>,
    /// Whether the existing loan is current as of the evaluation input.
    pub current: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaBorrowerFacts {
    pub entitlement_amount: Option<f64>,
    pub entitlement_used: Option<f64>,
    pub coe_status: Option<VaCoeStatus>,
    pub funding_fee_exempt: Option<bool>,
    /// Explicit VA funding-fee first-use flag. Entitlement usage is related
    /// evidence but is not a substitute for this fee-table fact.
    pub funding_fee_first_use: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Which credit-scoring model produced `credit_score`. Known models are
/// typed; `Other` passes any future/unknown model string through so new
/// models don't need a schema change (it re-serializes to the original
/// string for ZEN).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreditModel {
    #[serde(rename = "FICO")]
    Fico,
    VantageScore,
    #[serde(rename = "F10T")]
    Fico10T,
    #[serde(untagged)]
    Other(String),
}

/// Source/collateral method behind the credit scores. Known values are
/// canonical; `Other` keeps future bureau/source labels additive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CreditScoreSource {
    TriMerge,
    SingleBureau,
    JointMerged,
    #[serde(untagged)]
    Other(String),
}

/// Canonical underwriting path. `du` and `lpa` are normalized system labels;
/// `streamline` covers agency streamline/non-credit-qualifying paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnderwritingPath {
    Manual,
    Du,
    Lpa,
    Streamline,
    Gus,
    #[serde(untagged)]
    Other(String),
}

/// Normalized AUS recommendation labels across DU/LPA/GUS and future systems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AusRecommendation {
    ApproveEligible,
    ApproveIneligible,
    Accept,
    Caution,
    Refer,
    ReferWithCaution,
    Ineligible,
    OutOfScope,
    #[serde(untagged)]
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectApprovalStatus {
    Approved,
    ConditionallyApproved,
    NotApproved,
    NotRequired,
    #[serde(untagged)]
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemporaryBuydownType {
    #[serde(rename = "1-0")]
    OneZero,
    #[serde(rename = "2-1")]
    TwoOne,
    #[serde(rename = "3-2-1")]
    ThreeTwoOne,
    #[serde(untagged)]
    Other(String),
}

/// Agency/investor associated with the borrower's existing loan. These are
/// input facts, distinct from evaluated product metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExistingLoanAgency {
    Fnma,
    Fhlmc,
    Fha,
    Va,
    Usda,
    NonAgency,
    #[serde(untagged)]
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VaCoeStatus {
    Confirmed,
    NotConfirmed,
    NotRequired,
    #[serde(untagged)]
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoanPurpose {
    Purchase,
    RateTermRefi,
    StreamlineRefi,
    CashOutRefi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoanType {
    Conventional,
    Fha,
    Va,
    Usda,
    Jumbo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Amortization {
    Fixed,
    Arm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PropertyType {
    Sfr,
    Condo,
    Townhouse,
    #[serde(rename = "multiUnit2_4")]
    MultiUnit2To4,
    Manufactured,
    Pud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Occupancy {
    Primary,
    SecondHome,
    Investment,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_fields_parse_and_round_trip() {
        let s: LoanScenario = serde_json::from_str(
            r#"{
                "property": {"state": "TX", "county": "Travis"},
                "borrower": {"creditScore": 740, "amiRatio": 75.5},
                "scenario": {"lockTermDays": 30, "programs": ["homeReady", "highBalance"]}
            }"#,
        )
        .unwrap();
        assert_eq!(s.property.county.as_deref(), Some("Travis"));
        assert_eq!(s.borrower.ami_ratio, Some(75.5));
        assert_eq!(
            s.scenario.programs,
            Some(vec!["homeReady".to_string(), "highBalance".to_string()])
        );
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["property"]["county"], "Travis");
        assert_eq!(v["borrower"]["amiRatio"], 75.5);
        assert_eq!(v["scenario"]["programs"][0], "homeReady");
    }

    #[test]
    fn overlay_fields_default_absent() {
        let s: LoanScenario = serde_json::from_str("{}").unwrap();
        assert_eq!(s.borrower.ami_ratio, None);
        assert_eq!(s.property.county, None);
        assert_eq!(s.scenario.programs, None);
    }

    #[test]
    fn credit_pair_parses_and_round_trips() {
        let s: BorrowerSection =
            serde_json::from_str(r#"{"creditScore": 740, "creditModel": "FICO"}"#).unwrap();
        assert_eq!(s.credit_score, Some(740));
        assert_eq!(s.credit_model, Some(CreditModel::Fico));
        // Re-serializes for ZEN as the same wire values.
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["creditScore"], 740);
        assert_eq!(v["creditModel"], "FICO");
    }

    #[test]
    fn known_models_deserialize() {
        for (s, want) in [
            ("FICO", CreditModel::Fico),
            ("VantageScore", CreditModel::VantageScore),
            ("F10T", CreditModel::Fico10T),
        ] {
            assert_eq!(
                serde_json::from_str::<CreditModel>(&format!("\"{s}\"")).unwrap(),
                want
            );
        }
    }

    #[test]
    fn future_model_passes_through() {
        let m: CreditModel = serde_json::from_str("\"ExperianNext\"").unwrap();
        assert_eq!(m, CreditModel::Other("ExperianNext".into()));
        assert_eq!(serde_json::to_value(&m).unwrap(), "ExperianNext");
    }

    #[test]
    fn non_string_model_rejected() {
        assert!(serde_json::from_str::<CreditModel>("123").is_err());
        assert!(serde_json::from_str::<CreditModel>("true").is_err());
    }
    #[test]
    fn canonical_agency_fixture_parses() {
        let raw = include_str!("../../tests/fixtures/canonical_agency_loan.json");
        let value: Value = serde_json::from_str(raw).unwrap();
        let s = LoanScenario::parse(&value).unwrap();

        assert_eq!(s.loan.hcltv, Some(85.0));
        assert_eq!(s.loan.tltv, Some(85.0));
        assert_eq!(s.loan.total_dti, Some(36.0));
        assert_eq!(s.loan.housing_expense_ratio, Some(24.0));
        assert_eq!(s.loan.residual_income, Some(2450.0));
        assert_eq!(s.loan.note_rate, Some(6.375));
        assert_eq!(s.loan.qualifying_rate, Some(7.0));
        assert_eq!(s.loan.principal_interest_payment, Some(1875.5));
        assert_eq!(s.loan.proposed_housing_payment, Some(2350.25));
        assert_eq!(s.loan.additional_monthly_housing_cost, Some(474.75));
        assert_eq!(s.borrower.minimum_decision_credit_score, Some(720));
        assert_eq!(
            s.borrower.credit_score_source,
            Some(CreditScoreSource::TriMerge)
        );
        assert_eq!(s.borrower.household_income, Some(118000.0));
        assert_eq!(s.borrower.monthly_income, Some(8200.0));
        assert_eq!(s.borrower.monthly_debt, Some(725.0));
        assert_eq!(
            s.borrower.va.as_ref().and_then(|v| v.coe_status.clone()),
            Some(VaCoeStatus::Confirmed)
        );
        assert_eq!(s.property.rural_eligible, Some(true));
        assert_eq!(
            s.property.project_approval_status,
            Some(ProjectApprovalStatus::NotRequired)
        );
        assert_eq!(s.property.adu_count, Some(1));
        assert_eq!(s.underwriting.path, Some(UnderwritingPath::Du));
        assert_eq!(
            s.underwriting.aus_recommendation,
            Some(AusRecommendation::ApproveEligible)
        );
        assert_eq!(
            s.transaction
                .temporary_buydown
                .as_ref()
                .and_then(|b| b.r#type.clone()),
            Some(TemporaryBuydownType::TwoOne)
        );
        assert_eq!(s.transaction.renovation_cost, Some(28000.0));
        assert_eq!(s.transaction.energy_improvement_cost, Some(6500.0));
        assert_eq!(
            s.transaction
                .financed_fees
                .as_ref()
                .and_then(|fees| fees.total),
            Some(6750.0)
        );
        assert_eq!(s.reference_data.county_loan_limit, Some(832750.0));
        assert_eq!(
            s.reference_data.source.as_deref(),
            Some("canonical-fixture-resolver")
        );
        assert_eq!(s.existing_loan.agency, Some(ExistingLoanAgency::Fnma));
        assert_eq!(s.existing_loan.months_seasoned, Some(18));
        assert_eq!(
            s.existing_loan
                .payment_history
                .as_ref()
                .and_then(|p| p.late_payments_12_months),
            Some(0)
        );
    }

    #[test]
    fn canonical_agency_fields_default_absent() {
        let s: LoanScenario = serde_json::from_str("{}").unwrap();
        assert_eq!(s.loan.hcltv, None);
        assert_eq!(s.borrower.minimum_decision_credit_score, None);
        assert_eq!(s.underwriting.path, None);
        assert_eq!(s.transaction.renovation_cost, None);
        assert_eq!(s.existing_loan.months_seasoned, None);
    }

    #[test]
    fn canonical_agency_fields_validate_types() {
        for raw in [
            r#"{"borrower":{"minimumDecisionCreditScore":"720"}}"#,
            r#"{"underwriting":{"identityOfInterest":"no"}}"#,
            r#"{"transaction":{"temporaryBuydown":{"termMonths":"24"}}}"#,
            r#"{"existingLoan":{"paymentHistory":{"current":"yes"}}}"#,
            r#"{"property":{"ruralEligible":"yes"}}"#,
            r#"{"loan":{"noteRate":"6.375"}}"#,
            r#"{"borrower":{"monthlyIncome":"8200"}}"#,
            r#"{"transaction":{"financedFees":{"total":"6750"}}}"#,
            r#"{"referenceData":{"countyLoanLimit":"832750"}}"#,
        ] {
            assert!(
                serde_json::from_str::<LoanScenario>(raw).is_err(),
                "wrong typed field must reject: {raw}"
            );
        }
    }

    #[test]
    fn future_canonical_enum_values_pass_through() {
        let s: LoanScenario = serde_json::from_str(
            r#"{
                "underwriting": {"path": "futureAUS", "ausRecommendation": "futureRecommendation"},
                "existingLoan": {"agency": "futureAgency"},
                "transaction": {"temporaryBuydown": {"type": "1.5-1"}}
            }"#,
        )
        .unwrap();
        assert_eq!(
            s.underwriting.path,
            Some(UnderwritingPath::Other("futureAUS".into()))
        );
        assert_eq!(
            s.underwriting.aus_recommendation,
            Some(AusRecommendation::Other("futureRecommendation".into()))
        );
        assert_eq!(
            s.existing_loan.agency,
            Some(ExistingLoanAgency::Other("futureAgency".into()))
        );
        assert_eq!(
            s.transaction
                .temporary_buydown
                .as_ref()
                .and_then(|b| b.r#type.clone()),
            Some(TemporaryBuydownType::Other("1.5-1".into()))
        );
    }
}
