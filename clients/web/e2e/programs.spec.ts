import { test, expect } from "@playwright/test";

test("programs list → editor loads the seeded overlay spec", async ({ page }) => {
  await page.goto("/programs");
  await expect(page.getByRole("heading", { name: "Programs" })).toBeVisible();
  await page.getByRole("link", { name: "homeReady", exact: true }).click();

  await expect(page.getByRole("heading", { name: "homeReady" })).toBeVisible();
  await expect(page.getByLabel("Program name")).toHaveValue("Fannie Mae HomeReady", {
    timeout: 30_000,
  });
  await expect(page.getByLabel("autoWhen expression")).toHaveValue(
    "borrower.amiRatio <= 80 and (loan.purpose == 'purchase' or loan.purpose == 'rateTermRefi')",
  );
  await expect(page.getByLabel("Suppress reason ids")).toHaveValue("ltv97.firsttime");
  await expect(page.getByLabel("Suppress exclusion groups")).toHaveValue(
    "ficoLtv, fnmaLlpa, fnmaManufacturedHome",
  );
  await expect(page.getByLabel("Overlay-scoped matrices")).toHaveValue(
    "llpa.fnma.credit.homeReadyHousingCounseling, llpa.fnma.credit.homeReadyVeryLowIncome",
  );
  await expect(page.getByLabel("fnma")).toBeChecked();
  await expect(page.getByLabel("fhlmc")).not.toBeChecked();

  await page.getByLabel("Program name").fill("Fannie Mae HomeReady — edited");
  await expect(page.getByRole("button", { name: "Save draft" })).toBeEnabled();
});

test("program create → edit → publish → sandbox manual attachment preview", async ({
  page,
}) => {
  const code = "e2eManual";
  await page.goto("/programs");
  await page.getByRole("button", { name: "New program" }).click();
  await page.getByLabel("Program key").fill(code);
  await page.getByRole("button", { name: "Create program" }).click();

  await expect(page).toHaveURL(new RegExp(`/programs/${code}$`));
  await expect(page.getByLabel("Program name")).toHaveValue(code, { timeout: 30_000 });
  await page.getByLabel("Program name").fill("E2E Manual Overlay");
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect(page.getByRole("button", { name: "Save draft" })).toBeDisabled({
    timeout: 30_000,
  });

  await page.getByRole("banner").getByRole("button", { name: "Publish" }).click();
  await page.getByLabel("Publication label").fill(`e2e-program-${Date.now()}`);
  await page.getByRole("dialog").getByRole("button", { name: "Publish" }).click();
  await expect(page.getByText(/Published|No draft changes/).first()).toBeVisible({
    timeout: 30_000,
  });
  await page.keyboard.press("Escape");

  await page.goto("/sandbox");
  await page.getByLabel("Programs (comma-sep)").fill(code);
  await page.getByRole("button", { name: /run eligibility/i }).click();
  await expect(page.getByText("Program attachment preview")).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.getByText(new RegExp(`${code} · manual`)).first()).toBeVisible();
  await expect(
    page.getByText("E2E Manual Overlay would attach to this loan — requested in scenario.programs"),
  ).toBeVisible();
});

test("sandbox preview explains seeded auto-attachment", async ({ page }) => {
  await page.goto("/sandbox");
  await page.getByLabel("AMI ratio (%)").fill("75");
  await page.getByRole("button", { name: /run eligibility/i }).click();

  await expect(page.getByText("Program attachment preview")).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.getByText(/homeReady · auto/).first()).toBeVisible();
  await expect(
    page.getByText(/Fannie Mae HomeReady would attach.*borrower\.amiRatio <= 80/),
  ).toBeVisible();
});
