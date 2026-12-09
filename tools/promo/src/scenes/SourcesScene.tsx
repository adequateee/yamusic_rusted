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

export const SourcesScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const enter = interpolate(frame, [0, 10], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const exit = interpolate(frame, [58, 67], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Switch from Yandex -> VK around frame 24
  const vkProgress = spring({
    frame: frame - 24,
    fps,
    config: { damping: 16, stiffness: 110 },
  });
  const isVk = vkProgress > 0.5;
  const accent = isVk ? COLORS.vk : COLORS.yandex;

  const features = [
    { title: "VK Микс и «Обзор»", sub: "Бесконечный поток + история поиска" },
    { title: "QR-вход VK ID + OTP", sub: "Без встроенного браузера и WebView2" },
    { title: "Скачивание треков", sub: "Яндекс (FLAC/MP3) и VK (MP3 ID3 / AAC)" },
    { title: "Автодобор обложек", sub: "Яндекс -> Deezer -> iTunes (кэш 5000)" },
  ];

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
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
        }}
      >
        <div>
          <div style={{ fontSize: 24, fontWeight: 800, letterSpacing: -0.4 }}>
            Два источника в одном окне
          </div>
          <div style={{ fontSize: 13.5, color: COLORS.textMuted, marginTop: 2 }}>
            Мгновенное переключение между Яндекс Музыкой и VK Музыкой
          </div>
        </div>
        <div
          style={{
            fontFamily: FONT_MONO,
            fontSize: 12,
            fontWeight: 700,
            padding: "5px 12px",
            borderRadius: 999,
            background: isVk ? "rgba(45,140,255,0.18)" : "rgba(255,214,10,0.16)",
            border: `1px solid ${accent}`,
            color: accent,
          }}
        >
          {isVk ? "РЕЖИМ: VK МУЗЫКА" : "РЕЖИМ: ЯНДЕКС МУЗЫКА"}
        </div>
      </div>

      {/* Main split */}
      <div style={{ display: "flex", gap: 18, flex: 1, minHeight: 0 }}>
        {/* Left mini app sidebar mockup */}
        <div
          style={{
            width: 245,
            background: COLORS.surface,
            border: `1px solid ${COLORS.border}`,
            borderRadius: 16,
            padding: 14,
            display: "flex",
            flexDirection: "column",
            justifyContent: "space-between",
            boxShadow: isVk
              ? "0 0 32px rgba(45,140,255,0.16)"
              : "0 0 32px rgba(255,214,10,0.12)",
          }}
        >
          <div>
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: 10,
                marginBottom: 14,
              }}
            >
              <Img
                src={staticFile(isVk ? "vk-logo.png" : "logo.png")}
                style={{ width: 28, height: 28, borderRadius: 8 }}
              />
              <span style={{ fontSize: 14, fontWeight: 700 }}>
                {isVk ? "VK Музыка" : "Яндекс Музыка"}
              </span>
            </div>

            {(isVk
              ? ["VK Микс", "Обзор и поиск", "Мне нравится", "Плейлисты VK"]
              : ["Моя волна", "Для вас и Тренды", "Коллекция", "Книги и подкасты"]
            ).map((item, idx) => (
              <div
                key={item}
                style={{
                  padding: "7px 10px",
                  borderRadius: 9,
                  fontSize: 13,
                  fontWeight: idx === 0 ? 700 : 500,
                  background:
                    idx === 0
                      ? isVk
                        ? "rgba(45,140,255,0.22)"
                        : "rgba(255,214,10,0.18)"
                      : "transparent",
                  color: idx === 0 ? accent : COLORS.textMuted,
                  marginBottom: 4,
                }}
              >
                {item}
              </div>
            ))}
          </div>

          {/* Animated Yandex / VK Switcher */}
          <div
            style={{
              background: "#0d0d10",
              border: `1px solid ${COLORS.border}`,
              borderRadius: 12,
              padding: 4,
              position: "relative",
              display: "flex",
            }}
          >
            <div
              style={{
                position: "absolute",
                top: 4,
                bottom: 4,
                left: interpolate(vkProgress, [0, 1], [4, 108]),
                width: 103,
                borderRadius: 8,
                background: isVk ? COLORS.vk : COLORS.yandex,
              }}
            />
            <div
              style={{
                flex: 1,
                textAlign: "center",
                padding: "6px 0",
                fontSize: 12.5,
                fontWeight: 700,
                position: "relative",
                zIndex: 1,
                color: !isVk ? "#111114" : COLORS.textMuted,
              }}
            >
              Яндекс
            </div>
            <div
              style={{
                flex: 1,
                textAlign: "center",
                padding: "6px 0",
                fontSize: 12.5,
                fontWeight: 700,
                position: "relative",
                zIndex: 1,
                color: isVk ? "#ffffff" : COLORS.textMuted,
              }}
            >
              VK
            </div>
          </div>
        </div>

        {/* Right feature cards */}
        <div
          style={{
            flex: 1,
            display: "grid",
            gridTemplateColumns: "1fr 1fr",
            gap: 12,
          }}
        >
          {features.map((f, i) => {
            const cardAppear = spring({
              frame: frame - (6 + i * 4),
              fps,
              config: { damping: 16, stiffness: 120 },
            });
            return (
              <div
                key={f.title}
                style={{
                  background: COLORS.surface,
                  border: `1px solid ${COLORS.border}`,
                  borderRadius: 14,
                  padding: "14px 16px",
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "center",
                  opacity: cardAppear,
                  transform: `translateY(${interpolate(cardAppear, [0, 1], [10, 0])}px)`,
                }}
              >
                <div
                  style={{
                    fontSize: 14.5,
                    fontWeight: 700,
                    color: COLORS.text,
                    marginBottom: 4,
                  }}
                >
                  {f.title}
                </div>
                <div
                  style={{
                    fontSize: 12.5,
                    color: COLORS.textMuted,
                    lineHeight: 1.35,
                  }}
                >
                  {f.sub}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </AbsoluteFill>
  );
};
