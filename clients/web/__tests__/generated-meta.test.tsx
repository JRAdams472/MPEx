import "@testing-library/jest-dom";
import { render, screen } from "@testing-library/react";

import GeneratedMetaPanel from "@/components/GeneratedMetaPanel";

describe("GeneratedMetaPanel", () => {
  it("renders generation-time par, margin, par cell, and base-product source", () => {
    render(
      <GeneratedMetaPanel
        meta={{
          parRate: 6.875,
          margin: 1.25,
          source: "base:conv30",
          adjustment: 0.375,
          baselineLockTermDays: 30,
        }}
      />,
    );

    expect(screen.getByText("Generated ladder")).toBeInTheDocument();
    expect(screen.getByText("par 6.875%")).toBeInTheDocument();
    expect(screen.getByText("margin 1.250 pts")).toBeInTheDocument();
    expect(screen.getByText("par cell 98.750 @ 30d")).toBeInTheDocument();
    expect(screen.getByText("conv30 +0.375")).toBeInTheDocument();
    expect(screen.getByText(/98\.750 by design/)).toBeInTheDocument();
  });

  it("explains the manual-sheet case without provenance", () => {
    render(<GeneratedMetaPanel meta={null} />);
    expect(screen.getByText(/Manual sheet/)).toBeInTheDocument();
  });
});
