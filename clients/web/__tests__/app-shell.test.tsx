import "@testing-library/jest-dom";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import AppShell from "../components/AppShell";

jest.mock("next/navigation", () => ({
  usePathname: () => "/products",
}));

jest.mock("../lib/me", () => ({
  useMe: () => ({
    me: { sub: "user", email: "user@example.com", roles: ["admin"] },
    canEdit: true,
    canPublish: true,
    isAdmin: true,
    canAudit: true,
  }),
}));

describe("AppShell", () => {
  it("groups navigation by operator workflow", () => {
    const client = new QueryClient();
    render(
      <QueryClientProvider client={client}>
        <AppShell>{null}</AppShell>
      </QueryClientProvider>,
    );

    for (const section of ["Operate", "Rule assets", "Release", "Admin"]) {
      expect(screen.getByText(section)).toBeInTheDocument();
    }
    for (const item of ["Products", "Rate sheets", "Sandbox", "Decisions", "Publications"]) {
      expect(screen.getByRole("link", { name: item })).toBeInTheDocument();
    }
    expect(screen.getByText("Artifact lane")).toBeInTheDocument();
    expect(screen.getByText("Drafts and working copies")).toBeInTheDocument();
  });
});
