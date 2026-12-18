import "@testing-library/jest-dom";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import ProductsPage from "../app/products/page";
import type { Product } from "@/lib/api";

function product(overrides: Partial<Product>): Product {
  return {
    code: "FNMA30",
    name: "Fannie Mae 30-Year Fixed",
    loanType: "conventional",
    amortization: "fixed",
    termMonths: 360,
    agency: "fnma",
    description: "",
    active: true,
    mndLabel: "30 Yr. Fixed",
    baseProductCode: null,
    rateAdjustment: 0,
    margin: null,
    eligibilityBase: "eligibility.base.fnma.fixed",
    exactTermMonths: 360,
    armInitialFixedMonths: null,
    executionPaths: ["du", "manual"],
    productFamily: "conforming",
    investor: "fannie-mae",
    armIndex: null,
    armMargin: null,
    armCapFamily: null,
    interestOnly: "none",
    catalogLane: "live",
    ...overrides,
  };
}

function renderPage() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ProductsPage />
    </QueryClientProvider>,
  );
}

describe("ProductsPage catalog lanes", () => {
  it("distinguishes live catalog rows from regression fixtures", async () => {
    global.fetch = jest.fn(() =>
      Promise.resolve({
        ok: true,
        status: 200,
        json: async () => ({
          products: [
            product({ code: "FNMA30" }),
            product({
              code: "CONV30",
              name: "Legacy conventional fixture",
              agency: "non-agency",
              eligibilityBase: "eligibility.base.conventionalFixed",
              investor: null,
              catalogLane: "test",
            }),
          ],
        }),
      } as Response),
    ) as unknown as typeof fetch;

    renderPage();

    expect(await screen.findByText("Catalog lane")).toBeInTheDocument();
    expect(await screen.findByText("live")).toBeInTheDocument();
    expect(screen.getByText("test")).toBeInTheDocument();
    expect(screen.getByText("CONV30")).toBeInTheDocument();
  });

  it("renders lifecycle chips from the versioned catalog metadata", async () => {
    global.fetch = jest.fn(() =>
      Promise.resolve({
        ok: true,
        status: 200,
        json: async () => ({
          products: [
            product({ code: "FNMA30", status: "published", hasPublished: true }),
            product({ code: "EDITED30", status: "draft", hasPublished: true }),
            product({ code: "NEWDRAFT", status: "draft", hasPublished: false }),
          ],
        }),
      } as Response),
    ) as unknown as typeof fetch;

    renderPage();

    expect(await screen.findByText("Lifecycle")).toBeInTheDocument();
    // Row content is async — await a row anchor before asserting chip labels.
    expect(await screen.findByText("EDITED30")).toBeInTheDocument();
    expect(screen.getByText("published")).toBeInTheDocument();
    expect(screen.getByText("draft (edited)")).toBeInTheDocument();
    // The fresh draft renders the plain "draft" label.
    expect(screen.getByText("draft")).toBeInTheDocument();
  });
});
