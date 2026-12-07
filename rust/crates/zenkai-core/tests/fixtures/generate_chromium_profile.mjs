#!/usr/bin/env node
/* global indexedDB */
/**
 * Generates a REAL Chromium profile (Local Storage LevelDB + IndexedDB LevelDB)
 * containing Zenkai-shaped user data, using the actual Playwright Chromium binary.
 *
 * Output: a profile directory with `Local Storage/leveldb/` and
 * `IndexedDB/https_zenkai.test_0.indexeddb.leveldb/` written by Chromium itself.
 *
 * Usage: node generate_chromium_profile.mjs <output-profile-dir>
 * Requires: playwright module (repo node_modules) + ~/.cache/ms-playwright browsers.
 */
import { chromium } from '@playwright/test'
import http from 'node:http'
import fs from 'node:fs'
import path from 'node:path'

const outDir = process.argv[2]
if (!outDir) {
  console.error('usage: node generate_chromium_profile.mjs <output-profile-dir>')
  process.exit(2)
}
fs.mkdirSync(outDir, { recursive: true })

// Tiny local HTTP server so the page has an https-like real origin (http is fine for storage).
const server = http.createServer((_req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' })
  res.end('<html><body>zenkai fixture</body></html>')
})
await new Promise((r) => server.listen(39017, '127.0.0.1', r))
const port = server.address().port

const executablePath = process.env.PLAYWRIGHT_CHROMIUM_PATH || undefined;
const browser = await chromium.launchPersistentContext(outDir, {
  headless: true,
  ...(executablePath ? { executablePath } : {}),
  args: ['--disable-gpu', '--no-first-run'],
});
try {
  const page = await browser.newPage()
  await page.goto(`http://127.0.0.1:${port}/`)

  await page.evaluate(() => {
    // ---- localStorage: exact Electron renderer key space (src/renderer/src/lib/*) ----
    const list = [
      { id: 21, title: 'ONE PIECE', status: 'watching', progress: 1120, addedAt: 1760000000000, updatedAt: 1762000000000, favorite: true, customLists: ['Seasonal'] },
      { id: 16498, title: 'Vinland Saga', status: 'completed', progress: 24, addedAt: 1760000001000, updatedAt: 1762000001000, favorite: false, customLists: [] },
      { id: 0, title: 'corrupt entry', status: 'watching', progress: 1, addedAt: 0, updatedAt: 0, favorite: false, customLists: [] },
    ]
    localStorage.setItem('zk:list', JSON.stringify(list))
    const history = [
      { id: 21, ep: 1120, pos: 420.5, dur: 1420.0, t: 1762000005000, server: 'mega', audio: 'jpn' },
      { id: 16498, ep: 24, pos: 61.25, dur: 1440.0, t: 1762000006000, server: 'mega', audio: 'eng' },
    ]
    localStorage.setItem('zk:history', JSON.stringify(history))
    localStorage.setItem('zk:last:21', '1121')
    const reading = [
      { kind: 'manga', id: '321', title: 'Berserk', label: 'Ch. 12', resume: 'ch-12', progress: 0.5, t: 1762000010000 },
      { kind: 'novel', id: 'syosetu:abc', title: 'Re:Zero Web Novel', label: 'Chapter 3', progress: 0.75, t: 1762000020000 },
      // UTF-16 heavy value to exercise Chromium's UTF-16 value encoding:
      { kind: 'novel', id: 'syosetu:unicode', title: 'Unicode \"épithète\" — 日本語タイトル 🔥', label: 'Chapter 1', progress: 0.1, t: 1762000021000 },
    ]
    localStorage.setItem('zk:reading:v1', JSON.stringify(reading))
    localStorage.setItem('zk:client_id', 'wp-7f9c2a10-4b1e-4c0d-9e2f-a1b2c3d4e5f6')
    localStorage.setItem('zk:ach-counts', JSON.stringify({ eps: 42, chapters: 7 }))
    localStorage.setItem('zk:custom_lists', JSON.stringify(['Seasonal', 'Rewatch']))
    localStorage.setItem('zk:unrelated', 'this key is not Zenkai-owned and must be reported unsupported')
    // Renderer UI/player preferences (Phase 8.4): migrated into kv_settings
    // as `electron_pref:<key>` so no user setting is silently discarded.
    localStorage.setItem('zp-ar', 'fit')
    localStorage.setItem('zp-cap', 'off')
    localStorage.setItem('zp-pf', JSON.stringify({ autoNext: true, volume: 0.8 }))
    localStorage.setItem('zp-upm', '2')
    localStorage.setItem('zp-vfx', 'anime4k')
    localStorage.setItem('zk_anon_username', 'anon-4242')
    localStorage.setItem('zk:eplayout', 'grid')
    localStorage.setItem('zk_sidebar_collapsed', '1')
    localStorage.setItem('zk_my_sent_msgs', JSON.stringify(['msg-1', 'msg-2']))
  })

  // ---- IndexedDB: exact Electron offline chapter cache (src/renderer/src/lib/offline/chapter-cache.ts) ----
  await page.evaluate(async () => {
    const DB_NAME = 'zenkai_offline'
    const STORE = 'offline_chapters'
    const db = await new Promise((resolve, reject) => {
      const req = indexedDB.open(DB_NAME, 1)
      req.onupgradeneeded = () => {
        const d = req.result
        if (!d.objectStoreNames.contains(STORE)) {
          const store = d.createObjectStore(STORE, { keyPath: 'id' })
          store.createIndex('kind_mediaId', ['kind', 'mediaId'], { unique: false })
          store.createIndex('unit', 'unit', { unique: false })
        }
      }
      req.onsuccess = () => resolve(req.result)
      req.onerror = () => reject(req.error)
    })
    const put = (record) =>
      new Promise((resolve, reject) => {
        const tx = db.transaction(STORE, 'readwrite')
        const rq = tx.objectStore(STORE).put(record)
        rq.onsuccess = () => resolve()
        rq.onerror = () => reject(rq.error)
      })
    const pad = 'x'.repeat(4096)
    await put({ id: 'manga:321:12', kind: 'manga', mediaId: '321', unit: 12, title: 'Berserk Ch. 12', pages: ['https://img.example/p01.jpg', 'https://img.example/p02.jpg', `https://img.example/p03-${pad}.jpg`], cachedAt: 1762000010000, sizeBytes: 4400 })
    await put({ id: 'novel:syosetu:abc:3', kind: 'novel', mediaId: 'syosetu:abc', unit: 3, title: 'Re:Zero Ch. 3', content: '<html><body><p>Chapter text with <b>markup</b> &amp; entities — 日本語 🇯🇵</p></body></html>' + '段落。'.repeat(2000), cachedAt: 1762000020000, sizeBytes: 18000 })
    await put({ id: 'novel:syosetu:abc:4', kind: 'novel', mediaId: 'syosetu:abc', unit: 4, title: 'Re:Zero Ch. 4', content: 'plain text content', cachedAt: 1762000020100, sizeBytes: 17 })
    db.close()
  })

  await page.waitForTimeout(500)
  await page.close()
} finally {
  await browser.close()
  server.close()
}

