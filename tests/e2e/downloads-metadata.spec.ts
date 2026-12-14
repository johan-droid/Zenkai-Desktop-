import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { _electron as electron, expect, test } from "@playwright/test";

const MAIN_ENTRY = path.resolve(__dirname, "../../out/main/index.js");

test("Phase C: offline download metadata rendering, fallbacks, security, and restart persistence", async () => {
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), "zenkai-e2e-dl-meta-"));
  const downloadsJson = path.join(userDataDir, "downloads.json");
  const svgDataUri =
    "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='120' height='68'><rect width='120' height='68' fill='%2322c55e'/></svg>";

  // Seed downloads.json with:
  // 1) rich metadata record (using https URL)
  // 2) legacy record (no optional metadata)
  // 3) tampered unsafe thumbnail URL (javascript:)
  fs.writeFileSync(
    downloadsJson,
    JSON.stringify([
      {
        id: "dl-rich",
        name: "Frieren_E05.mp4",
        status: "done",
        bytes: 2048,
        total: 2048,
        anilistId: 154587,
        episode: 5,
        audio: "sub",
        server: "megaplay",
        path: path.join(userDataDir, "Frieren_E05.mp4"),
        title: "Frieren: Beyond Journey's End",
        format: "TV",
        thumbnail: "https://cdn.example.invalid/poster.jpg",
        mediaType: "tv",
        season: 2,
        overview: "Offline episode overview text.",
        provider: "megaplay",
        mediaId: "154587",
      },
      {
        id: "dl-legacy",
        name: "Legacy_Episode_01.mp4",
        status: "done",
        bytes: 1024,
        total: 1024,
        path: path.join(userDataDir, "Legacy_Episode_01.mp4"),
      },
      {
        id: "dl-unsafe",
        name: "Unsafe_Thumb.mp4",
        status: "done",
        bytes: 512,
        total: 512,
        thumbnail: "javascript:alert(1)",
        path: path.join(userDataDir, "Unsafe_Thumb.mp4"),
      },
      {
        id: "dl-offline-img",
        name: "Offline_Thumb.mp4",
        status: "done",
        bytes: 768,
        total: 768,
        episode: 3,
        title: "Offline Metadata Still Works",
        thumbnail: "https://cdn.example.invalid/offline.jpg",
        path: path.join(userDataDir, "Offline_Thumb.mp4"),
      },
    ]),
  );

  // Launch 1: verify offline rendering, fallbacks, and unsafe thumbnail stripping
  const app1 = await electron.launch({
    args: [MAIN_ENTRY, `--user-data-dir=${userDataDir}`],
  });
  try {
    const page = await app1.firstWindow();
    await page.waitForLoadState("domcontentloaded");
    // Serve a valid local image for the https thumbnail without external network
    await page.route("https://cdn.example.invalid/poster.jpg", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "image/svg+xml",
        body: decodeURIComponent(svgDataUri.replace("data:image/svg+xml;utf8,", "")),
      });
    });
    await page.route("https://cdn.example.invalid/offline.jpg", async (route) => {
      await route.abort("failed");
    });

    await page.evaluate(() => {
      window.location.hash = "#/downloads";
    });

    await expect(page.getByText("Frieren: Beyond Journey's End")).toBeVisible();
    await expect(page.getByText("S2 · E5")).toBeVisible();
    await expect(page.getByText("Offline episode overview text.")).toBeVisible();
    await expect(page.getByAltText("Frieren: Beyond Journey's End")).toBeVisible();

    // Legacy fallback: name + fallback icon
    await expect(page.getByRole("heading", { name: "Legacy_Episode_01.mp4" })).toBeVisible();
    await expect(page.getByTestId("dl-fallback-icon-dl-legacy")).toBeVisible();

    // Unsafe thumbnail stripped -> fallback icon
    await expect(page.getByRole("heading", { name: "Unsafe_Thumb.mp4" })).toBeVisible();
    await expect(page.getByTestId("dl-fallback-icon-dl-unsafe")).toBeVisible();

    // Failed https thumbnail offline -> falls back to icon while metadata remains visible
    await expect(page.getByRole("heading", { name: "Offline Metadata Still Works" })).toBeVisible();
    await expect(page.getByText("Ep 3")).toBeVisible();
    await expect(page.getByTestId("dl-fallback-icon-dl-offline-img")).toBeVisible();
  } finally {
    await app1.close();
  }

  // Launch 2: restart with same userDataDir, verify persistence and remove cleanup
  const app2 = await electron.launch({
    args: [MAIN_ENTRY, `--user-data-dir=${userDataDir}`],
  });
  try {
    const page2 = await app2.firstWindow();
    await page2.waitForLoadState("domcontentloaded");
    await page2.evaluate(() => {
      window.location.hash = "#/downloads";
    });

    await expect(page2.getByText("Frieren: Beyond Journey's End")).toBeVisible();
    await expect(page2.getByText("S2 · E5")).toBeVisible();

    // Remove dl-unsafe via UI button and confirm downloads.json shrinks cleanly
    const removeButtons = page2.getByTitle("Remove download");
    await expect(removeButtons).toHaveCount(4);
    await removeButtons.nth(2).click();
    await expect(page2.getByRole("heading", { name: "Unsafe_Thumb.mp4" })).toHaveCount(0);

    const persisted = JSON.parse(fs.readFileSync(downloadsJson, "utf8")) as Array<{ id: string }>;
    expect(persisted.map((x) => x.id)).toEqual(["dl-rich", "dl-legacy", "dl-offline-img"]);
  } finally {
    await app2.close();
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
});
