import { describe, expect, it } from "vitest";
import {
  filterMoviesByRelease,
  getBrowseEmptyMessage,
  isUnreleasedMovie,
  isValidIsoDate,
  toLocalIsoDate,
} from "../../src/renderer/src/lib/movieFilters";

describe("Phase A: Coming Soon movie release-date filtering", () => {
  const fixedNow = new Date(2026, 11, 14, 23, 55, 0); // 2026-12-14 23:55 local

  it("validates ISO calendar dates strictly", () => {
    expect(isValidIsoDate("2026-12-14")).toBe(true);
    expect(isValidIsoDate("2024-02-29")).toBe(true); // leap year
    expect(isValidIsoDate("2026-02-29")).toBe(false); // non-leap year
    expect(isValidIsoDate("2026-02-30")).toBe(false);
    expect(isValidIsoDate("2026-13-01")).toBe(false);
    expect(isValidIsoDate("2026/12/14")).toBe(false);
    expect(isValidIsoDate("")).toBe(false);
    expect(isValidIsoDate(null)).toBe(false);
    expect(isValidIsoDate(undefined)).toBe(false);
  });

  it("distinguishes upcoming, today, and released movies", () => {
    expect(isUnreleasedMovie({ releaseDate: "2026-12-15" }, fixedNow)).toBe(true);
    expect(isUnreleasedMovie({ releaseDate: "2026-12-14" }, fixedNow)).toBe(false);
    expect(isUnreleasedMovie({ releaseDate: "2026-12-13" }, fixedNow)).toBe(false);
    expect(isUnreleasedMovie({ releaseDate: "2020-01-01" }, fixedNow)).toBe(false);
  });

  it("never hides movies with missing or invalid release dates from released shelves", () => {
    const items = [
      { id: 1, releaseDate: "2026-12-15" },
      { id: 2, releaseDate: "2026-12-14" },
      { id: 3, releaseDate: null },
      { id: 4, releaseDate: undefined },
      { id: 5, releaseDate: "2026-02-30" },
      { id: 6, releaseDate: "bad-date" },
    ];

    const released = filterMoviesByRelease(items, "released", fixedNow)!;
    expect(released.map((x) => x.id)).toEqual([2, 3, 4, 5, 6]);

    const upcoming = filterMoviesByRelease(items, "upcoming", fixedNow)!;
    expect(upcoming.map((x) => x.id)).toEqual([1]);

    const all = filterMoviesByRelease(items, "all", fixedNow)!;
    expect(all.map((x) => x.id)).toEqual([1, 2, 3, 4, 5, 6]);
  });

  it("handles local timezone day boundaries consistently", () => {
    // Local 23:55 on 2026-12-14 must still treat 2026-12-14 as today (released)
    // and 2026-12-15 as upcoming, regardless of UTC date rollover.
    const localIso = toLocalIsoDate(fixedNow);
    expect(localIso).toBe("2026-12-14");
    expect(isUnreleasedMovie({ releaseDate: "2026-12-14" }, fixedNow)).toBe(false);
    expect(isUnreleasedMovie({ releaseDate: "2026-12-15" }, fixedNow)).toBe(true);

    // 5 minutes later -> 2026-12-15 00:00 local -> 2026-12-15 becomes released
    const nextDayLocal = new Date(2026, 11, 15, 0, 0, 1);
    expect(toLocalIsoDate(nextDayLocal)).toBe("2026-12-15");
    expect(isUnreleasedMovie({ releaseDate: "2026-12-15" }, nextDayLocal)).toBe(false);
  });

  it("preserves filtering across paginated append and search results", () => {
    const page1 = [
      { id: 10, releaseDate: "2026-10-01" },
      { id: 11, releaseDate: "2027-01-10" },
    ];
    const page2 = [
      { id: 12, releaseDate: "2027-03-20" },
      { id: 13, releaseDate: "2025-05-01" },
    ];
    const combined = [...page1, ...page2];
    expect(filterMoviesByRelease(combined, "released", fixedNow)?.map((x) => x.id)).toEqual([10, 13]);
    expect(filterMoviesByRelease(combined, "upcoming", fixedNow)?.map((x) => x.id)).toEqual([11, 12]);
  });

  it("distinguishes empty on loaded pages from empty across all pages", () => {
    expect(
      getBrowseEmptyMessage({
        searching: false,
        urlQuery: "",
        release: "upcoming",
        loadedCount: 20,
        hasMorePages: true,
      }),
    ).toContain("click Load more");

    expect(
      getBrowseEmptyMessage({
        searching: false,
        urlQuery: "",
        release: "upcoming",
        loadedCount: 20,
        hasMorePages: false,
      }),
    ).toBe("No upcoming titles match these filters.");

    expect(
      getBrowseEmptyMessage({
        searching: true,
        urlQuery: "nonexistent",
        release: "upcoming",
        loadedCount: 0,
        hasMorePages: false,
      }),
    ).toBe("Nothing found for “nonexistent”.");
  });
});
