import { describe, expect, it } from "vitest";
import {
  nativePlayableSource,
  nativePlayerOverlayStatus,
  normalizeNativeSubtitleUrl,
} from "../../src/renderer/src/lib/nativePlayer";

describe("nativePlayableSource proxy-bound URL preservation", () => {
  it("preserves proxy wrappers for IP-bound ACDN (ravok.buzz) and FlixCloud hosts", () => {
    const acdn =
      "https://zenkaii.pages.dev/proxy?url=" +
      encodeURIComponent("https://cdn.ravok.buzz/stream/master.m3u8") +
      "&referer=" +
      encodeURIComponent("https://acdn.example/");
    expect(nativePlayableSource(acdn)).toEqual({
      url: acdn,
      referer: "https://acdn.example/",
    });

    const flixcloud =
      "/proxy?url=" +
      encodeURIComponent("https://proxy.example.com/parse-flixcloud?id=123");
    expect(nativePlayableSource(flixcloud)).toEqual({
      url: "https://zenkaii.pages.dev" + flixcloud,
      referer: "https://zenkaii.pages.dev/",
    });
  });

  it("does not strip /api/stream URLs", () => {
    const apiStream = "https://zenkaii.pages.dev/api/stream?id=21&ep=1";
    expect(nativePlayableSource(apiStream)).toEqual({
      url: apiStream,
      referer: undefined,
    });
  });

  it("rejects bare /proxy? or /api/ paths without inner URL", () => {
    expect(nativePlayableSource("/proxy?foo=bar")).toBeNull();
    expect(nativePlayableSource("/api/unknown")).toBeNull();
  });
});

describe("normalizeNativeSubtitleUrl", () => {
  it("unwraps generic proxy wrappers to direct HTTPS subtitle URLs", () => {
    const wrapped =
      "https://zenkaii.pages.dev/proxy?url=" +
      encodeURIComponent("https://subs.example.com/en.vtt");
    expect(normalizeNativeSubtitleUrl(wrapped)).toBe("https://subs.example.com/en.vtt");

    const customProto =
      "zenkai-app://localhost/__proxy?url=" +
      encodeURIComponent("https://subs.example.com/es.srt");
    expect(normalizeNativeSubtitleUrl(customProto)).toBe("https://subs.example.com/es.srt");
  });

  it("accepts local absolute subtitle paths and rejects http:// or bare /proxy?", () => {
    expect(normalizeNativeSubtitleUrl("/tmp/subs/en.srt")).toBe("/tmp/subs/en.srt");
    expect(normalizeNativeSubtitleUrl("http://subs.example.com/en.srt")).toBeNull();
    expect(normalizeNativeSubtitleUrl("/proxy?bad=1")).toBeNull();
    expect(normalizeNativeSubtitleUrl("zenkai-app://localhost/__proxy?bad=1")).toBeNull();
  });
});

describe("nativePlayerOverlayStatus loading vs error", () => {
  it("stays null (loading) while buffering=true and loaded=false, and surfaces error on failure", () => {
    expect(
      nativePlayerOverlayStatus(null, {
        loaded: false,
        buffering: true,
        ended: false,
        error: null,
      }),
    ).toBeNull();
    expect(
      nativePlayerOverlayStatus(null, {
        loaded: false,
        buffering: true,
        ended: false,
        error: "mpv playback error code -1",
      }),
    ).toBe("error");
  });
});
