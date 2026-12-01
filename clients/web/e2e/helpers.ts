import { expect, type Page } from "@playwright/test";

export async function runSandboxEligibility(page: Page) {
  const run = page.getByRole("button", { name: /run eligibility/i });
  const result = page.getByText(/Eligibility — revision/).first();
  try {
    await expect(async () => {
      if (!(await result.isVisible().catch(() => false))) {
        if (await run.isEnabled().catch(() => false)) await run.click();
      }
      await expect(result).toBeVisible({ timeout: 1_500 });
    }).toPass({ timeout: 30_000 });
  } catch (error) {
    const alert = await page
      .locator('[role="alert"]')
      .first()
      .textContent()
      .catch(() => null);
    throw new Error(
      `eligibility did not complete${alert?.trim() ? `: ${alert.trim()}` : ""}`,
      { cause: error },
    );
  }
}
