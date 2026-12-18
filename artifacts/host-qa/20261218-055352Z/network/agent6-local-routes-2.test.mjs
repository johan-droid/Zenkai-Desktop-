import { test } from "vitest";
import { handle } from "/home/ashutoshsahoo/Downloads/Zenkai Desktop/server/handler.js";
import fs from "node:fs";
const BASE = "http://127.0.0.1:5173";
const lines = [];
async function probe(label, path, headers = {}, env = { IS_DEV: true }) {
  const t0 = Date.now(); const ts = new Date().toISOString().replace(/\.\d+Z$/, "Z");
  let res, text = "";
  try { res = await handle(new Request(BASE + path, { headers }), env); if (res) text = await res.text(); }
  catch (e) { text = "THROWN " + e?.name + ": " + e?.message; }
  const ms = Date.now() - t0;
  const ct = res?.headers.get("content-type") || "";
  const status = res ? res.status : "UNHANDLED(null)";
  const snippet = text.slice(0, 200).replace(/[\r\n]+/g, " ").replace(/"/g, "'");
  lines.push(`[${ts}] label=${label} path=${path} status=${status} elapsed_ms=${ms} content_type=${ct} body_bytes=${text.length} snippet="${snippet}"`);
}
test("Agent 6 proxy allowed-host & degraded network", async () => {
  await probe("proxy-allowed-host-megaplay", "/proxy?url=https%3A%2F%2Fmegaplay.buzz%2F");
  await probe("proxy-allowed-domain-nxdomain", "/proxy?url=https%3A%2F%2Fno-such-host-agent6.megaplay.buzz%2F");
  await probe("proxy-allowed-domain-invalid-tld", "/proxy?url=https%3A%2F%2Fno-such-host-agent6.invalid%2F");
  await probe("proxy-allowed-host-https-only", "/proxy?url=http%3A%2F%2Fmegaplay.buzz%2F");
  fs.writeFileSync("/tmp/hostqa-agent6-server/local-routes-results-2.log", lines.join("\n") + "\n");
});
