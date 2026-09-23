import { useEffect } from "react";
import Animated, { Easing, useAnimatedStyle, useSharedValue, withRepeat, withTiming, cancelAnimation } from "react-native-reanimated";
import { SvgXml } from "react-native-svg";
import { useTheme } from "@/theme/theme";
import { ICONS, type IconId } from "./icons.generated";

type Props = { id: IconId; size?: number; width?: number; height?: number; color?: string };

/** A sprite icon from the design. `d-run` spins, as its SMIL animation does in the design. */
export function Icon({ id, size = 20, width, height, color }: Props) {
  const { c } = useTheme();
  const icon = ICONS[id];
  const w = width ?? size,
    h = height ?? size;
  const xml = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${icon.viewBox}">${icon.body.replace(/__SURFACE__/g, c.surface)}</svg>`;
  if (id === "d-run") return <Spinning size={w} color={color ?? c.fg} />;
  return <SvgXml xml={xml} width={w} height={h} color={color ?? c.fg} />;
}

const RING = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7" opacity=".3"/></svg>`;
const ARC = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 3.5a8.5 8.5 0 0 1 8.5 8.5" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/></svg>`;

function Spinning({ size, color }: { size: number; color: string }) {
  const r = useSharedValue(0);
  useEffect(() => {
    r.set(withRepeat(withTiming(360, { duration: 1000, easing: Easing.linear }), -1));
    return () => cancelAnimation(r);
  }, [r]);
  const spin = useAnimatedStyle(() => ({ transform: [{ rotate: `${r.value}deg` }] }));
  return (
    <Animated.View style={{ width: size, height: size }}>
      <SvgXml xml={RING} width={size} height={size} color={color} style={{ position: "absolute" }} />
      <Animated.View style={[{ width: size, height: size }, spin]}>
        <SvgXml xml={ARC} width={size} height={size} color={color} />
      </Animated.View>
    </Animated.View>
  );
}

export type { IconId };
