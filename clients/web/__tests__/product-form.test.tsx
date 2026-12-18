import "@testing-library/jest-dom";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

jest.mock("next/navigation", () => ({
  useRouter: () => ({ push: jest.fn(), back: jest.fn() }),
}));

import ProductForm, { toPayload, validateForm } from "@/components/ProductForm";
import type { Product } from "@/lib/api";

function renderWithQuery(ui: React.ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

function apiResponse(body: unknown, status = 200) {
  return { ok: status < 400, status, json: async () => body } as Response;
}

/** Catalog/reference endpoints the form hydrates dropdowns from. */
function installFetch(postImpl?: (body: Record<string, unknown>) => Response) {
  const fetchMock = jest.fn((input: RequestInfo | URL, init?: RequestInit) => {
    const url =
      typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url === "/bff/api/investors") {
      return Promise.resolve(
        apiResponse({
          investors: [
            { code: "fannie-mae", name: "Fannie Mae", kind: "agency", owner: "platform", contentClass: "production", active: true, notes: "", metadata: {} },
          ],
        }),
      );
    }
    if (url.startsWith("/bff/api/decisions")) {
      return Promise.resolve(
        apiResponse({ decisions: [{ key: "eligibility.base.conventionalFixed", status: "draft" }] }),
      );
    }
    if (url.startsWith("/bff/api/rate-sheets")) {
      return Promise.resolve(apiResponse({ rateSheets: [{ key: "FNMA30", status: "draft" }] }));
    }
    if (url === "/bff/api/admin/products" && init?.method === "POST") {
      const body = JSON.parse(String(init.body)) as Record<string, unknown>;
      return Promise.resolve(
        postImpl
          ? postImpl(body)
          : apiResponse({ product: { code: body.code } }, 201),
      );
    }
    return Promise.reject(new Error(`unexpected fetch ${url} ${init?.method ?? "GET"}`));
  });
  global.fetch = fetchMock as unknown as typeof fetch;
  return fetchMock;
}

function fillCreateForm() {
  fireEvent.change(screen.getByLabelText("Code"), { target: { value: "TESTPROD" } });
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Test product" } });
  fireEvent.change(screen.getByLabelText("Product family"), { target: { value: "conforming" } });
}

describe("validateForm", () => {
  const base = {
    code: "TESTPROD",
    name: "Test",
    description: "",
    loanType: "conventional",
    amortization: "fixed",
    termMonths: "360",
    exactTermMonths: "",
    armInitialFixedMonths: "",
    interestOnly: "none",
    agency: "non-agency",
    investor: "",
    executionPaths: "manual",
    productFamily: "conforming",
    eligibilityBase: "",
    rateSheetKey: "",
    catalogLane: "test",
    active: true,
    prevalidation: "",
    armIndex: "",
    armMargin: "",
    armCapFamily: "",
  };

  it("accepts a minimal valid fixed product", () => {
    expect(validateForm(base)).toEqual({});
  });

  it("requires the ARM fixed period for ARM amortization", () => {
    const errors = validateForm({ ...base, amortization: "arm" });
    expect(errors.armInitialFixedMonths).toMatch(/required/i);
    expect(validateForm({ ...base, amortization: "arm", armInitialFixedMonths: "60" })).toEqual({});
  });

  it("rejects duplicate and non-slug execution paths", () => {
    expect(validateForm({ ...base, executionPaths: "du, du" }).executionPaths).toMatch(/duplicate/i);
    expect(validateForm({ ...base, executionPaths: "DU" }).executionPaths).toMatch(/slug/i);
  });

  it("rejects malformed prevalidation JSON", () => {
    expect(validateForm({ ...base, prevalidation: "{not json" }).prevalidation).toMatch(/invalid json/i);
    expect(validateForm({ ...base, prevalidation: "[1]" }).prevalidation).toMatch(/object/i);
    expect(validateForm({ ...base, prevalidation: '{"version":1}' })).toEqual({});
  });

  it("bounds term inputs", () => {
    expect(validateForm({ ...base, termMonths: "0" }).termMonths).toBeTruthy();
    expect(validateForm({ ...base, termMonths: "360.5" }).termMonths).toBeTruthy();
    expect(validateForm({ ...base, exactTermMonths: "abc" }).exactTermMonths).toBeTruthy();
  });
});

