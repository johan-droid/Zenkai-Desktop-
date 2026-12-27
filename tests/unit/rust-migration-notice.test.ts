import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { shouldAutoOpenChangelog } from "../../src/renderer/src/components/ChangelogModal";
import {
  acknowledgeRustMigrationNotice,
  applyBackgroundInert,
  handleModalTabKey,
  isRustMigrationNoticeOpen,
  RUST_MIGRATION_NOTICE_KEY,
  shouldShowRustMigrationNotice,
  type FocusableLike,
  type InertSiblingLike,
} from "../../src/renderer/src/components/RustMigrationNotice";

const root = path.resolve(__dirname, "../..");

function memoryStorage(initial?: Record<string, string>) {
  const data = new Map<string, string>(Object.entries(initial ?? {}));
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => {
      data.set(k, v);
    },
    dump: () => Object.fromEntries(data.entries()),
  };
}

function fakeSibling(initialAriaHidden: string | null = null, initialInert?: boolean): InertSiblingLike {
  const attrs = new Map<string, string>();
  if (initialAriaHidden !== null) {
    attrs.set("aria-hidden", initialAriaHidden);
  }
  return {
    inert: initialInert,
    getAttribute: (name) => attrs.get(name) ?? null,
    setAttribute: (name, value) => {
      attrs.set(name, value);
    },
    removeAttribute: (name) => {
      attrs.delete(name);
    },
  };
}

function fakeFocusable(name: string, log: string[]): FocusableLike {
  return {
    focus: () => {
      log.push(name);
    },
  };
}

