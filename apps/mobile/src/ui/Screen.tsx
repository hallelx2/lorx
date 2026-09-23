// A screen from the design: .view + .nav (large title that collapses into the bar) + optional .dock.
import { LinearGradient } from "expo-linear-gradient";
import { useFocusEffect, useRouter } from "expo-router";
import type React from "react";
import { useCallback, useRef, useState, type ReactNode } from "react";
import { RefreshControl, StyleSheet, View, type ScrollViewProps } from "react-native";
import Animated, { interpolate, LinearTransition, useAnimatedScrollHandler, useAnimatedStyle, useSharedValue, withTiming, type SharedValue } from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useTheme } from "@/theme/theme";
import { Frost, FrostTarget, useFrostTarget } from "./Frost";
import { Icon, type IconId } from "./Icon";
import { Press, tap } from "./kit";
import { T } from "./T";

export const NAV_H = 44;
export const TABBAR_H = 50;

type Props = {
  title: string;
  /** Large title (the default) or an inline title only, like pages without .large. */
  large?: boolean;
  /** Text under the large title (.large p). */
  subtitle?: ReactNode;
  left?: ReactNode;
  right?: ReactNode;
  /** Show a back button labelled like iOS; `true` uses no label. */
  back?: string | true;
  tabs?: boolean;
  dock?: ReactNode;
  onRefresh?: () => Promise<void> | void;
  children: ReactNode;
  scrollProps?: ScrollViewProps;
  /** Rendered over everything (sheets). */
  overlay?: ReactNode;
  scrollY?: SharedValue<number>;
  /** A bar under the large title that scrolls up with it, then sticks under the nav bar (Search's .sbar). */
  stickyBar?: ReactNode;
  /** Search focus: the nav bar and large title slide away and the sticky bar moves to the top. */
  focus?: boolean;
  /** Replaces the large title block (e.g. the repository header), still collapsing into the inline title. */
  largeContent?: ReactNode;
  /** Set the inline title in Geist Mono (repository names). */
  titleMono?: boolean;
  /** Lets the screen scroll itself, e.g. to a linked line. */
  scrollRef?: React.RefObject<Animated.ScrollView | null>;
};