describe("toPayload", () => {
  it("maps blank optional inputs to null and parses path lists", () => {
    const payload = toPayload({
      ...{
        code: "X", name: "n", description: "", loanType: "conventional", amortization: "fixed",
        termMonths: "360", exactTermMonths: "", armInitialFixedMonths: "", interestOnly: "none",
        agency: "non-agency", investor: "", executionPaths: "du, manual ", productFamily: "conforming",
        eligibilityBase: "", rateSheetKey: "", catalogLane: "test", active: true,
        prevalidation: "", armIndex: "", armMargin: "", armCapFamily: "",
      },
    });
    expect(payload.executionPaths).toEqual(["du", "manual"]);
    expect(payload.investor).toBeNull();
    expect(payload.exactTermMonths).toBeNull();
    expect(payload.prevalidation).toBeNull();
    expect(payload.termMonths).toBe(360);
  });
});

describe("ProductForm", () => {
  const product: Product = {
    code: "FIXTURE30",
    name: "Fixture product",
    loanType: "conventional",
    amortization: "fixed",
    termMonths: 360,
    agency: "non-agency",
    description: "",
    active: true,
    mndLabel: null,
    baseProductCode: null,
    rateAdjustment: 0,
    margin: null,
    eligibilityBase: "eligibility.base.conventionalFixed",
    exactTermMonths: 360,
    armInitialFixedMonths: null,
    executionPaths: ["manual"],
    productFamily: "non-agency",
    investor: null,
    armIndex: null,
    armMargin: null,
    armCapFamily: null,
    interestOnly: "none",
    catalogLane: "test",
    prevalidation: null,
    rateSheetKey: null,
  };

  beforeEach(() => {
    installFetch();
  });

  it("does not light up validation errors on first paint", () => {
    renderWithQuery(<ProductForm mode="create" />);
    expect(screen.queryByText(/name is required/i)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /create product/i })).toBeDisabled();
  });

  it("submits a valid create payload", async () => {
    const fetchMock = installFetch();
    renderWithQuery(<ProductForm mode="create" />);
    fillCreateForm();

    const button = screen.getByRole("button", { name: /create product/i });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);

    await waitFor(() => {
      const posts = fetchMock.mock.calls.filter(
        ([url, init]) =>
          typeof url === "string" && url === "/bff/api/admin/products" && init?.method === "POST",
      );
      expect(posts.length).toBe(1);
      const body = JSON.parse(String(posts[0][1]?.body)) as Record<string, unknown>;
      expect(body.code).toBe("TESTPROD");
      expect(body.executionPaths).toEqual(["manual"]);
      expect(body.catalogLane).toBe("live");
    });
  });

  it("renders server field errors on the offending inputs", async () => {
    installFetch(() =>
      apiResponse(
        { error: "validation failed", fields: { productFamily: "unknown family \"nope\"" } },
        400,
      ),
    );
    renderWithQuery(<ProductForm mode="create" />);
    fillCreateForm();

    const button = screen.getByRole("button", { name: /create product/i });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);

    expect(await screen.findByText(/unknown family/)).toBeInTheDocument();
    expect(await screen.findByText(/fix the highlighted fields/i)).toBeInTheDocument();
  });

  it("prefills edit mode from the product and hides the code input", () => {
    renderWithQuery(<ProductForm mode="edit" initial={product} />);
    expect(screen.queryByLabelText("Code")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Name")).toHaveValue("Fixture product");
    expect(screen.getByLabelText("Product family")).toHaveValue("non-agency");
    expect(screen.getByLabelText("Execution paths")).toHaveValue("manual");
    expect(screen.getByRole("button", { name: /save changes/i })).toBeEnabled();
  });
});
