import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { _electron as electron } from '@playwright/test';

const repo = process.cwd();
const evidence = path.join(repo, 'artifacts/host-qa/security-closure-20261218-081640');
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'zenkai-security-closure-'));
for (const dir of ['home', 'config', 'cache', 'data', 'state', 'tmp', 'user-data']) fs.mkdirSync(path.join(profile, dir), { recursive: true });
const env = {
  PATH: process.env.PATH ?? '/usr/bin:/bin',
  HOME: path.join(profile, 'home'),
  XDG_CONFIG_HOME: path.join(profile, 'config'),
  XDG_CACHE_HOME: path.join(profile, 'cache'),
  XDG_DATA_HOME: path.join(profile, 'data'),
  XDG_STATE_HOME: path.join(profile, 'state'),
  TMPDIR: path.join(profile, 'tmp'),
  DISPLAY: process.env.DISPLAY ?? ':1',
  XDG_SESSION_TYPE: 'x11',
  ZENKAI_DISABLE_STARTUP_UPDATE_CHECK: '1',
};
if (process.env.DBUS_SESSION_BUS_ADDRESS) env.DBUS_SESSION_BUS_ADDRESS = process.env.DBUS_SESSION_BUS_ADDRESS;
const mainPath = path.join(repo, 'out/main/index.js');
const result = {
  started_utc: new Date().toISOString(),
  branch: null,
  commit: null,
  main_sha256: crypto.createHash('sha256').update(fs.readFileSync(mainPath)).digest('hex'),
  isolated_profile: profile,
  window: null,
  untrusted_ipc_probe: null,
  page_errors: [],
};
const git = await import('node:child_process');
result.branch = git.execFileSync('git', ['branch', '--show-current'], { cwd: repo, encoding: 'utf8' }).trim();
result.commit = git.execFileSync('git', ['rev-parse', 'HEAD'], { cwd: repo, encoding: 'utf8' }).trim();
const app = await electron.launch({
  args: [mainPath, `--user-data-dir=${path.join(profile, 'user-data')}`, '--ozone-platform=x11'],
  env,
});
try {
  const page = await app.firstWindow();
  page.on('pageerror', error => result.page_errors.push(String(error.message).slice(0, 200)));
  await page.waitForLoadState('domcontentloaded', { timeout: 30000 });
  await page.waitForSelector('#root', { timeout: 30000 });
  result.window = await page.evaluate(() => ({
    title: document.title,
    rootRendered: !!document.querySelector('#root')?.childElementCount,
    hrefScheme: location.protocol,
    isDesktopBridgePresent: !!window.zenkai?.isDesktop,
  }));
  await page.screenshot({ path: path.join(evidence, 'screenshots', 'security-candidate-first-window.png') });
  const [untrusted] = await Promise.all([
    app.waitForEvent('window', { timeout: 10000 }),
    app.evaluate(async ({ BrowserWindow }, preload) => {
      const child = new BrowserWindow({ show: false, webPreferences: { preload, contextIsolation: true, nodeIntegration: false, sandbox: true } });
      void child.loadURL('data:text/html,<title>probe</title><body>untrusted</body>').catch(() => {});
    }, path.join(repo, 'out/preload/index.js')),
  ]);
  result.untrusted_ipc_probe = await untrusted.evaluate(async () => {
    try {
      const bridgeMarker = window.zenkai?.isDesktop === true;
      await window.zenkai?.app?.version?.();
      return { bridgeMarker, privilegedCallRejected: false };
    } catch (error) {
      return { bridgeMarker: window.zenkai?.isDesktop === true, privilegedCallRejected: true, error: String(error?.message ?? error).slice(0, 140) };
    }
  });
} finally {
  await app.close();
  result.finished_utc = new Date().toISOString();
  fs.writeFileSync(path.join(evidence, 'system', 'physical-candidate-smoke.json'), JSON.stringify(result, null, 2) + '\n');
  process.stdout.write(JSON.stringify(result, null, 2) + '\n');
}
