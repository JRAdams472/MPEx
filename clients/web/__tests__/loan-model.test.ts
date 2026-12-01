import type { LoanScenario } from "@/lib/loan-model";
import { LOAN_FIELD_SCHEMA } from "@/lib/loan-fields";

const canonical: LoanScenario = {
  loan: {
    totalDti: 36,
    hcltv: 85,
    tltv: 85,
    residualIncome: 2450,
  },
  borrower: {
    minimumDecisionCreditScore: 720,
    creditScoreSource: "triMerge",
    householdIncome: 118000,
    va: { coeStatus: "confirmed", fundingFeeExempt: false },
  },
  underwriting: { path: "du", ausRecommendation: "approveEligible" },
  transaction: {
    temporaryBuydown: { type: "2-1", termMonths: 24 },
    renovationCost: 28000,
    energyImprovementCost: 6500,
  },
  existingLoan: {
    agency: "fnma",
    monthsSeasoned: 18,
    paymentHistory: { current: true, latePayments12Months: 0 },
  },
  property: {
    ruralEligible: true,
    manufacturedHomeClass: "multiWide",
    aduCount: 1,
  },
};

describe("canonical loan model typing and field catalog", () => {
  it("accepts the canonical agency facts", () => {
    expect(canonical.borrower?.minimumDecisionCreditScore).toBe(720);
    expect(canonical.underwriting?.path).toBe("du");
    expect(canonical.existingLoan?.monthsSeasoned).toBe(18);
  });

  it("exposes the canonical facts to guided rule authoring", () => {
    const fields = new Set(LOAN_FIELD_SCHEMA.map((f) => f.field));
    for (const field of [
      "borrower.minimumDecisionCreditScore",
      "underwriting.path",
      "loan.totalDti",
      "loan.residualIncome",
      "transaction.temporaryBuydown.type",
      "existingLoan.monthsSeasoned",
      "borrower.va.coeStatus",
      "property.ruralEligible",
    ]) {
      expect(fields).toContain(field);
    }
  });
});
