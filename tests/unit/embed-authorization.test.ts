import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const source = (path: string) =>
  readFileSync(new URL(path, import.meta.url), "utf8");

describe("stream endpoint authorization contract", () => {
  it("does not emit a spoofable embed marker from the renderer", () => {
    const rendererApi = source("../../src/renderer/src/services/api.ts");
    const rendererMovies = source("../../src/renderer/src/services/movies.ts");
    const mainApiClient = source("../../src/main/api/client.ts");
    expect(rendererApi).not.toContain("X-Zenkai-Embed");
    expect(rendererMovies).not.toContain("X-Zenkai-Embed");
    expect(mainApiClient).not.toContain("X-Zenkai-Embed");
  });

  it("does not use browser metadata as an embed authorization gate", () => {
    const handler = source("../../server/handler.js");
    expect(handler).not.toContain("isEmbedPlayer");
    expect(handler).not.toContain("Direct stream extraction is private");
  });
});
