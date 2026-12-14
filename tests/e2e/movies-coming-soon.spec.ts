import { test, expect, _electron as electron } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

const mainPath = path.resolve("out/main/index.js");

test("Phase A Coming Soon filter: URL state, back/forward, Load more dedup, and loaded-page empty state", async () => {
  const userDataDir = fs.mkdtempSync("/tmp/zenkai-phase-a-e2e-");
  const launchEnv: Record<string, string> = Object.fromEntries(
    Object.entries(process.env).filter(
      (entry): entry is [string, string] =>
        typeof entry[1] === "string" && entry[0] !== "ELECTRON_RUN_AS_NODE",
    ),
  );

  const app = await electron.launch({
    args: [mainPath, `--user-data-dir=${userDataDir}`],
    env: launchEnv,
  });

  try {
    const page = await app.firstWindow();
    await page.waitForSelector("#root", { timeout: 15000 });

    // Intercept TMDB browse/search API calls in the renderer to test multi-page deterministic edge cases
    await page.route("**/api/movies/**", async (route) => {
      const url = new URL(route.request().url());
      const pg = Number(url.searchParams.get("page") || "1");
      if (url.pathname.includes("/discover") || url.pathname.includes("/search")) {
        if (pg === 1) {
          await route.fulfill({
            status: 200,
            contentType: "application/json",
            body: JSON.stringify({
              page: 1,
              total_pages: 2,
              results: [
                { id: 101, title: "Released Yesterday", release_date: "2020-01-01", poster_path: "/a.jpg", vote_average: 7.5 },
                { id: 102, title: "Released Today", release_date: "2026-12-14", poster_path: "/b.jpg", vote_average: 8.0 },
              ],
            }),
          });
          return;
        }
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            page: 2,
            total_pages: 2,
            results: [
              // Duplicate id 101 from page 1 must be deduplicated; 201 is upcoming
              { id: 101, title: "Released Yesterday", release_date: "2020-01-01", poster_path: "/a.jpg", vote_average: 7.5 },
              { id: 201, title: "Future Release 2029", release_date: "2029-06-01", poster_path: "/c.jpg", vote_average: 8.5 },
            ],
          }),
        });
        return;
      }
      await route.continue();
    });

    // 1. Open URL directly with ?release=upcoming (page 1 has 0 upcoming, page 2 has 1)
    await page.evaluate(() => {
      window.location.hash = "#/movies/browse?release=upcoming";
    });
    await expect(page.getByText(/click Load more to check additional pages/i)).toBeVisible({ timeout: 10000 });

    // 2. Load more fetches page 2 and reveals Future Release 2029
    await page.getByRole("button", { name: "Load more" }).click();
    await expect(page.getByText("Future Release 2029")).toBeVisible({ timeout: 10000 });

    // 3. Switch to Released (verify 101 appears once, no duplicates, 201 hidden)
    await page.getByRole("tab", { name: "Released" }).click();
    await expect(page.getByText("Released Yesterday")).toHaveCount(1);
    await expect(page.getByText("Released Today")).toHaveCount(1);
    await expect(page.getByText("Future Release 2029")).toHaveCount(0);

    // 4. Browser back/forward preserves ?release=upcoming
    await page.goBack();
    await expect(page.getByRole("tab", { name: "Coming Soon" })).toHaveAttribute("aria-selected", "true");
    await page.goForward();
    await expect(page.getByRole("tab", { name: "Released" })).toHaveAttribute("aria-selected", "true");
  } finally {
    await app.close();
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
});
