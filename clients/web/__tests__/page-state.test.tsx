import "@testing-library/jest-dom";
import { render, screen } from "@testing-library/react";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";

import EmptyState from "../components/EmptyState";
import PageHeader from "../components/PageHeader";
import { TableEmptyRow, TableLoadingRows } from "../components/TableState";

describe("page state primitives", () => {
  it("renders a page header with guidance and actions", () => {
    render(
      <PageHeader
        title="Rate sheets"
        description="Maintain product pricing."
        actions={<button type="button">New rate sheet</button>}
      />,
    );

    expect(screen.getByRole("heading", { name: "Rate sheets" })).toBeInTheDocument();
    expect(screen.getByText("Maintain product pricing.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New rate sheet" })).toBeInTheDocument();
  });

  it("renders an empty state with the next action", () => {
    render(
      <EmptyState
        title="No rate sheets yet"
        description="Create one when you are ready."
        action={<button type="button">Create draft</button>}
      />,
    );

    expect(screen.getByText("No rate sheets yet")).toBeInTheDocument();
    expect(screen.getByText("Create one when you are ready.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Create draft" })).toBeInTheDocument();
  });

  it("renders table loading rows and a table empty state", () => {
    const { container } = render(
      <Table>
        <TableBody>
          <TableLoadingRows columns={3} rows={2} />
          <TableEmptyRow columns={3} title="Nothing here" description="Create the first item." />
        </TableBody>
      </Table>,
    );

    expect(container.querySelectorAll("tr")).toHaveLength(3);
    expect(screen.getByText("Nothing here")).toBeInTheDocument();
    expect(screen.getByText("Create the first item.")).toBeInTheDocument();
  });
});
