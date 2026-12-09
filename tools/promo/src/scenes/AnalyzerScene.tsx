import React from "react";
import {
  AbsoluteFill,
  interpolate,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { COLORS, FONT_MONO, FONT_SANS } from "../theme";

const NOTES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
// A minor chord peaks on A (9), C (0), E (4)
const CHROMA = [0.84, 0.2, 0.42, 0.18, 0.78, 0.46, 0.22, 0.52, 0.24, 0.96, 0.21, 0.36];

export const AnalyzerScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const enter = interpolate(frame, [0, 10], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const exit = interpolate(frame, [52, 61], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Animated text selection highlight width (0 -> 100%)
  const selProgress = interpolate(frame, [14, 34], [0, 100], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const copyToast = spring({
    frame: frame - 35,
    fps,
    config: { damping: 14, stiffness: 150 },
  });

  return (
    <AbsoluteFill
      style={{
        opacity: enter * exit,
        padding: "28px 34px 40px",
        fontFamily: FONT_SANS,
        color: COLORS.text,
        display: "flex",
        flexDirection: "column",
        gap: 16,
      }}
    >
      {/* Header */}
      <div>
        <div style={{ fontSize: 24, fontWeight: 800, letterSpacing: -0.4 }}>
          Анализ аудио и нативное выделение текста
        </div>
        <div style={{ fontSize: 13.5, color: COLORS.textMuted, marginTop: 2 }}>
          Локальный DSP-анализ без облака + копирование текста и обложек во всём окне
        </div>
      </div>

      {/* Two Cards */}
      <div style={{ display: "flex", gap: 16, flex: 1 }}>
        {/* Left: DSP Analyzer */}
        <div
          style={{
            flex: 1.25,
            background: COLORS.surface,
            border: `1px solid ${COLORS.border}`,
            borderRadius: 16,
            padding: 18,
            display: "flex",
            flexDirection: "column",
            justifyContent: "space-between",
          }}
        >
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <span style={{ fontSize: 15, fontWeight: 700 }}>Анализ аудио</span>
            <span
              style={{
                fontFamily: FONT_MONO,
                fontSize: 11,
                fontWeight: 700,
                padding: "3px 8px",
                borderRadius: 6,
                background: "rgba(255,214,10,0.16)",
                color: COLORS.yandex,
                border: `1px solid rgba(255,214,10,0.4)`,
              }}
            >
              FLAC · 44.1 kHz
            </span>
          </div>

          <div style={{ display: "flex", gap: 12, marginTop: 10 }}>
            <div
              style={{
                flex: 1,
                background: COLORS.surfaceElevated,
                borderRadius: 12,
                padding: "10px 12px",
                border: `1px solid ${COLORS.border}`,
              }}
            >
              <div style={{ fontSize: 11, color: COLORS.textMuted }}>ТЕМП (DWT D4)</div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 24,
                  fontWeight: 800,
                  color: COLORS.yandex,
                  marginTop: 2,
                }}
              >
                128 BPM
              </div>
            </div>
            <div
              style={{
                flex: 1.3,
                background: COLORS.surfaceElevated,
                borderRadius: 12,
                padding: "10px 12px",
                border: `1px solid ${COLORS.border}`,
              }}
            >
              <div style={{ fontSize: 11, color: COLORS.textMuted }}>ТОНАЛЬНОСТЬ</div>
              <div
                style={{
                  fontSize: 20,
                  fontWeight: 800,
                  color: COLORS.text,
                  marginTop: 4,
                }}
              >
                Ля минор (Am)
              </div>
            </div>
          </div>

          {/* 12-bin chromagram */}
          <div style={{ marginTop: 12 }}>
            <div
              style={{
                fontSize: 11,
                color: COLORS.textMuted,
                marginBottom: 8,
                display: "flex",
                justifyContent: "space-between",
              }}
            >
              <span>ХРОМАГРАММА (12 ПОЛУТОНОВ)</span>
              <span style={{ fontFamily: FONT_MONO }}>Krumhansl-Schmuckler</span>
            </div>
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(12, 1fr)",
                gap: 5,
                alignItems: "end",
                height: 76,
              }}
            >
              {NOTES.map((note, idx) => {
                const isPeak = idx === 0 || idx === 4 || idx === 9;
                const wobble = 0.9 + 0.1 * Math.sin(frame * 0.25 + idx);
                const h = Math.round(
                  spring({
                    frame: frame - idx,
                    fps,
                    config: { damping: 14, stiffness: 120 },
                  }) *
                    CHROMA[idx] *
                    wobble *
                    56
                );
                return (
                  <div
                    key={note}
                    style={{
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "center",
                      gap: 4,
                    }}
                  >
                    <div
                      style={{
                        width: "100%",
                        height: Math.max(4, h),
                        borderRadius: 4,
                        background: isPeak
                          ? "linear-gradient(180deg, #ffd60a 0%, #ff5c4d 100%)"
                          : "#2e2e38",
                      }}
                    />
                    <span
                      style={{
                        fontFamily: FONT_MONO,
                        fontSize: 10,
                        fontWeight: isPeak ? 800 : 500,
                        color: isPeak ? COLORS.yandex : COLORS.textMuted,
                      }}
                    >
                      {note}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        </div>

        {/* Right: Native Text Selection & Image Copy */}
        <div
          style={{
            flex: 1,
            background: COLORS.surface,
            border: `1px solid ${COLORS.border}`,
            borderRadius: 16,
            padding: 18,
            display: "flex",
            flexDirection: "column",
            justifyContent: "space-between",
          }}
        >
          <div style={{ fontSize: 15, fontWeight: 700 }}>
            Выделение текста и обложек
          </div>

          <div
            style={{
              background: COLORS.surfaceElevated,
              border: `1px solid ${COLORS.border}`,
              borderRadius: 12,
              padding: 14,
              position: "relative",
            }}
          >
            <div style={{ fontSize: 11.5, color: COLORS.textMuted, marginBottom: 6 }}>
              Название трека / текст песни
            </div>
            <div
              style={{
                position: "relative",
                display: "inline-block",
                fontSize: 15,
                fontWeight: 700,
                padding: "2px 4px",
              }}
            >
              <div
                style={{
                  position: "absolute",
                  top: 0,
                  left: 0,
                  bottom: 0,
                  width: `${selProgress}%`,
                  background: "rgba(45, 140, 255, 0.38)",
                  borderRadius: 4,
                }}
              />
              <span style={{ position: "relative", zIndex: 1 }}>
                Kitsune Night - Synthwave Mix
              </span>
            </div>

            <div
              style={{
                marginTop: 12,
                display: "flex",
                alignItems: "center",
                gap: 8,
                opacity: copyToast,
                transform: `translateY(${interpolate(copyToast, [0, 1], [6, 0])}px)`,
              }}
            >
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 11.5,
                  fontWeight: 700,
                  padding: "4px 8px",
                  borderRadius: 6,
                  background: COLORS.vk,
                  color: "#ffffff",
                }}
              >
                Ctrl+C
              </span>
              <span style={{ fontSize: 12.5, color: COLORS.green, fontWeight: 600 }}>
                Скопировано (RU/EN раскладка)
              </span>
            </div>
          </div>

          <div
            style={{
              fontSize: 12,
              color: COLORS.textMuted,
              lineHeight: 1.45,
            }}
          >
            ПКМ по тексту - «Копировать», ПКМ по обложке - «Скопировать изображение».
            Патчи Slint 1.19.1 подключены через <span style={{ fontFamily: FONT_MONO, color: COLORS.text }}>yamusic-slint-patch</span>.
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
