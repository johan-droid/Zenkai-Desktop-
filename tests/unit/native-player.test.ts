import { afterEach, describe, expect, it } from "vitest";
import {
  applyFrameDimensions,
  clampVolumePercent,
  isNativePlayerAvailable,
  NATIVE_FRAME_REQUEST_H,
  NATIVE_FRAME_REQUEST_W,
  nativeFrameUrl,
  nativePlayableSource,
  nativePlayerOverlayStatus,
  trackLabel,
} from "../../src/renderer/src/lib/nativePlayer";

type ZenkaiStub = Record<string, unknown>;

function setZenkai(value: ZenkaiStub | undefined) {
  (globalThis as unknown as { window?: unknown }).window = value
    ? { zenkai: value, location: { href: "https://zenkai.local/" } }
    : undefined;
}

afterEach(() => {
  setZenkai(undefined);
});

describe("native player capability probe", () => {
  it("is false when window.zenkai exists but the player namespace is absent (Electron)", () => {
    setZenkai({ app: {} });
    expect(isNativePlayerAvailable()).toBe(false);
  });

  it("is false when player exists but load/state are not functions", () => {
    setZenkai({ player: { load: "nope", state: null } });
    expect(isNativePlayerAvailable()).toBe(false);
  });

  it("is true only when the full Rust bridge surface is injected", () => {
    setZenkai({ player: { load: () => {}, state: () => {} } });
    expect(isNativePlayerAvailable()).toBe(true);
  });
});

describe("nativeFrameUrl", () => {
  it("targets the binary custom-protocol endpoint with clamped query params", () => {
    expect(nativeFrameUrl(1280, 720)).toBe(
      "zenkai-app://localhost/__player-frame?width=1280&height=720",
    );
  });
});

describe("nativePlayableSource", () => {
  it("accepts plain https URLs unchanged", () => {
    expect(nativePlayableSource("https://cdn.example.com/v.mp4")).toEqual({
      url: "https://cdn.example.com/v.mp4",
      referer: undefined,
    });
  });

  it("unwraps proxy wrappers and keeps the referer", () => {
    const wrapped =
      "/proxy?url=" +
      encodeURIComponent("https://cdn.example.com/v.mp4") +
      "&referer=" +
      encodeURIComponent("https://addon.example.com/");
    expect(nativePlayableSource(wrapped)).toEqual({
      url: "https://cdn.example.com/v.mp4",
      referer: "https://addon.example.com/",
    });
  });

  it("unwraps the desktop custom-protocol proxy form", () => {
    const wrapped =
      "zenkai-app://localhost/__proxy?url=" +
      encodeURIComponent("https://cdn.example.com/hls/index.m3u8");
    expect(nativePlayableSource(wrapped)?.url).toBe(
      "https://cdn.example.com/hls/index.m3u8",
    );
  });

  it("accepts absolute local paths for downloaded files", () => {
    expect(nativePlayableSource("/home/user/Downloads/ep1.mp4")).toEqual({
      url: "/home/user/Downloads/ep1.mp4",
      referer: undefined,
    });
  });

  it("rejects plain http (non-https) remote URLs", () => {
    expect(nativePlayableSource("http://cdn.example.com/v.mp4")).toBeNull();
  });

  it("rejects relative and garbage inputs", () => {
    expect(nativePlayableSource("relative/path.mp4")).toBeNull();
    expect(nativePlayableSource("")).toBeNull();
    expect(nativePlayableSource(null)).toBeNull();
    expect(nativePlayableSource(undefined)).toBeNull();
  });
});

describe("trackLabel", () => {
  it("joins title, language and codec like MpvEngine display labels", () => {
    expect(
      trackLabel({ id: 1, title: "Japanese", lang: "jpn", codec: "aac" }, "audio"),
    ).toBe("Japanese · jpn · aac");
  });

  it("falls back to a kind-prefixed label and marks the selected track", () => {
    expect(trackLabel({ id: 2 }, "sub")).toBe("Subtitle #2");
    expect(trackLabel({ id: 3, lang: "spa" }, "sub")).toBe("spa");
    expect(trackLabel({ id: 3, lang: "spa", selected: true }, "sub")).toBe(
      "● spa",
    );
  });
});

describe("applyFrameDimensions", () => {
  it("resizes canvas backing buffer from 720p to 1440p on Zenkai Vision and back without altering request dims", () => {
    const canvas = {
      width: NATIVE_FRAME_REQUEST_W,
      height: NATIVE_FRAME_REQUEST_H,
    };
    const sdBytes = 1280 * 720 * 4;
    expect(applyFrameDimensions(canvas, "1280", "720", sdBytes)).toEqual({
      width: 1280,
      height: 720,
    });
    expect(canvas).toEqual({ width: 1280, height: 720 });

    // Vision upscales 1280x720 -> 2560x1440: canvas MUST resize so ImageData is not cropped
    const hdBytes = 2560 * 1440 * 4;
    expect(applyFrameDimensions(canvas, "2560", "1440", hdBytes)).toEqual({
      width: 2560,
      height: 1440,
    });
    expect(canvas).toEqual({ width: 2560, height: 1440 });

    // Disabling Vision returns headers to 1280x720: canvas MUST shrink back cleanly
    expect(applyFrameDimensions(canvas, "1280", "720", sdBytes)).toEqual({
      width: 1280,
      height: 720,
    });
    expect(canvas).toEqual({ width: 1280, height: 720 });
  });

  it("rejects mismatched buffer sizes without resizing canvas", () => {
    const canvas = { width: 1280, height: 720 };
    expect(applyFrameDimensions(canvas, "2560", "1440", 1280 * 720 * 4)).toBeNull();
    expect(canvas).toEqual({ width: 1280, height: 720 });
  });
});

describe("nativePlayerOverlayStatus", () => {
  it("shows ended/replay on natural EOF and error only on genuine failure", () => {
    expect(nativePlayerOverlayStatus(null, null)).toBeNull();
    expect(
      nativePlayerOverlayStatus(null, {
        loaded: false,
        buffering: true,
        ended: false,
      }),
    ).toBeNull();
    expect(
      nativePlayerOverlayStatus(null, {
        loaded: true,
        buffering: false,
        ended: false,
      }),
    ).toBeNull();
    expect(
      nativePlayerOverlayStatus(null, {
        loaded: false,
        buffering: false,
        ended: true,
      }),
    ).toBe("ended");
    expect(
      nativePlayerOverlayStatus(null, {
        loaded: false,
        buffering: false,
        ended: false,
      }),
    ).toBe("error");
    expect(
      nativePlayerOverlayStatus(null, {
        loaded: false,
        buffering: false,
        ended: false,
        error: "mpv playback error code -1",
      }),
    ).toBe("error");
    expect(
      nativePlayerOverlayStatus("Load failed", {
        loaded: false,
        buffering: false,
        ended: true,
      }),
    ).toBe("error");
  });
});

describe("clampVolumePercent", () => {
  it("clamps and rounds volume inputs into the 0..100 slider bounds", () => {
    expect(clampVolumePercent(72.6)).toBe(73);
    expect(clampVolumePercent(-10)).toBe(0);
    expect(clampVolumePercent(145)).toBe(100);
    expect(clampVolumePercent(Number.NaN)).toBe(100);
  });
});
