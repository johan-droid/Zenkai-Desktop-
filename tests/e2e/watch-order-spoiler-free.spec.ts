import { test, expect, _electron as electron } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

const mainPath = path.resolve("out/main/index.js");

test("Phase B: Watch Order modes and persistent Spoiler-Free Mode on WatchPage", async () => {
  const userDataDir = fs.mkdtempSync("/tmp/zenkai-phase-b-e2e-");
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
    await page.getByRole("button", { name: /got it|close/i }).first().click({ timeout: 2000 }).catch(() => {});

    // Mock AniList GraphQL so WatchPage renders deterministic episodes & relations
    await page.route("https://graphql.anilist.co/**", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          data: {
            Media: {
              id: 21,
              title: { english: "Test Series S1", romaji: "Test Series S1", native: null },
              coverImage: { extraLarge: "https://s4.anilist.co/file/anilistcdn/media/anime/cover/large/bx21-YCDoj1EkAxFn.jpg", large: null, color: null },
              bannerImage: null,
              format: "TV",
              status: "FINISHED",
              episodes: 3,
              duration: 24,
              season: "FALL",
              seasonYear: 2015,
              averageScore: 85,
              popularity: 1000,
              genres: ["Action"],
              description: "Test description.",
              nextAiringEpisode: null,
              streamingEpisodes: [
                { title: "Episode 1 - Beginning", thumbnail: null, url: "" },
                { title: "Episode 2 - Huge Spoiler Twist", thumbnail: null, url: "" },
                { title: "Episode 3 - Final Reveal", thumbnail: null, url: "" },
              ],
              relations: {
                edges: [
                  {
                    relationType: "PREQUEL",
                    node: { id: 20, type: "ANIME", format: "MOVIE", seasonYear: 2022, title: { english: "Prequel Movie", romaji: "Prequel Movie" }, coverImage: { large: null } },
                  },
                  {
                    relationType: "SEQUEL",
                    node: { id: 22, type: "ANIME", format: "TV", seasonYear: 2017, title: { english: "Test Series S2", romaji: "Test Series S2" }, coverImage: { large: null } },
                  },
                ],
              },
              recommendations: { nodes: [] },
            },
          },
        }),
      });
    });

    await page.evaluate(() => {
      window.location.hash = "#/watch/21?ep=1";
    });

    // 1. Verify Watch Order section & mode switching
    await expect(page.getByRole("heading", { name: "Watch Order" })).toBeVisible({ timeout: 10000 });
    await page.getByRole("button", { name: "release", exact: true }).click();
    await expect(page.getByRole("button", { name: "release", exact: true })).toHaveAttribute("aria-pressed", "true");
    await page.getByRole("button", { name: "chronological", exact: true }).click();
    await expect(page.getByRole("button", { name: "chronological", exact: true })).toHaveAttribute("aria-pressed", "true");

    // 2. Verify unwatched episode title visible before enabling Spoiler-Free
    await expect(page.getByText(/Huge Spoiler Twist/)).toBeVisible();

    // 3. Enable Spoiler-Free Mode and verify masking + persistence in Electron settings
    const toggle = page.getByRole("button", { name: /Spoiler-Free/i }).first();
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByText(/Huge Spoiler Twist/)).toHaveCount(0);
    await expect(page.getByText(/Episode 2 · Title hidden/)).toBeVisible();

    const persisted = await page.evaluate(async () => {
      const api = (window as unknown as { zenkai?: { settings?: { get: () => Promise<{ spoilerFree?: boolean }> } } }).zenkai;
      return (await api?.settings?.get())?.spoilerFree;
    });
    expect(persisted).toBe(true);

    // 4. Verify Watch Order switch did not alter current episode URL (?ep=1)
    expect(await page.evaluate(() => window.location.hash)).toContain("ep=1");

    // 5. Close app and relaunch with SAME userDataDir to prove settings.json restart persistence (enabled)
    await app.close();
    const app2 = await electron.launch({
      args: [mainPath, `--user-data-dir=${userDataDir}`],
      env: launchEnv,
    });
    try {
      const page2 = await app2.firstWindow();
      await page2.waitForSelector("#root", { timeout: 15000 });
      await page2.getByRole("button", { name: /got it|close/i }).first().click({ timeout: 2000 }).catch(() => {});
      await page2.route("https://graphql.anilist.co/**", async (route) => {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            data: {
              Media: {
                id: 21,
                title: { english: "Test Series S1", romaji: "Test Series S1", native: null },
                coverImage: { extraLarge: "https://s4.anilist.co/file/anilistcdn/media/anime/cover/large/bx21-YCDoj1EkAxFn.jpg", large: null, color: null },
                bannerImage: null,
                format: "TV",
                status: "FINISHED",
                episodes: 3,
                duration: 24,
                season: "FALL",
                seasonYear: 2015,
                averageScore: 85,
                popularity: 1000,
                genres: ["Action"],
                description: "Test description.",
                nextAiringEpisode: null,
                streamingEpisodes: [
                  { title: "Episode 1 - Beginning", thumbnail: null, url: "" },
                  { title: "Episode 2 - Huge Spoiler Twist", thumbnail: null, url: "" },
                  { title: "Episode 3 - Final Reveal", thumbnail: null, url: "" },
                ],
                relations: { edges: [] },
                recommendations: { nodes: [] },
              },
            },
          }),
        });
      });
      await page2.evaluate(() => {
        window.location.hash = "#/watch/21?ep=1";
      });
      const toggle2 = page2.getByRole("button", { name: /Spoiler-Free/i }).first();
      await expect(toggle2).toHaveAttribute("aria-pressed", "true", { timeout: 10000 });
      await expect(page2.getByText(/Episode 2 · Title hidden/)).toBeVisible();

      // Disable via keyboard Space and verify persistence across second restart
      await toggle2.focus();
      await page2.keyboard.press("Space");
      await expect(toggle2).toHaveAttribute("aria-pressed", "false");
      await expect(page2.getByText(/Huge Spoiler Twist/)).toBeVisible();
    } finally {
      await app2.close();
    }

    const app3 = await electron.launch({
      args: [mainPath, `--user-data-dir=${userDataDir}`],
      env: launchEnv,
    });
    try {
      const page3 = await app3.firstWindow();
      await page3.waitForSelector("#root", { timeout: 15000 });
      const persistedAfterDisable = await page3.evaluate(async () => {
        const api = (window as unknown as { zenkai?: { settings?: { get: () => Promise<{ spoilerFree?: boolean }> } } }).zenkai;
        return (await api?.settings?.get())?.spoilerFree;
      });
      expect(persistedAfterDisable).toBe(false);
    } finally {
      await app3.close();
    }
  } finally {
    await app.close().catch(() => {});
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
});
