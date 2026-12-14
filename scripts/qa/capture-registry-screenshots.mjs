#!/usr/bin/env node
import { _electron as electron } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "../..");
const mainPath = path.join(rootDir, "out/main/index.js");
const outDir = path.join(rootDir, "qa/screenshots");
fs.mkdirSync(outDir, { recursive: true });

async function gotoHash(window, hash, waitMs = 2500) {
  await window.evaluate((h) => {
    window.location.hash = h;
  }, hash);
  await window.waitForTimeout(waitMs);
  const mounted = await window.evaluate(() => {
    const r = document.querySelector("#root");
    return Boolean(r && r.children.length > 0 && r.innerHTML.trim().length > 50);
  });
  if (!mounted) {
    throw new Error(`Blank/unmounted #root on route ${hash}`);
  }
}

async function run() {
  const launchEnv = { ...process.env };
  delete launchEnv.ELECTRON_RUN_AS_NODE;
  delete launchEnv.ZENKAI_WEB_URL;
  delete launchEnv.ZENKAI_MODE;

  const userDataDir = fs.mkdtempSync("/tmp/zenkai-qa-shots-");
  const app = await electron.launch({
    args: [mainPath, `--user-data-dir=${userDataDir}`],
    env: launchEnv,
  });

  try {
    const window = await app.firstWindow();
    await window.waitForLoadState("domcontentloaded");
    await window.setViewportSize({ width: 1280, height: 800 });
    await window.waitForSelector("#root", { timeout: 15000 });
    await window.waitForTimeout(2000);

    // Dismiss What's New / modal if present
    await window.keyboard.press("Escape").catch(() => {});

    // 01-landing-hub.png (/)
    await gotoHash(window, "#/", 2000);
    await window.screenshot({ path: path.join(outDir, "01-landing-hub.png") });
    console.log("Captured 01-landing-hub.png");

    // 02-anime-home.png (/home)
    await gotoHash(window, "#/home", 3000);
    await window.screenshot({ path: path.join(outDir, "02-anime-home.png") });
    console.log("Captured 02-anime-home.png");

    // 03-desktop-settings.png (/profile)
    await gotoHash(window, "#/profile", 2500);
    await window.screenshot({ path: path.join(outDir, "03-desktop-settings.png") });
    console.log("Captured 03-desktop-settings.png");

    // 05-search-results.png (open search modal with '/' and query)
    await gotoHash(window, "#/home", 1500);
    await window.keyboard.press("/");
    await window.waitForTimeout(800);
    await window.keyboard.type("One Piece");
    await window.waitForTimeout(1500);
    await window.screenshot({ path: path.join(outDir, "05-search-results.png") });
    await window.keyboard.press("Escape").catch(() => {});
    console.log("Captured 05-search-results.png");

    // 06-anime-details.png (/anime/21)
    await gotoHash(window, "#/anime/21", 3000);
    await window.screenshot({ path: path.join(outDir, "06-anime-details.png") });
    console.log("Captured 06-anime-details.png");

    // 07-watch-player.png (/watch/21)
    await gotoHash(window, "#/watch/21", 3000);
    await window.screenshot({ path: path.join(outDir, "07-watch-player.png") });
    console.log("Captured 07-watch-player.png");

    // 08-downloads-page.png (/downloads)
    await gotoHash(window, "#/downloads", 2000);
    await window.screenshot({ path: path.join(outDir, "08-downloads-page.png") });
    console.log("Captured 08-downloads-page.png");

    // 09-ascension-hunter.png (/ascension)
    await gotoHash(window, "#/ascension", 2000);
    await window.screenshot({ path: path.join(outDir, "09-ascension-hunter.png") });
    console.log("Captured 09-ascension-hunter.png");

    // 10-manga-hub.png (/manga)
    await gotoHash(window, "#/manga", 3000);
    await window.screenshot({ path: path.join(outDir, "10-manga-hub.png") });
    console.log("Captured 10-manga-hub.png");

    // 12-manga-reader.png (navigate to a manga reader route from manga hub or fallback route)
    const mangaLink = await window
      .locator('a[href*="#/manga/"]')
      .first()
      .getAttribute("href")
      .catch(() => null);
    if (mangaLink && !mangaLink.endsWith("/browse") && !mangaLink.endsWith("/find")) {
      await gotoHash(window, mangaLink.replace(/^.*#/, "#"), 2500);
      const chapLink = await window
        .locator('a[href*="/read/"]')
        .first()
        .getAttribute("href")
        .catch(() => null);
      if (chapLink) {
        await gotoHash(window, chapLink.replace(/^.*#/, "#"), 2500);
      }
    } else {
      await gotoHash(window, "#/manga/1/read/1", 2500);
    }
    await window.screenshot({ path: path.join(outDir, "12-manga-reader.png") });
    console.log("Captured 12-manga-reader.png");

    // 13-novel-hub.png (/novel)
    await gotoHash(window, "#/novel", 3000);
    await window.screenshot({ path: path.join(outDir, "13-novel-hub.png") });
    console.log("Captured 13-novel-hub.png");

    // 14-novel-details.png (navigate to a novel details route from novel hub)
    const novelLink = await window
      .locator('a[href*="#/novel/"]')
      .first()
      .getAttribute("href")
      .catch(() => null);
    if (novelLink && !novelLink.endsWith("/find")) {
      await gotoHash(window, novelLink.replace(/^.*#/, "#"), 2500);
    } else {
      await gotoHash(window, "#/novel/novelfire/shadow-slave", 2500);
    }
    await window.screenshot({ path: path.join(outDir, "14-novel-details.png") });
    console.log("Captured 14-novel-details.png");

    // 18-browse-catalog.png (/browse)
    await gotoHash(window, "#/browse", 3000);
    await window.screenshot({ path: path.join(outDir, "18-browse-catalog.png") });
    console.log("Captured 18-browse-catalog.png");

    // 19-my-list.png (/list)
    await gotoHash(window, "#/list", 2000);
    await window.screenshot({ path: path.join(outDir, "19-my-list.png") });
    console.log("Captured 19-my-list.png");
  } finally {
    await app.close();
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
}

run().catch((err) => {
  console.error(err);
  process.exit(1);
});
