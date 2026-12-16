export interface WorkerRequest {
  job_id: string;
  stage: string;
  provider: string;
  project_dir: string;
  cache_key: string;
  payload: Record<string, unknown>;
}

export interface WorkerResponse {
  ok: boolean;
  job_id: string;
  provider: string;
  outputs: Record<string, unknown>;
  warnings: string[];
  error?: string;
}

export interface BrandConfig {
  name: string;
  palette: {
    background: string;
    surface: string;
    primary: string;
    accent: string;
    text: string;
    muted: string;
    danger: string;
  };
  typography: {
    display_font: string;
    body_font: string;
    mono_font: string;
  };
  motion: {
    default_easing: string;
    transition_ms: number;
  };
}

export interface StoryboardScene {
  id: string;
  title: string;
  kind: string;
  animator?: string;
  start_ms: number;
  duration_ms: number;
  prompt: string;
  sfx_cue?: string;
}
