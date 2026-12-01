import { test, expect } from "@playwright/test";

import { runSandboxEligibility } from "./helpers";

// Matrix editor priority/exclusion-group fields (MPE-342). The CI seed tags
// llpa.fico-ltv with priority 50 + exclusionGroup ficoLtv, so the editor
// should load those values back from the spec.
test("matrix editor loads and edits priority/exclusion group", async ({
  page,
}) => {
  await page.goto("/matrices/llpa.fico-ltv");

  const priority = page.getByLabel(/priority/i);
  const group = page.getByLabel(/exclusion group/i);
  await expect(priority).toHaveValue("50", { timeout: 30_000 });
  await expect(group).toHaveValue("ficoLtv");

  // Fields are editable and mark the form dirty (save button enables).
  await priority.fill("75");
  await expect(priority).toHaveValue("75");
  await expect(page.getByRole("button", { name: /save/i })).toBeEnabled();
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