describe("RustMigrationNotice isolation, persistence, and accessibility", () => {
  const origWindow = (globalThis as { window?: unknown }).window;

  afterEach(() => {
    if (origWindow === undefined) {
      delete (globalThis as { window?: unknown }).window;
    } else {
      (globalThis as { window?: unknown }).window = origWindow;
    }
  });

  it("activates only on Rust runtime and excludes Electron and web builds", () => {
    expect(shouldShowRustMigrationNotice(undefined, memoryStorage())).toBe(false);
    expect(shouldShowRustMigrationNotice({}, memoryStorage())).toBe(false);
    expect(shouldShowRustMigrationNotice({ isRust: false }, memoryStorage())).toBe(false);
    expect(shouldShowRustMigrationNotice({ isRust: true }, memoryStorage())).toBe(true);
    expect(isRustMigrationNoticeOpen(true, undefined, false)).toBe(false);
    expect(isRustMigrationNoticeOpen(true, { isRust: false }, false)).toBe(false);
    expect(isRustMigrationNoticeOpen(true, { isRust: true }, false)).toBe(true);
  });

  it("persists acknowledgement across restart and fails safe when localStorage throws", () => {
    const ls = memoryStorage();
    acknowledgeRustMigrationNotice(ls);
    expect(ls.dump()[RUST_MIGRATION_NOTICE_KEY]).toBe("1");
    expect(shouldShowRustMigrationNotice({ isRust: true }, ls)).toBe(false);

    const brokenGet = {
      getItem: () => {
        throw new Error("read denied");
      },
    };
    expect(shouldShowRustMigrationNotice({ isRust: true }, brokenGet)).toBe(true);

    const brokenSet = {
      setItem: () => {
        throw new Error("quota exceeded");
      },
    };
    expect(() => acknowledgeRustMigrationNotice(brokenSet)).not.toThrow();
  });

  it("reacts to enabled transitions across API/embed and normal routes without falsely acking", () => {
    const rust = { isRust: true };
    // Start on /api/* or /embed/* -> hidden, not acknowledged.
    expect(isRustMigrationNoticeOpen(false, rust, false)).toBe(false);
    // Navigate to / -> opens reactively.
    expect(isRustMigrationNoticeOpen(true, rust, false)).toBe(true);
    // Navigate back to /embed/* -> hides without persisting acknowledgement.
    expect(isRustMigrationNoticeOpen(false, rust, false)).toBe(false);
    // Navigate back to / -> still open until acknowledged.
    expect(isRustMigrationNoticeOpen(true, rust, false)).toBe(true);
    // After acknowledgement -> stays closed.
    expect(isRustMigrationNoticeOpen(true, rust, true)).toBe(false);
  });

  it("traps forward Tab and reverse Shift+Tab inside the modal", () => {
    const focusLog: string[] = [];
    const first = fakeFocusable("first", focusLog);
    const second = fakeFocusable("second", focusLog);
    const last = fakeFocusable("last", focusLog);
    let prevented = 0;
    const makeEv = (key: string, shiftKey = false) => ({
      key,
      shiftKey,
      preventDefault: () => {
        prevented++;
      },
    });

    // Forward Tab from last wraps to first.
    expect(handleModalTabKey(makeEv("Tab", false), [first, second, last], last)).toBe(true);
    expect(focusLog.at(-1)).toBe("first");

    // Forward Tab from middle does not intercept.
    expect(handleModalTabKey(makeEv("Tab", false), [first, second, last], first)).toBe(false);

    // Reverse Shift+Tab from first wraps to last.
    expect(handleModalTabKey(makeEv("Tab", true), [first, second, last], first)).toBe(true);
    expect(focusLog.at(-1)).toBe("last");

    // Focus escaped outside dialog -> pulled back into first (Tab) or last (Shift+Tab).
    const outside = fakeFocusable("outside", focusLog);
    expect(handleModalTabKey(makeEv("Tab", false), [first, second, last], outside)).toBe(true);
    expect(focusLog.at(-1)).toBe("first");
    expect(handleModalTabKey(makeEv("Tab", true), [first, second, last], outside)).toBe(true);
    expect(focusLog.at(-1)).toBe("last");

    // Single focusable button stays trapped on itself.
    expect(handleModalTabKey(makeEv("Tab", false), [first], first)).toBe(true);
    expect(handleModalTabKey(makeEv("Tab", true), [first], first)).toBe(true);
    expect(handleModalTabKey(makeEv("Escape", false), [first], first)).toBe(false);
    expect(prevented).toBe(6);
  });

  it("prevents background interaction with inert + aria-hidden and restores exact prior state", () => {
    const appRoot = fakeSibling(null, false);
    const alreadyHidden = fakeSibling("true", undefined);
    const overlay = fakeSibling(null, false);

    const restore = applyBackgroundInert([appRoot, alreadyHidden, overlay], overlay);

    // Background siblings blocked; overlay untouched.
    expect(appRoot.inert).toBe(true);
    expect(appRoot.getAttribute("aria-hidden")).toBe("true");
    expect(alreadyHidden.inert).toBe(true);
    expect(alreadyHidden.getAttribute("aria-hidden")).toBe("true");
    expect(overlay.inert).toBe(false);
    expect(overlay.getAttribute("aria-hidden")).toBeNull();

    // Exact prior states restored on cleanup.
    restore();
    expect(appRoot.inert).toBe(false);
    expect(appRoot.getAttribute("aria-hidden")).toBeNull();
    expect(alreadyHidden.inert).toBe(false);
    expect(alreadyHidden.getAttribute("aria-hidden")).toBe("true");
  });

  it("wires portal, initial focus, focus restoration, Escape dismissal, and required copy", () => {
    const src = fs.readFileSync(
      path.join(root, "src/renderer/src/components/RustMigrationNotice.tsx"),
      "utf8",
    );
    const app = fs.readFileSync(path.join(root, "src/renderer/src/App.tsx"), "utf8");

    expect(src).toContain("createPortal(");
    expect(src).toContain('role="dialog"');
    expect(src).toContain('aria-modal="true"');
    expect(src).toContain("previousFocusRef.current");
    expect(src).toContain("buttonRef.current?.focus()");
    expect(src).toContain("prev.isConnected && typeof prev.focus === 'function'");
    expect(src).toContain("applyBackgroundInert(");
    expect(src).toContain("handleModalTabKey(");
    expect(src).toContain("e.key === 'Escape'");
    expect(src).toContain("unavailable in this Release Candidate");
    expect(src).toContain("untouched");
    expect(src).toContain("separate profile");
    expect(src).toContain("continue using your existing Electron installation");
    expect(app).toContain("<RustMigrationNotice enabled={!isApi && !isEmbed} onOpenChange={setRustNoticeOpen} />");
    expect(app).toContain("<ChangelogModal deferred={rustNoticeOpen && !isApi && !isEmbed} />");
  });

  it("defers ChangelogModal auto-open until RustMigrationNotice is dismissed without changing Electron", () => {
    // While RustMigrationNotice is open (deferred=true), ChangelogModal stays suppressed.
    expect(shouldAutoOpenChangelog(true, false, true)).toBe(false);
    // Once dismissed (deferred=false), ChangelogModal opens normally if unseen.
    expect(shouldAutoOpenChangelog(true, false, false)).toBe(true);
    // Already-seen changelog never re-opens either way.
    expect(shouldAutoOpenChangelog(true, true, false)).toBe(false);
    expect(shouldAutoOpenChangelog(true, true, true)).toBe(false);
    // Default deferred=false keeps Electron/web behavior identical.
    expect(shouldAutoOpenChangelog(true, false)).toBe(true);
    expect(shouldAutoOpenChangelog(false, false)).toBe(false);
  });
});
