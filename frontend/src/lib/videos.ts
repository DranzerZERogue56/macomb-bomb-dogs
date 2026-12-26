// Team videos and game film (design §13m). Only YouTube video IDs come back.
import { api } from "#lib/http.ts";

export type Video = {
  id: string;
  youtube_id: string;
  title: string;
  kind: "clip" | "game_film";
  team_id: string;
  team_slug: string;
  team_name: string;
  game_id: string | null;
  home_team: string | null;
  away_team: string | null;
  home_score: number | null;
  away_score: number | null;
  game_starts_at: string | null;
  created_at: string;
};

export async function loadVideos(gameId?: string): Promise<Video[]> {
  const q = gameId ? `?game_id=${encodeURIComponent(gameId)}` : "";
  return (await api<{ videos: Video[] }>("GET", `/api/v1/videos${q}`)).videos;
}
