import React from "react";
import {
  AbsoluteFill,
  interpolate,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { COLORS, FONT_MONO, FONT_SANS } from "../theme";

const STEMS = [
  { name: "Вокал", color: "#ff5c4d", base: 0.85 },
  { name: "Ударные", color: "#ffd60a", base: 0.78 },
  { name: "Бас", color: "#eb469f", base: 0.72 },
  { name: "Гитара", color: "#8341ef", base: 0.66 },
  { name: "Пианино", color: "#3f68f9", base: 0.58 },
  { name: "Остальное", color: "#34d399", base: 0.52 },
];

const PRESETS = ["All", "Karaoke", "Acapella", "No Drums"] as const;

export const StemsScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const enter = interpolate(frame, [0, 10], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const exit = interpolate(frame, [66, 75], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Cycle presets: 0..24 All, 24..48 Karaoke (vocals muted), 48..76 Acapella (vocals solo)
  const activePreset = frame < 24 ? 0 : frame < 48 ? 1 : 2;

  return (
    <AbsoluteFill
      style={{
        opacity: enter * exit,
        padding: "22px 34px 36px",
        fontFamily: FONT_SANS,
        color: COLORS.text,
        display: "flex",
        flexDirection: "column",
        gap: 11,
      }}
    >
      {/* Header */}
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          gap: 12,
        }}
      >
        <div style={{ minWidth: 0 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <span
              style={{
                fontSize: 22,
                fontWeight: 800,
                letterSpacing: -0.4,
                whiteSpace: "nowrap",
              }}
            >
              Разделение на 6 стемов
            </span>
            <span
              style={{
                fontFamily: FONT_MONO,
                fontSize: 11,
                fontWeight: 700,
                padding: "3px 8px",
                borderRadius: 999,
                whiteSpace: "nowrap",
                background:
                  "linear-gradient(90deg, #ff5c4d 0%, #eb469f 50%, #8341ef 100%)",
                color: "#ffffff",
              }}
            >
              HTDemucs 6s
            </span>
          </div>
          <div style={{ fontSize: 12.5, color: COLORS.textMuted, marginTop: 2 }}>
            Живой 6-канальный микшер в реальном времени и экспорт в WAV
          </div>
        </div>

        {/* Presets */}
        <div style={{ display: "flex", gap: 5, flexShrink: 0 }}>
          {PRESETS.map((p, idx) => {
            const selected = idx === activePreset;
            return (
              <div
                key={p}
                style={{
                  fontSize: 11.5,
                  fontWeight: 700,
                  padding: "5px 9px",
                  borderRadius: 8,
                  whiteSpace: "nowrap",
                  background: selected ? COLORS.yandex : COLORS.surfaceElevated,
                  color: selected ? "#111114" : COLORS.textMuted,
                  border: `1px solid ${selected ? COLORS.yandex : COLORS.border}`,
                }}
              >
                {p}
              </div>
            );
          })}
        </div>
      </div>

      {/* 6-Channel Mixer */}
      <div
        style={{
          flex: 1,
          minHeight: 0,
          background: COLORS.surface,
          border: `1px solid ${COLORS.border}`,
          borderRadius: 16,
          padding: "14px 16px",
          display: "grid",
          gridTemplateColumns: "repeat(6, 1fr)",
          gap: 10,
        }}
      >
        {STEMS.map((stem, i) => {
          const isMuted = activePreset === 1 && i === 0;
          const isSolo = activePreset === 2 && i === 0;
          const isSilenced = isMuted || (activePreset === 2 && i !== 0);

          const wave =
            0.72 + 0.28 * Math.sin(frame * 0.35 + i * 1.35) * Math.cos(frame * 0.17 + i);
          const targetLevel = isSilenced ? 0.05 : stem.base * wave;
          const barHeight = Math.max(6, Math.round(targetLevel * 92));

          const appear = spring({
            frame: frame - i * 2,
            fps,
            config: { damping: 16, stiffness: 130 },
          });

          return (
            <div
              key={stem.name}
              style={{
                opacity: appear,
                background: COLORS.surfaceElevated,
                border: `1px solid ${isSolo ? stem.color : COLORS.border}`,
                borderRadius: 12,
                padding: "10px 6px",
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "space-between",
              }}
            >
              {/* Meter */}
              <div
                style={{
                  width: 18,
                  height: 94,
                  background: "#0d0d10",
                  borderRadius: 9,
                  display: "flex",
                  alignItems: "flex-end",
                  padding: 3,
                  overflow: "hidden",
                }}
              >
                <div
                  style={{
                    width: "100%",
                    height: barHeight,
                    borderRadius: 6,
                    background: isSilenced ? "#33333b" : stem.color,
                  }}
                />
              </div>

              {/* Solo / Mute */}
              <div style={{ display: "flex", gap: 5, marginTop: 6 }}>
                <div
                  style={{
                    width: 24,
                    height: 19,
                    borderRadius: 5,
                    fontSize: 10.5,
                    fontWeight: 800,
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    background: isSolo ? COLORS.yandex : "#121216",
                    color: isSolo ? "#111114" : COLORS.textMuted,
                    border: `1px solid ${COLORS.border}`,
                  }}
                >
                  S
                </div>
                <div
                  style={{
                    width: 24,
                    height: 19,
                    borderRadius: 5,
                    fontSize: 10.5,
                    fontWeight: 800,
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    background: isMuted ? COLORS.red : "#121216",
                    color: isMuted ? "#111114" : COLORS.textMuted,
                    border: `1px solid ${COLORS.border}`,
                  }}
                >
                  M
                </div>
              </div>

              {/* Label */}
              <div
                style={{
                  fontSize: 11.5,
                  fontWeight: 700,
                  color: isSilenced ? COLORS.textMuted : COLORS.text,
                  marginTop: 4,
                }}
              >
                {stem.name}
              </div>
            </div>
          );
        })}
      </div>

      {/* Footer info strip */}
      <div style={{ display: "flex", gap: 8, justifyContent: "space-between" }}>
        {[
          "DirectML GPU (Windows) / CPU (Linux)",
          "ONNX FP16 · 59 МБ · SHA-256",
          "Экспорт стемов в WAV",
        ].map((txt) => (
          <div
            key={txt}
            style={{
              fontFamily: FONT_MONO,
              fontSize: 10.5,
              whiteSpace: "nowrap",
              color: COLORS.textMuted,
              background: COLORS.surface,
              border: `1px solid ${COLORS.border}`,
              borderRadius: 8,
              padding: "5px 10px",
            }}
          >
            {txt}
          </div>
        ))}
      </div>
    </AbsoluteFill>
  );
};
