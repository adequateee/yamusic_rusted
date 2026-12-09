import React from "react";
import { Composition } from "remotion";
import { KitsunePromo } from "./KitsunePromo";

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="KitsunePromo"
      component={KitsunePromo}
      durationInFrames={312}
      fps={24}
      width={720}
      height={405}
    />
  );
};
