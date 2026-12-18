export const WEB_URL =
  process.env.ZENKAI_WEB_URL ?? "https://zenkai-web.pages.dev/";

export const ALLOWED_ORIGINS = [
  "https://zenkai-web.pages.dev",
  "https://zenkaii.pages.dev",
] as const;

export const API_BASE =
  process.env.ZENKAI_API_BASE ?? "https://zenkaii.pages.dev";

export const API_FALLBACK_BASE =
  process.env.ZENKAI_API_FALLBACK_BASE ?? "https://zenkai-web.pages.dev";

export const DISCORD_APP_ID = process.env.ZENKAI_DISCORD_APP_ID ?? "";