// Normalize to the Electron userData layout: Chromium (for-testing) nests storage under
// `Default/`, while Electron puts `Local Storage` / `IndexedDB` at the profile root.
// Zenkai main-process settings.json, as written by the real Electron userData
// root (src/main). Keys mirror ~/.config/zenkai-desktop/settings.json.
fs.writeFileSync(path.join(outDir, 'settings.json'), JSON.stringify({
  theme: 'dark',
  hwDecode: true,
  gpuPreference: 'auto',
  aiUpscale: true,
  subtitleDelay: 250,
  downloadDir: '/tmp/zenkai-fixture-downloads',
  rpcEnabled: true,
  pauseOnClose: true,
  channel: 'stable',
  installationId: 'install-fixture-3f2b91c4',
  updateServerUrl: 'https://update.zenkai.cfd',
  windowState: { x: 12, y: 34, width: 1600, height: 900, maximized: false },
}, null, 2))

const defaultDir = path.join(outDir, 'Default')
if (fs.existsSync(defaultDir)) {
  for (const name of ['Local Storage', 'IndexedDB']) {
    const src = path.join(defaultDir, name)
    const dst = path.join(outDir, name)
    if (fs.existsSync(src) && !fs.existsSync(dst)) {
      fs.cpSync(src, dst, { recursive: true })
    }
  }
}
for (const entry of fs.readdirSync(outDir, { withFileTypes: true })) {
  const keep = ['Local Storage', 'IndexedDB', 'settings.json']
  if (!keep.includes(entry.name)) {
    fs.rmSync(path.join(outDir, entry.name), { recursive: true, force: true })
  }
}
console.log(`fixture written to ${outDir}`)
console.log(fs.readdirSync(outDir).join('\n'))
