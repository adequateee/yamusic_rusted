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

export const OutroScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const enter = interpolate(frame, [0, 10], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const platforms = [
    {
      name: "Windows 10 / 11",
      pkg: "yamusic_rusted.exe",
      meta: "~30.3 МБ · Acrylic · SMTC · Трей",
      accent: COLORS.yandex,
    },
    {
      name: "Linux x64 / arm64",
      pkg: "AppImage · .deb · .rpm",
      meta: "MPRIS · Secret Service · AUR",
      accent: COLORS.plusMid,
    },
    {
      name: "Android 8+",
      pkg: "arm64-v8a APK",
      meta: "~9.2 МБ · Общее ядро yamusic-core",
      accent: COLORS.vk,
    },
  ];

  return (
    <AbsoluteFill
      style={{
        opacity: enter,
        padding: "28px 34px 40px",
        fontFamily: FONT_SANS,
        color: COLORS.text,
        display: "flex",
        flexDirection: "column",
        justifyContent: "space-between",
        alignItems: "center",
      }}
    >
      {/* Top */}
      <div style={{ display: "flex", alignItems: "center", gap: 14 }}>
        <Img
          src={staticFile("logo.png")}
          style={{ width: 44, height: 44, borderRadius: 12 }}
        />
        <div>
          <div style={{ fontSize: 23, fontWeight: 800, letterSpacing: -0.4 }}>
            Яндекс Музыка Rusted · Kitsune Edition
          </div>
          <div style={{ fontSize: 13, color: COLORS.textMuted }}>
            Готовые сборки для десктопа и Android в релизах GitHub
          </div>
        </div>
      </div>

      {/* Platform cards */}
      <div
        style={{
          display: "grid",
          gridTemplateColumns: "repeat(3, 1fr)",
          gap: 14,
          width: "100%",
        }}
      >
        {platforms.map((p, idx) => {
          const s = spring({
            frame: frame - (4 + idx * 4),
            fps,
            config: { damping: 14, stiffness: 130 },
          });
          return (
            <div
              key={p.name}
              style={{
                opacity: s,
                transform: `translateY(${interpolate(s, [0, 1], [14, 0])}px)`,
                background: COLORS.surface,
                border: `1px solid ${COLORS.border}`,
                borderTop: `3px solid ${p.accent}`,
                borderRadius: 14,
                padding: "16px 14px",
                display: "flex",
                flexDirection: "column",
                gap: 8,
              }}
            >
              <div style={{ fontSize: 15.5, fontWeight: 800 }}>{p.name}</div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 12,
                  fontWeight: 700,
                  color: p.accent,
                }}
              >
                {p.pkg}
              </div>
              <div style={{ fontSize: 12, color: COLORS.textMuted, lineHeight: 1.35 }}>
                {p.meta}
              </div>
            </div>
          );
        })}
      </div>

      {/* Bottom link */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: 12,
          background: COLORS.surfaceElevated,
          border: `1px solid ${COLORS.borderStrong}`,
          borderRadius: 999,
          padding: "8px 18px",
          fontFamily: FONT_MONO,
          fontSize: 13,
        }}
      >
        <span style={{ color: COLORS.yandex, fontWeight: 700 }}>GPL-3.0</span>
        <span style={{ color: COLORS.textMuted }}>·</span>
        <span style={{ color: COLORS.text }}>github.com/adequateee/yamusic_rusted</span>
      </div>
    </AbsoluteFill>
  );
};