export function Screen({ title, large = true, subtitle, left, right, back, tabs, dock, onRefresh, children, scrollProps, overlay, scrollY, stickyBar, focus, largeContent, titleMono, scrollRef }: Props) {
  const { c } = useTheme();
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const own = useSharedValue(0);
  const y = scrollY ?? own;
  const [largeH, setLargeH] = useState(56);
  const [refreshing, setRefreshing] = useState(false);
  // what the tab bar and toast frost on Android while this screen is in front
  const frostRef = useRef<View>(null);
  const { setTarget } = useFrostTarget();
  useFocusEffect(
    useCallback(() => {
      setTarget(frostRef);
    }, [setTarget]),
  );

  const onScroll = useAnimatedScrollHandler((e) => {
    y.set(e.contentOffset.y);
  });
  // stuck: past the large title (design: scrollTop > max(24, large.offsetHeight - 6)), or past 2px without one
  const threshold = large ? Math.max(24, largeH - 6) : 2;
  const barStyle = useAnimatedStyle(() => ({ opacity: interpolate(y.value, [threshold - 8, threshold], [0, 1], "clamp") }));
  // the sticky bar rides the content until it reaches the nav bar, then stays there
  const showLarge = large && !focus;
  const stickAt = showLarge ? largeH : 0;
  const stickyStyle = useAnimatedStyle(() => ({ transform: [{ translateY: Math.max(0, y.value - stickAt) }] }));
  const navStyle = useAnimatedStyle(() => ({ opacity: withTiming(focus ? 0 : 1, { duration: 250 }) }));
  const titleStyle = useAnimatedStyle(() => {
    const p = large ? interpolate(y.value, [threshold - 8, threshold], [0, 1], "clamp") : 1;
    return { opacity: p, transform: [{ translateY: (1 - p) * 4 }] };
  });

  const refresh = onRefresh
    ? async () => {
        setRefreshing(true);
        tap();
        // the design holds the spinner for 1.1 s before the page updates
        await new Promise((r) => setTimeout(r, 1100));
        await onRefresh();
        setRefreshing(false);
      }
    : undefined;

  const bottomPad = tabs ? TABBAR_H + insets.bottom + 16 : dock ? 130 + insets.bottom : 40 + insets.bottom;

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <FrostTarget targetRef={frostRef} style={{ flex: 1, backgroundColor: c.bg }}>
        <Animated.ScrollView
          ref={scrollRef}
          {...scrollProps}
          onScroll={onScroll}
          scrollEventThrottle={16}
          showsVerticalScrollIndicator={false}
          contentContainerStyle={{ paddingTop: insets.top + (focus ? 0 : NAV_H), paddingBottom: bottomPad }}
          refreshControl={refresh ? <RefreshControl refreshing={refreshing} onRefresh={refresh} tintColor={c.muted} colors={[c.fg]} progressBackgroundColor={c.surface} progressViewOffset={insets.top + NAV_H} /> : undefined}
        >
          {showLarge && (
            <View onLayout={(e) => setLargeH(e.nativeEvent.layout.height)} style={{ paddingTop: 2, paddingHorizontal: 20, paddingBottom: 10 }}>
              {largeContent ?? (
                <T size={34} lh={1.12} w={700} ls={-0.035} accessibilityRole="header">
                  {title}
                </T>
              )}
              {subtitle ? (
                typeof subtitle === "string" ? (
                  <T size={15} muted style={{ marginTop: 2 }}>
                    {subtitle}
                  </T>
                ) : (
                  subtitle
                )
              ) : null}
            </View>
          )}
          {stickyBar ? (
            <Animated.View layout={LinearTransition} style={[{ zIndex: 35 }, stickyStyle]}>
              {/* inside the blurred content itself, so on Android it carries the tint alone */}
              <Frost target={null} />
              {stickyBar}
            </Animated.View>
          ) : null}
          <Animated.View layout={LinearTransition}>{children}</Animated.View>
        </Animated.ScrollView>
      </FrostTarget>

      {/* .nav: pinned at the top, frosted once content scrolls under it */}
      <Animated.View style={[{ position: "absolute", top: 0, left: 0, right: 0, height: insets.top + NAV_H }, navStyle]} pointerEvents={focus ? "none" : "box-none"}>
        <Animated.View style={[StyleSheet.absoluteFill, barStyle]} pointerEvents="none">
          <Frost target={frostRef} />
          <View style={[StyleSheet.absoluteFill, { borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: c.line }]} />
        </Animated.View>
        <View style={{ position: "absolute", left: 0, right: 0, top: insets.top, height: NAV_H, flexDirection: "row", alignItems: "center", gap: 6, paddingHorizontal: 12 }} pointerEvents="box-none">
          <Animated.View style={[{ position: "absolute", left: 90, right: 90, alignItems: "center" }, titleStyle]} pointerEvents="none">
            <T size={titleMono ? 16 : 17} w={600} mono={titleMono ? 600 : undefined} ls={-0.02} numberOfLines={1} lh={1.2}>
              {title}
            </T>
          </Animated.View>
          {back ? <BackButton label={back === true ? undefined : back} onPress={() => (router.canGoBack() ? router.back() : router.replace("/"))} /> : left}
          <View style={{ flex: 1 }} />
          {right}
        </View>
      </Animated.View>

      {dock ? (
        <LinearGradient colors={[c.bg + "00", c.bg, c.bg]} locations={[0, 0.4, 1]} style={{ position: "absolute", left: 0, right: 0, bottom: 0, paddingTop: 12, paddingHorizontal: 16, paddingBottom: 34 + Math.max(0, insets.bottom - 34), flexDirection: "row", gap: 10 }}>
          {dock}
        </LinearGradient>
      ) : null}
      {overlay}
    </View>
  );
}

/* .nbtn */
export function NavBtn({ icon, label, onPress, children, color }: { icon?: IconId; label?: string; onPress?: () => void; children?: ReactNode; color?: string }) {
  const { c } = useTheme();
  return (
    <Press onPress={() => { tap(); onPress?.(); }} accessibilityRole="button" accessibilityLabel={label} style={{ minWidth: 44, height: 44, borderRadius: 22, flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 2 }}>
      {icon ? <Icon id={icon} size={22} color={color ?? c.fg} /> : children}
    </Press>
  );
}

function BackButton({ label, onPress }: { label?: string; onPress: () => void }) {
  const { c } = useTheme();
  return (
    <Press onPress={onPress} accessibilityRole="button" accessibilityLabel={label ? `Back to ${label}` : "Back"} style={{ height: 44, paddingRight: 8, flexDirection: "row", alignItems: "center" }}>
      <View style={{ transform: [{ rotate: "180deg" }], marginRight: -2 }}>
        <Icon id="d-chev-r" size={24} color={c.fg} />
      </View>
      {label ? (
        <T size={17} lh={1.2}>
          {label}
        </T>
      ) : null}
    </Press>
  );
}
