import { test, expect } from "@playwright/test";

import { runSandboxEligibility } from "./helpers";

// Matrix editor priority/exclusion-group fields (MPE-342). The CI seed tags
// llpa.fico-ltv with priority 50 + exclusionGroup ficoLtv, so the editor
// should load those values back from the spec.
test("matrix editor loads and edits priority/exclusion group", async ({
  page,
}) => {
  await page.goto("/matrices/llpa.fico-ltv");

  await expect(page.getByRole("tab", { name: "Values" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  const priority = page.getByLabel(/priority/i);
  const group = page.getByLabel(/exclusion group/i);
  await expect(priority).toHaveValue("50", { timeout: 30_000 });
  await expect(group).toHaveValue("ficoLtv");

  // Fields are editable and mark the form dirty (save button enables).
  await priority.fill("75");
  await expect(priority).toHaveValue("75");
  await expect(page.getByRole("button", { name: /save/i })).toBeEnabled();
});

// Matrix editor tabs separate value entry/simulation from axis-rule editing (MPE-393).
test("matrix editor switches between Values and Rules tabs without losing edits", async ({
  page,
}) => {
  await page.goto("/matrices/llpa.fico-ltv");

  const valuesTab = page.getByRole("tab", { name: "Values" });
  const rulesTab = page.getByRole("tab", { name: "Rules" });
  const saveButton = page.getByRole("button", { name: /save/i });

  await expect(valuesTab).toHaveAttribute("aria-selected", "true", {
    timeout: 30_000,
  });
  await expect(page.getByRole("tabpanel", { name: "Values" })).toBeVisible();
  await expect(page.getByText("Cell values")).toBeVisible();
  await expect(page.getByText("Simulate")).toBeVisible();
  await expect(page.getByText("Row rules")).toHaveCount(0);

  await rulesTab.click();
  await expect(rulesTab).toHaveAttribute("aria-selected", "true");
  const rulesPanel = page.getByRole("tabpanel", { name: "Rules" });
  await expect(rulesPanel).toBeVisible();
  await expect(rulesPanel.getByText("Row rules")).toBeVisible();
  await expect(rulesPanel.getByText("Column rules")).toBeVisible();
  await expect(page.getByText("Cell values")).toHaveCount(0);

  const inputCount = await rulesPanel.locator("input").count();
  await rulesPanel.getByRole("button", { name: /add row/i }).click();
  await expect(rulesPanel.locator("input")).toHaveCount(inputCount + 3);
  await expect(saveButton).toBeEnabled();

  await valuesTab.click();
  await expect(valuesTab).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("Cell values")).toBeVisible();

  await rulesTab.click();
  await expect(rulesPanel.locator("input")).toHaveCount(inputCount + 3);
  await expect(saveButton).toBeEnabled();
});

// Sandbox waterfall surfaces per-matrix provenance statuses (MPE-342).
test("sandbox waterfall shows matrix status chips", async ({ page }) => {
  await page.goto("/sandbox");
  await runSandboxEligibility(page);
  const priceBtn = page.getByRole("button", { name: /price \d+ product/i });
  await expect(priceBtn).toBeVisible({ timeout: 30_000 });
  await priceBtn.click();
  await expect(page.getByText(/Final price/).first()).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.getByText("applied").first()).toBeVisible();
});
