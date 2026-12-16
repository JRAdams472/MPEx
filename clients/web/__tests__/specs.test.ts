import {
  cellKey,
  matrixDraftToSpec,
  matrixOverlapWarnings,
  rateSheetDraftToSpec,
  specToMatrixDraft,
  specToRateSheetDraft,
  type AxisDraft,
} from "@/lib/specs";

const ax = (id: string, expr: string, label = ""): AxisDraft => ({
  uid: `u-${id}`,
  id,
  label,
  expr,
});

describe("matrix spec round-trip", () => {
  it("coerces cell text to scalars and drops blanks", () => {
    const spec = matrixDraftToSpec(
      [ax("r1", "borrower.creditScore >= 740")],
      [ax("c1", "loan.ltv <= 80"), ax("c2", "loan.ltv > 80")],
      { "r1:c1": "-0.25", "r1:c2": "  ", "r1:c3": "ignored" },
      "sum",
    );
    expect(spec.cells["r1:c1"]).toBe(-0.25);
    expect(spec.cells).not.toHaveProperty("r1:c2");
    // Unknown col ids pass through — the server validates them.
    expect(spec.cells["r1:c3"]).toBe("ignored");
    expect(spec.op).toBe("sum");
  });

  it("round-trips spec -> draft -> spec preserving scalars", () => {
    const spec = specToMatrixDraft({
      rows: [{ id: "r1", label: "Prime", expr: "borrower.creditScore >= 740" }],
      cols: [{ id: "c1", expr: "loan.ltv <= 80" }],
      cells: { "r1:c1": 0.5 },
      op: "max",
    });
    const out = matrixDraftToSpec(spec.rows, spec.cols, spec.cells, spec.op);
    expect(out.cells["r1:c1"]).toBe(0.5);
    expect(out.rows[0]).toEqual({ id: "r1", label: "Prime", expr: "borrower.creditScore >= 740" });
    expect(out.cols[0]).toEqual({ id: "c1", expr: "loan.ltv <= 80" });
    expect(out.op).toBe("max");
  });

  it("omits blank axis labels", () => {
    const spec = matrixDraftToSpec([ax("r1", "true")], [ax("c1", "true")], {}, "sum");
    expect(spec.rows[0]).toEqual({ id: "r1", expr: "true" });
  });

  it("keeps bare non-JSON text as a string scalar", () => {
    const spec = matrixDraftToSpec([ax("r1", "true")], [ax("c1", "true")], {
      "r1:c1": "discount",
    }, "sum");
    expect(spec.cells["r1:c1"]).toBe("discount");
  });
});

describe("matrix overlap warnings", () => {
  it("flags duplicate expressions on the same axis", () => {
    const warnings = matrixOverlapWarnings(
      [ax("r1", "loan.ltv <= 80"), ax("r2", "loan.ltv <= 80")],
      [ax("c1", "borrower.creditScore >= 700")],
    );
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toContain("rows r1, r2");
  });

  it("is quiet for distinct expressions", () => {
    expect(
      matrixOverlapWarnings(
        [ax("r1", "loan.ltv <= 80")],
        [ax("c1", "borrower.creditScore >= 700")],
      ),
    ).toEqual([]);
  });
});

describe("rate sheet draft -> spec", () => {
  it("collects per-field errors without emitting a spec", () => {
    const { spec, errors } = rateSheetDraftToSpec({
      rates: [{ uid: "a", text: "abc" }],
      lockTerms: [{ uid: "b", text: "30" }],
      prices: { "abc:30": "x" },
    });
    expect(spec).toBeUndefined();
    expect(errors.join(" ")).toContain("rate 1");
    expect(errors.join(" ")).toContain("price abc:30");
  });

  it("converts a valid draft", () => {
    const { spec, errors } = rateSheetDraftToSpec({
      rates: [{ uid: "a", text: "6.5" }],
      lockTerms: [
        { uid: "b", text: "30" },
        { uid: "c", text: "45" },
      ],
      prices: { "6.5:30": "99.875", "6.5:45": "99.75" },
    });
    expect(errors).toEqual([]);
    expect(spec).toEqual({
      rates: [6.5],
      lockTerms: [30, 45],
      prices: { "6.5:30": 99.875, "6.5:45": 99.75 },
    });
  });

  it("round-trips spec -> draft -> spec", () => {
    const draft = specToRateSheetDraft({
      rates: [6.25, 6.5],
      lockTerms: [30, 45],
      prices: { "6.25:30": 100.125 },
    });
    expect(draft.prices["6.25:30"]).toBe("100.125");
    const { spec } = rateSheetDraftToSpec(draft);
    expect(spec?.prices["6.25:30"]).toBe(100.125);
  });
});

