import React from "react";
import {
  AbsoluteFill,
  Img,
  interpolate,
  spring,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { COLORS, FONT_MONO, FONT_SANS } from "../theme";

export const IntroScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const logoScale = spring({
    frame,
    fps,
    config: { damping: 14, stiffness: 130 },
  });
  const titleY = interpolate(
    spring({ frame: frame - 5, fps, config: { damping: 16, stiffness: 120 } }),
    [0, 1],
    [18, 0]
  );
  const titleOpacity = interpolate(frame, [4, 16], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const pillsOpacity = interpolate(frame, [14, 26], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const fadeOut = interpolate(frame, [54, 63], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const pills = [
    { label: "~30.3 МБ .exe", accent: COLORS.yandex },
    { label: "1 процесс · CPU Skia", accent: COLORS.plusMid },
    { label: "Без Chromium и Electron", accent: COLORS.vk },
  ];

  return (
    <AbsoluteFill
      style={{
        opacity: fadeOut,
        justifyContent: "center",
        alignItems: "center",
        fontFamily: FONT_SANS,
        color: COLORS.text,
      }}
    >
      {/* Ambient glows */}
      <div
        style={{
          position: "absolute",
          width: 340,
          height: 340,
          borderRadius: "50%",
          background: `radial-gradient(circle, ${COLORS.yandexGlow} 0%, transparent 70%)`,
          top: -60,
          left: 110,
        }}
      />
      <div
        style={{
          position: "absolute",
          width: 320,
          height: 320,
          borderRadius: "50%",
          background: `radial-gradient(circle, ${COLORS.vkGlow} 0%, transparent 70%)`,
          bottom: -80,
          right: 110,
        }}
      />

      {/* Logos */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: 20,
          transform: `scale(${logoScale})`,
          marginBottom: 20,
        }}
      >
        <Img
          src={staticFile("logo.png")}
          style={{
            width: 72,
            height: 72,
            borderRadius: 18,
            boxShadow: "0 10px 30px rgba(255, 214, 10, 0.25)",
          }}
        />
        <span
          style={{
            fontSize: 28,
            fontWeight: 700,
            color: COLORS.textMuted,
          }}
        >
          +
        </span>
        <Img
          src={staticFile("vk-logo.png")}
          style={{
            width: 72,
            height: 72,
            borderRadius: 18,
            boxShadow: "0 10px 30px rgba(45, 140, 255, 0.28)",
          }}
        />
      </div>

      {/* Title + Version */}
      <div
        style={{
          opacity: titleOpacity,
          transform: `translateY(${titleY}px)`,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: 8,
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: 12,
          }}
        >
          <span
            style={{
              fontSize: 34,
              fontWeight: 800,
              letterSpacing: -0.6,
            }}
          >
            Яндекс Музыка Rusted
          </span>
          <span
            style={{
              fontFamily: FONT_MONO,
              fontSize: 13,
              fontWeight: 700,
              color: "#111114",
              background: COLORS.yandex,
              padding: "4px 10px",
              borderRadius: 999,
            }}
          >
            v1.1.5 · Kitsune
          </span>
        </div>

        <div
          style={{
            fontSize: 17,
            color: COLORS.textMuted,
            fontWeight: 500,
          }}
        >
          Нативный клиент Яндекс Музыки и VK Музыки на Rust + Slint
        </div>
      </div>

      {/* Pills */}
      <div
        style={{
          opacity: pillsOpacity,
          display: "flex",
          gap: 10,
          marginTop: 24,
        }}
      >
        {pills.map((p) => (
          <div
            key={p.label}
            style={{
              display: "flex",
              alignItems: "center",
              gap: 8,
              background: COLORS.surfaceElevated,
              border: `1px solid ${COLORS.border}`,
              borderRadius: 999,
              padding: "7px 14px",
              fontSize: 13,
              fontWeight: 600,
              color: COLORS.text,
            }}
          >
            <span
              style={{
                width: 7,
                height: 7,
                borderRadius: "50%",
                background: p.accent,
              }}
            />
            {p.label}
          </div>
        ))}
      </div>
    </AbsoluteFill>
  );
};
