import "@testing-library/jest-dom";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

jest.mock("@/lib/me", () => ({ useMe: jest.fn() }));

import SettingsPage from "../app/settings/page";
import { parseMarginInput } from "@/lib/margin";
import { useMe } from "@/lib/me";

const useMeMock = jest.mocked(useMe);

function renderWithQuery(ui: React.ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

function apiResponse(body: unknown, status = 200) {
  return {
    ok: status < 400,
    status,
    json: async () => body,
  } as Response;
}

function installFetch() {
  const fetchMock = jest.fn((input: RequestInfo | URL, init?: RequestInit) => {
    const url =
      typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url === "/bff/api/admin/pricing-settings" && !init) {
      return Promise.resolve(apiResponse({ lenderMargin: 1 }));
    }
    if (url === "/bff/api/admin/pricing-settings" && init?.method === "PUT") {
      const body = JSON.parse(String(init.body)) as { lenderMargin: number };
      return Promise.resolve(apiResponse({ lenderMargin: body.lenderMargin }));
    }
    return Promise.reject(new Error(`unexpected fetch ${url}`));
  });
  global.fetch = fetchMock as unknown as typeof fetch;
  return fetchMock;
}

describe("parseMarginInput", () => {
  it("parses finite margins and rejects out-of-range or non-numeric input", () => {
    expect(parseMarginInput("1.250")).toEqual({ ok: true, margin: 1.25 });
    expect(parseMarginInput("abc").ok).toBe(false);
    expect(parseMarginInput("5.5").ok).toBe(false);
    expect(parseMarginInput("", { allowBlank: true })).toEqual({ ok: true, margin: null });
  });
});

describe("SettingsPage margin editing", () => {
  beforeEach(() => {
    useMeMock.mockReturnValue({
      isAdmin: true,
      canEdit: true,
      canPublish: true,
      canAudit: true,
    } as ReturnType<typeof useMe>);
    installFetch();
  });

  it("loads and saves the global lender margin", async () => {
    const fetchMock = global.fetch as unknown as jest.Mock;
    renderWithQuery(<SettingsPage />);

    const input = await screen.findByLabelText("Global margin");
    expect(input).toHaveValue("1.000");

    fireEvent.change(input, { target: { value: "1.250" } });
    fireEvent.click(screen.getByRole("button", { name: /save settings/i }));

    expect(await screen.findByText(/Global margin saved at 1\.250/)).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledWith(
      "/bff/api/admin/pricing-settings",
      expect.objectContaining({
        method: "PUT",
        body: JSON.stringify({ lenderMargin: 1.25 }),
      }),
    );
  });

  it("blocks invalid margins client-side", async () => {
    renderWithQuery(<SettingsPage />);
    const input = await screen.findByLabelText("Global margin");

    fireEvent.change(input, { target: { value: "5.5" } });

    expect(screen.getByText(/finite margin within ±5 points/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /save settings/i })).toBeDisabled();
  });

  it("requires the admin role", async () => {
    useMeMock.mockReturnValue({
      isAdmin: false,
      canEdit: false,
      canPublish: false,
      canAudit: false,
    } as ReturnType<typeof useMe>);
    renderWithQuery(<SettingsPage />);
    expect(await screen.findByText(/require the admin role/)).toBeInTheDocument();
  });
});