describe("cellKey", () => {
  it("joins row and col ids", () => {
    expect(cellKey("r1", "c2")).toBe("r1:c2");
  });
});

describe("priority/exclusionGroup round-trip (MPE-342)", () => {
  it("carries non-default priority and group through draft ↔ spec", () => {
    const spec = matrixDraftToSpec([], [], {}, "sum", "50", "ficoLtv");
    expect(spec.priority).toBe(50);
    expect(spec.exclusionGroup).toBe("ficoLtv");
    const draft = specToMatrixDraft(spec as never);
    expect(draft.priority).toBe("50");
    expect(draft.exclusionGroup).toBe("ficoLtv");
  });

  it("omits default priority and blank group from the spec", () => {
    const spec = matrixDraftToSpec([], [], {}, "sum", "100", "");
    expect(spec.priority).toBeUndefined();
    expect(spec.exclusionGroup).toBeUndefined();
    // Round-trip of a spec that carries neither field yields the defaults.
    const draft = specToMatrixDraft({ rows: [], cols: [], cells: {} });
    expect(draft.priority).toBe("100");
    expect(draft.exclusionGroup).toBe("");
  });

  it("preserves cost-component, cap, and rounding metadata through editor round-trip", () => {
    const economics = {
      component: {
        type: "credit",
        unit: "fixedDollar",
        timing: "upfront",
        payer: "lender",
      },
      cap: { max: 500 },
      rounding: { increment: 25, mode: "nearest" },
      metadata: {
        source: { agency: "fnma", document: "LLPA Matrix", published: "2026-09-30" },
      },
    };
    const spec = matrixDraftToSpec([], [], {}, "sum", "100", "", economics);
    expect(spec.component).toEqual(economics.component);
    expect(spec.cap).toEqual(economics.cap);
    expect(spec.rounding).toEqual(economics.rounding);
    expect(spec.metadata).toEqual(economics.metadata);
    const draft = specToMatrixDraft(spec);
    const out = matrixDraftToSpec(
      draft.rows,
      draft.cols,
      draft.cells,
      draft.op,
      draft.priority,
      draft.exclusionGroup,
      draft.economics,
    );
    expect(out.component).toEqual(economics.component);
    expect(out.cap).toEqual(economics.cap);
    expect(out.rounding).toEqual(economics.rounding);
    expect(out.metadata).toEqual(economics.metadata);
  });
});

