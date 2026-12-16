import React from "react";
import { Clapperboard, LayoutGrid, Megaphone, Mic, MonitorPlay, Music2, Palette, Video } from "lucide-react";
import type { RecMode } from "./LoomRecorder";
import type { StageMode, WorkspaceMode } from "./types";

export type ProjectKindId = "ad" | "talking" | "voiceover" | "screen" | "montage" | "carousel" | "style";

export interface ProjectKind {
  id: ProjectKindId;
  title: string;
  description: string;
  icon: React.ReactNode;
  /** Step the project opens on after creation. */
  startStep: WorkspaceMode;
  recorderMode?: RecMode;
  stageMode?: StageMode;
  /** Prefilled into the Director composer so the next step is obvious. */
  starterPrompt?: string;
}

export const PROJECT_KINDS: ProjectKind[] = [
  {
    id: "ad",
    title: "AI ad",
    description: "Drop clips, photos, reviews or a link. The director decides what to use or remake and makes several ad versions with copy.",
    icon: <Megaphone size={18} />,
    startStep: "edit",
    starterPrompt:
      "Make ads for: <what you sell, the offer, who it's for, and your link>. Use the ad-maker skill. My files are in Media.",
  },
  {
    id: "talking",
    title: "Talking video",
    description: "Record or upload yourself on camera. The director cuts retakes, adds captions and motion graphics.",
    icon: <Video size={18} />,
    startStep: "record",
    recorderMode: "webcam",
  },
  {
    id: "voiceover",
    title: "Voiceover video",
    description: "No camera. Record your voice or generate an AI voice, and the director builds every visual.",
    icon: <Mic size={18} />,
    startStep: "record",
    recorderMode: "voice",
  },
  {
    id: "screen",
    title: "Screen recording",
    description: "Tutorials, product demos and walkthroughs with smooth zooms and an optional camera bubble.",
    icon: <MonitorPlay size={18} />,
    startStep: "record",
    recorderMode: "screen-cam",
  },
  {
    id: "montage",
    title: "Music & montage",
    description: "Gym, vlog or music edits. Drop clips and a song and the cuts land on the beat.",
    icon: <Music2 size={18} />,
    startStep: "edit",
    starterPrompt:
      "This is a beat-synced montage. I'll add my clips and a song. Use the gym-beat-sync skill: detect the beat and drop, pick the strongest shots, and cut on the beat.",
  },
  {
    id: "carousel",
    title: "Carousel & thumbnails",
    description: "Image posts for Instagram, LinkedIn and TikTok, plus YouTube thumbnail variants.",
    icon: <LayoutGrid size={18} />,
    startStep: "edit",
    stageMode: "slides",
    starterPrompt:
      "Make a carousel about: <topic>. Use the carousel-deck skill: a hook cover, 5 value slides and a CTA slide.",
  },
  {
    id: "style",
    title: "Start from a style",
    description: "Browse finished looks first, then add your footage, voice or script.",
    icon: <Palette size={18} />,
    startStep: "edit",
  },
];

export function kindById(id?: string | null): ProjectKind | undefined {
  return PROJECT_KINDS.find((k) => k.id === id);
}

export const KindIcon: React.FC<{ kind?: string | null; size?: number }> = ({ kind, size = 16 }) => {
  const k = kindById(kind);
  if (!k) return <Clapperboard size={size} />;
  return React.cloneElement(k.icon as React.ReactElement<{ size?: number }>, { size });
};
