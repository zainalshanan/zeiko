import React, { useState } from "react";
import { AlertTriangle, ArrowRight, Bot, Clapperboard, Mic, Scissors, Sparkles, Wand2 } from "lucide-react";
import type { CliAgent, EnvTool } from "./types";
import { SetupPanel } from "./SetupPanel";

interface OnboardingProps {
  apiBase: string;
  agents: CliAgent[];
  defaultAgent: string;
  onChangeDefaultAgent: (id: string) => void;
  doctor: Record<string, EnvTool>;
  onRecheck: () => Promise<void>;
  onFinish: (next: "new-project" | "close") => void;
}

const STEPS = ["welcome", "ai", "system"] as const;

export const Onboarding: React.FC<OnboardingProps> = ({
  apiBase,
  agents,
  defaultAgent,
  onChangeDefaultAgent,
  doctor,
  onRecheck,
  onFinish,
}) => {
  const [step, setStep] = useState(0);
  const [checking, setChecking] = useState(false);
  const installed = agents.filter((a) => a.available);
  const current = STEPS[step];

  const recheck = async () => {
    setChecking(true);
    try {
      await onRecheck();
    } finally {
      setChecking(false);
    }
  };

  return (
    <div className="modal-backdrop">
      <div className="dialog onboarding" role="dialog" aria-modal="true" aria-label="Welcome to Cutroom">
        <div className="onboarding-steps" aria-hidden="true">
          {STEPS.map((s, i) => <span key={s} className={i <= step ? "done" : ""} />)}
        </div>

        {current === "welcome" && (
          <>
            <div className="dialog-body">
              <div className="onboarding-hero">
                <span className="logo-mark"><Scissors size={22} strokeWidth={2.2} /></span>
                <div>
                  <h2 className="dialog-title" style={{ fontSize: 22 }}>Welcome to Cutroom</h2>
                  <p className="dialog-sub" style={{ fontSize: 14 }}>
                    Turn raw footage, a voice note or a script into a finished video, with an AI director that edits
                    alongside you.
                  </p>
                </div>
              </div>
              <div className="onboarding-points">
                <div className="onboarding-point"><Clapperboard size={16} /><div><strong>Record or upload</strong>Camera, screen, voice only, or files you already have.</div></div>
                <div className="onboarding-point"><Bot size={16} /><div><strong>Direct with AI</strong>Ask for an edit in plain words. It cuts, captions and animates.</div></div>
                <div className="onboarding-point"><Wand2 size={16} /><div><strong>Fine-tune by hand</strong>Every change shows on the timeline and can be undone.</div></div>
                <div className="onboarding-point"><Sparkles size={16} /><div><strong>Export anywhere</strong>Vertical, landscape, carousels and thumbnails.</div></div>
              </div>
            </div>
            <div className="dialog-foot">
              <button type="button" className="btn ghost" onClick={() => onFinish("close")}>Skip setup</button>
              <span className="spacer" />
              <button type="button" className="btn primary" onClick={() => setStep(1)}>
                Get started <ArrowRight size={15} />
              </button>
            </div>
          </>
        )}

        {current === "ai" && (
          <>
            <div className="dialog-head">
              <div>
                <h2 className="dialog-title">Choose your AI director</h2>
                <p className="dialog-sub">
                  Cutroom works with the AI agent you already use. It runs on your computer and uses your existing plan, with no
                  API keys needed.
                </p>
              </div>
            </div>
            <div className="dialog-body">
              {installed.length === 0 ? (
                <>
                  <div className="callout warn"><AlertTriangle size={14} /> No AI agent found yet. Install the one you have a plan for, then sign in once in the terminal that opens.</div>
                  <SetupPanel apiBase={apiBase} group="agents" onChanged={recheck} hideInstallAll />
                </>
              ) : (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  {agents.map((a) => (
                    <button
                      key={a.id}
                      type="button"
                      disabled={!a.available}
                      className={`radio-card ${defaultAgent === a.id && a.available ? "selected" : ""}`}
                      onClick={() => onChangeDefaultAgent(a.id)}
                    >
                      <span className="radio-dot" />
                      <span style={{ flex: 1 }}>
                        <span className="radio-title">{a.label}</span>
                        <span className="radio-sub" style={{ display: "block" }}>
                          {!a.available
                            ? "Not installed. You can add it later in Settings."
                            : a.signed_in === true
                              ? `Signed in${a.account_label ? ` · ${a.account_label}` : ""}`
                              : a.signed_in === false
                                ? "Installed · sign in needed in Settings"
                                : `Installed · ${a.auth_model ?? "uses your plan"}`}
                        </span>
                      </span>
                    </button>
                  ))}
                  <span className="field-hint">You can switch at any time from the director's model menu.</span>
                </div>
              )}
            </div>
            <div className="dialog-foot">
              <button type="button" className="btn ghost" onClick={() => setStep(0)}>Back</button>
              <span className="spacer" />
              <button type="button" className="btn primary" onClick={() => setStep(2)}>
                Continue <ArrowRight size={15} />
              </button>
            </div>
          </>
        )}

        {current === "system" && (
          <>
            <div className="dialog-head">
              <div>
                <h2 className="dialog-title">Check your setup</h2>
                <p className="dialog-sub">Video is rendered on your computer. Install what's missing with one click; it takes a few minutes.</p>
              </div>
            </div>
            <div className="dialog-body">
              <SetupPanel apiBase={apiBase} group="tools" onChanged={onRecheck} />
              <div className="onboarding-point" style={{ alignItems: "center" }}>
                <Mic size={16} />
                <div>
                  <strong>Tip: you don't need a camera</strong>
                  Start a Voiceover video and the director builds every visual around your voice.
                </div>
              </div>
            </div>
            <div className="dialog-foot">
              <button type="button" className="btn ghost" onClick={() => setStep(1)}>Back</button>
              <span className="spacer" />
              <button type="button" className="btn primary" onClick={() => onFinish("new-project")}>
                Create your first project <ArrowRight size={15} />
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
};