describe("program spec round-trip (MPE-348)", () => {
  it("round-trips the seeded HomeReady shape", async () => {
    const { programDraftToSpec, specToProgramDraft } = await import("@/lib/specs");
    const spec = {
      code: "homeReady",
      name: "Fannie Mae HomeReady",
      kind: "program" as const,
      appliesTo: { loanTypes: ["conventional"], amortization: ["fixed"], agencies: ["fnma"] },
      attachment: {
        mode: "both" as const,
        autoWhen: "borrower.amiRatio <= 80 and loan.purpose == 'purchase'",
      },
      variant: { attachment: "optional" as const, behavior: "producesVariants" as const },
      compatibility: { conflictsWith: ["homeStyleRenovation"] },
      eligibility: {
        suppressReasons: ["ltv.max"],
        relax: [{ reasonId: "ltv.max", when: "loan.ltv > 97", message: "ltv exceeds 97%" }],
        additionalRules: [{ when: "borrower.amiRatio > 80", reasonId: "ami.max", message: "AMI cap" }],
      },
      pricing: { suppressGroups: ["ficoLtv"], matrices: ["llpa.homeReady.cap"] },
    };
    const draft = specToProgramDraft(spec);
    expect(draft.suppressReasons).toBe("ltv.max");
    expect(draft.relax).toHaveLength(1);
    const { spec: out, errors } = programDraftToSpec(draft);
    expect(errors).toEqual([]);
    expect(out).toEqual(spec);
  });

  it("omits empty optional sections and manual-mode autoWhen", async () => {
    const { programDraftToSpec, specToProgramDraft, starterProgramSpec } = await import("@/lib/specs");
    const draft = specToProgramDraft(starterProgramSpec("testProgram"));
    draft.name = "Test Program";
    const { spec, errors } = programDraftToSpec(draft);
    expect(errors).toEqual([]);
    expect(spec).toEqual({
      code: "testProgram",
      name: "Test Program",
      kind: "program",
      attachment: { mode: "manual" },
    });
  });

  it("collects client-side validation errors", async () => {
    const { programDraftToSpec, specToProgramDraft, starterProgramSpec } = await import("@/lib/specs");
    const draft = specToProgramDraft(starterProgramSpec("bad"));
    draft.name = "";
    draft.attachmentMode = "auto";
    draft.suppressReasons = "Ltv.Max";
    draft.suppressGroups = "fico-ltv";
    draft.relax = [{ uid: "r", reasonId: "ltv.max", when: "loan.ltv > 97", message: "cap" }];
    const { spec, errors } = programDraftToSpec(draft);
    expect(spec).toBeUndefined();
    expect(errors.join("\n")).toContain("program name is required");
    expect(errors.join("\n")).toContain("autoWhen is required");
    expect(errors.join("\n")).toContain("lowercase dot-namespaced");
    expect(errors.join("\n")).toContain("camelCase alphanumeric");
    expect(errors.join("\n")).toContain("must also appear in suppressReasons");
  });

  it("round-trips investor execution scope and validates investor overlay shape", async () => {
    const { programDraftToSpec, specToProgramDraft } = await import("@/lib/specs");
    const spec = {
      code: "hvCoreAssumptions",
      name: "Harborview Core Jumbo Assumptions",
      kind: "investor" as const,
      appliesTo: {
        loanTypes: ["jumbo"],
        agencies: ["non-agency"],
        investors: ["harborview-financial"],
      },
      attachment: { mode: "auto" as const, autoWhen: "true" },
      variant: { attachment: "mandatory" as const, behavior: "alwaysApplied" as const },
      eligibility: {
        additionalRules: [
          {
            when: "borrower.creditScore < 700",
            reasonId: "investor.fico.min",
            message: "investor minimum",
          },
        ],
      },
    };
    const draft = specToProgramDraft(spec);
    expect(draft.investors).toEqual(["harborview-financial"]);
    const { spec: out, errors } = programDraftToSpec(draft);
    expect(errors).toEqual([]);
    expect(out).toEqual(spec);

    const invalid = { ...draft, investors: [], attachmentMode: "manual" as const };
    const result = programDraftToSpec(invalid);
    expect(result.spec).toBeUndefined();
    expect(result.errors.join("\n")).toContain("at least one appliesTo investor code");
    expect(result.errors.join("\n")).toContain("must use attachment mode auto");
  });

  it("validates mandatory and self-conflicting variant metadata", async () => {
    const { programDraftToSpec, specToProgramDraft, starterProgramSpec } = await import("@/lib/specs");
    const draft = specToProgramDraft(starterProgramSpec("bad"));
    draft.name = "Bad";
    draft.variantAttachment = "mandatory";
    draft.variantBehavior = "producesVariants";
    draft.conflictsWith = "otherProgram, bad";
    const { spec, errors } = programDraftToSpec(draft);
    expect(spec).toBeUndefined();
    expect(errors.join("\n")).toContain("mandatory variant programs must use attachment mode auto");
    expect(errors.join("\n")).toContain("cannot be variant-producing");
    expect(errors.join("\n")).toContain("may not contain the program itself");
  });
});
