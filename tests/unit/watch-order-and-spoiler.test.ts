import { describe, expect, it } from "vitest";
import { SettingsSchema } from "../../src/shared/settings.schema";
import { isEpisodeSpoilerMasked } from "../../src/renderer/src/lib/spoilerFree";
import {
  buildWatchOrder,
  getNextSeasonCandidate,
  type WatchOrderMediaInput,
} from "../../src/renderer/src/lib/watchOrder";

describe("Phase B: Watch Order & Spoiler-Free Mode", () => {
  const sampleMedia: WatchOrderMediaInput = {
    id: 100,
    title: { english: "Main Series S1", romaji: "Main Series S1" },
    format: "TV",
    seasonYear: 2015,
    relations: {
      edges: [
        {
          relationType: "PREQUEL",
          node: {
            id: 90,
            type: "ANIME",
            format: "MOVIE",
            seasonYear: 2022, // Released LATER than S1, but chronologically BEFORE S1
            title: { english: "Origin Movie (Prequel)" },
          },
        },
        {
          relationType: "SEQUEL",
          node: {
            id: 101,
            type: "ANIME",
            format: "TV",
            seasonYear: 2017,
            title: { english: "Main Series S2" },
          },
        },
        {
          relationType: "SIDE_STORY",
          node: {
            id: 102,
            type: "ANIME",
            format: "OVA",
            seasonYear: 2016,
            title: { english: "Beach OVA" },
          },
        },
        {
          relationType: "ADAPTATION",
          node: {
            id: 999,
            type: "MANGA",
            title: { english: "Original Manga" },
          },
        },
      ],
    },
  };

  it("distinguishes release order from chronological and recommended watch orders", () => {
    const release = buildWatchOrder(sampleMedia, "release");
    // Release: 2015 (S1) -> 2016 (OVA) -> 2017 (S2) -> 2022 (Prequel Movie)
    expect(release.map((n) => n.id)).toEqual([100, 102, 101, 90]);

    const chrono = buildWatchOrder(sampleMedia, "chronological");
    // Chronological: Prequel (90) -> S1 (100) -> S2 (101) -> Side Story (102)
    expect(chrono.map((n) => n.id)).toEqual([90, 100, 101, 102]);

    const rec = buildWatchOrder(sampleMedia, "recommended");
    expect(rec.map((n) => n.id)).toEqual([90, 100, 101, 102]);
    expect(rec.find((n) => n.id === 102)?.optional).toBe(true);
  });

  it("falls back safely when metadata or relations are missing", () => {
    const minimal: WatchOrderMediaInput = {
      id: 50,
      title: { romaji: "Solo Show" },
    };
    const order = buildWatchOrder(minimal, "chronological");
    expect(order).toHaveLength(1);
    expect(order[0].id).toBe(50);
    expect(getNextSeasonCandidate(minimal, "recommended")).toBeNull();
  });

  it("resolves next season candidate cleanly", () => {
    expect(getNextSeasonCandidate(sampleMedia, "recommended")?.id).toBe(101);
    expect(getNextSeasonCandidate(sampleMedia, "release")?.id).toBe(102);
  });

  it("maintains backward compatibility in SettingsSchema for spoilerFree", () => {
    const legacy = SettingsSchema.parse({});
    expect(legacy.spoilerFree).toBe(false);

    const enabled = SettingsSchema.parse({ spoilerFree: true });
    expect(enabled.spoilerFree).toBe(true);
  });

  it("masks only unwatched/non-current episodes when spoilerFree is enabled", () => {
    expect(isEpisodeSpoilerMasked(2, { spoilerFree: false, currentEp: 1, watchedUpTo: 1 })).toBe(false);
    expect(isEpisodeSpoilerMasked(1, { spoilerFree: true, currentEp: 1, watchedUpTo: 1 })).toBe(false);
    expect(isEpisodeSpoilerMasked(2, { spoilerFree: true, currentEp: 1, watchedUpTo: 1 })).toBe(true);
    expect(isEpisodeSpoilerMasked(2, { spoilerFree: true, currentEp: 3, watchedUpTo: 3 })).toBe(false);
  });

  it("handles cyclic and contradictory relations without duplicates or infinite loops", () => {
    const cyclic: WatchOrderMediaInput = {
      id: 200,
      title: { english: "Loop Show" },
      seasonYear: 2020,
      relations: {
        edges: [
          { relationType: "SEQUEL", node: { id: 200, type: "ANIME", title: { english: "Self" } } },
          { relationType: "PREQUEL", node: { id: 201, type: "ANIME", seasonYear: 2019, title: { english: "Entry B" } } },
          { relationType: "SEQUEL", node: { id: 201, type: "ANIME", seasonYear: 2019, title: { english: "Entry B Duplicate" } } },
        ],
      },
    };
    for (const mode of ["recommended", "release", "chronological"] as const) {
      const order = buildWatchOrder(cyclic, mode);
      expect(order.map((n) => n.id)).toEqual([201, 200]);
    }
  });
});
