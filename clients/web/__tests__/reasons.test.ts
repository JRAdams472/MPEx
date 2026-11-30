import { reasonId, reasonText } from "@/lib/api";

// Structured reason contract (MPE-341): rendering helpers tolerate both the
// current {id, message, source} shape and pre-migration bare strings still
// present in historic publications.
describe("reason rendering helpers", () => {
  it("renders structured reasons by message", () => {
    const r = { id: "ltv.max", message: "ltv exceeds 97%", source: "product" };
    expect(reasonText(r)).toBe("ltv exceeds 97%");
    expect(reasonId(r)).toBe("ltv.max");
  });

  it("falls back to the raw string for legacy reasons", () => {
    expect(reasonText("ltv exceeds 97%")).toBe("ltv exceeds 97%");
    expect(reasonId("ltv exceeds 97%")).toBeNull();
  });

  it("stringifies malformed values", () => {
    expect(reasonText(42)).toBe("42");
    expect(reasonId(42)).toBeNull();
  });
});
