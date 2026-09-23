// The design's frosted bars (backdrop-filter: saturate(1.8) blur(20px)).
// iOS blurs whatever is behind a BlurView. Android (expo-blur 57) can only blur a BlurTargetView it is
// pointed at, so each Screen wraps its content in one and registers it while focused; the tab bar and
// the toast then blur the focused screen, and a screen's own nav bar blurs its own content.
//
// Constraint that comes with it: inside a BlurTargetView, a view that rounds and clips its children
// (borderRadius + overflow: "hidden") with NO border renders its children blank on Android, because
// that combination takes the outline-clip path. Give such views a transparent hairline border
// (as kit Group does); the visible result is identical and the canvas clip path is used instead.
import { BlurTargetView, BlurView } from "expo-blur";
import { createContext, useCallback, useContext, useState, type ReactNode, type RefObject } from "react";
import { Platform, StyleSheet, View, type StyleProp, type ViewStyle } from "react-native";
import { useTheme } from "@/theme/theme";

type Target = RefObject<View | null>;
const Ctx = createContext<{ target: Target | null; setTarget: (t: Target | null) => void }>({ target: null, setTarget: () => {} });

export function FrostProvider({ children }: { children: ReactNode }) {
  const [target, set] = useState<Target | null>(null);
  const setTarget = useCallback((t: Target | null) => set(() => t), []);
  return <Ctx.Provider value={{ target, setTarget }}>{children}</Ctx.Provider>;
}

export const useFrostTarget = () => useContext(Ctx);

/** Content a Frost can blur on Android; a plain View elsewhere. */
export function FrostTarget({ targetRef, style, children }: { targetRef: Target; style?: StyleProp<ViewStyle>; children: ReactNode }) {
  if (Platform.OS !== "android") return <View style={style}>{children}</View>;
  return (
    <BlurTargetView ref={targetRef} style={style}>
      {children}
    </BlurTargetView>
  );
}

/** A frosted fill: blur plus the design's --bar tint. `target` defaults to the focused screen. */
export function Frost({ intensity = 40, target, tint: overlay, style }: { intensity?: number; target?: Target | null; tint?: string | null; style?: StyleProp<ViewStyle> }) {
  const { c, scheme } = useTheme();
  const { target: focused } = useFrostTarget();
  const t = target === undefined ? focused : target;
  return (
    <View style={[StyleSheet.absoluteFill, style]} pointerEvents="none">
      <BlurView
        intensity={intensity}
        tint={scheme}
        // Android 12+ blurs with RenderNode; older versions fall back to the tint alone rather than RenderScript
        blurMethod={Platform.OS === "android" && t ? "dimezisBlurViewSdk31Plus" : "none"}
        blurTarget={Platform.OS === "android" && t ? t : undefined}
        style={StyleSheet.absoluteFill}
      />
      {overlay === null ? null : <View style={[StyleSheet.absoluteFill, { backgroundColor: overlay ?? c.bar }]} />}
    </View>
  );
}
