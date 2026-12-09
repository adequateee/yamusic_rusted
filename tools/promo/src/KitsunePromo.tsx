import React from "react";
import { AbsoluteFill, Sequence, useCurrentFrame, useVideoConfig } from "remotion";
import { COLORS, FONT_MONO } from "./theme";
import { IntroScene } from "./scenes/IntroScene";
import { SourcesScene } from "./scenes/SourcesScene";
import { StemsScene } from "./scenes/StemsScene";
import { AnalyzerScene } from "./scenes/AnalyzerScene";
import { OutroScene } from "./scenes/OutroScene";

const STEPS = [
  { label: "Kitsune", start: 0, end: 64 },
  { label: "Яндекс + VK", start: 60, end: 128 },
  { label: "6 стемов", start: 124, end: 200 },
  { label: "DSP & Текст", start: 196, end: 258 },
  { label: "Сборки", start: 254, end: 312 },
];

export const KitsunePromo: React.FC = () => {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  const progress = Math.min(1, frame / Math.max(1, durationInFrames - 1));

  return (
    <AbsoluteFill
      style={{
        background: `linear-gradient(145deg, ${COLORS.bg} 0%, #101016 100%)`,
        overflow: "hidden",
      }}
    >
      <Sequence from={0} durationInFrames={64}>
        <IntroScene />
      </Sequence>
      <Sequence from={60} durationInFrames={68}>
        <SourcesScene />
      </Sequence>
      <Sequence from={124} durationInFrames={76}>
        <StemsScene />
      </Sequence>
      <Sequence from={196} durationInFrames={62}>
        <AnalyzerScene />
      </Sequence>
      <Sequence from={254} durationInFrames={58}>
        <OutroScene />
      </Sequence>

      {/* Bottom progress & chapter bar */}
      <div
        style={{
          position: "absolute",
          left: 34,
          right: 34,
          bottom: 12,
          display: "flex",
          alignItems: "center",
          gap: 12,
        }}
      >
        <div style={{ display: "flex", gap: 10 }}>
          {STEPS.map((s) => {
            const active = frame >= s.start && frame < s.end;
            return (
              <span
                key={s.label}
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 10,
                  fontWeight: active ? 700 : 500,
                  color: active ? COLORS.yandex : "rgba(255,255,255,0.35)",
                }}
              >
                {s.label}
              </span>
            );
          })}
        </div>
        <div
          style={{
            flex: 1,
            height: 3,
            borderRadius: 99,
            background: "rgba(255,255,255,0.1)",
            overflow: "hidden",
          }}
        >
          <div
            style={{
              width: `${progress * 100}%`,
              height: "100%",
              background:
                "linear-gradient(90deg, #ffd60a 0%, #ff5c4d 45%, #8341ef 75%, #2d8cff 100%)",
            }}
          />
        </div>
      </div>
    </AbsoluteFill>
  );
};
