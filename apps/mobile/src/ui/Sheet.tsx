// .sheet from the design: slides up over a scrim, drag the grabber or header down 110px to dismiss.
import { useEffect, useState, type ReactNode } from "react";
import { Modal, Pressable, ScrollView, StyleSheet, View, useWindowDimensions } from "react-native";
import { Gesture, GestureDetector, GestureHandlerRootView } from "react-native-gesture-handler";
import Animated, { Easing, runOnJS, useAnimatedStyle, useSharedValue, withTiming } from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useTheme } from "@/theme/theme";
import { Icon } from "./Icon";
import { Press, tap } from "./kit";
import { T } from "./T";

const EASE = Easing.bezier(0.2, 0.8, 0.2, 1);

type Props = {
  open: boolean;
  onClose: () => void;
  title?: string;
  /** Replaces the default header (title plus close button), e.g. Cancel / title / Create. */
  header?: ReactNode;
  children: ReactNode;
  /** Keep content from scrolling (it sizes to fit). */
  fixed?: boolean;
};

export function Sheet({ open, onClose, title, header, children, fixed }: Props) {
  const { c } = useTheme();
  const { height } = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const [mounted, setMounted] = useState(open);
  const y = useSharedValue(height);
  const scrim = useSharedValue(0);

  // mount as soon as it opens (state adjusted during render, not in an effect)
  if (open && !mounted) setMounted(true);
  useEffect(() => {
    if (open) {
      tap();
      y.set(withTiming(0, { duration: 420, easing: EASE }));
      scrim.set(withTiming(1, { duration: 300 }));
    } else if (mounted) {
      scrim.set(withTiming(0, { duration: 300 }));
      y.set(withTiming(height, { duration: 420, easing: EASE }, (done) => done && runOnJS(setMounted)(false)));
    }
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  const drag = Gesture.Pan()
    .onUpdate((e) => {
      y.set(Math.max(0, e.translationY));
      scrim.set(1 - Math.min(y.value / 400, 0.8));
    })
    .onEnd(() => {
      if (y.value > 110) runOnJS(onClose)();
      else {
        y.set(withTiming(0, { duration: 420, easing: EASE }));
        scrim.set(withTiming(1, { duration: 200 }));
      }
    });

  const sheetStyle = useAnimatedStyle(() => ({ transform: [{ translateY: y.value }] }));
  const scrimStyle = useAnimatedStyle(() => ({ opacity: scrim.value }));
  if (!mounted) return null;

  const head = header ?? (
    <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingHorizontal: 20, paddingBottom: 8 }}>
      <T size={20} w={650} ls={-0.025} lh={1.2} accessibilityRole="header">
        {title}
      </T>
      <Press onPress={onClose} accessibilityLabel="Close" style={{ width: 32, height: 32, borderRadius: 16, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}>
        <Icon id="d-x" size={15} />
      </Press>
    </View>
  );

  return (
    <Modal transparent visible animationType="none" onRequestClose={onClose} statusBarTranslucent navigationBarTranslucent>
      <GestureHandlerRootView style={{ flex: 1 }}>
        <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: c.scrim }, scrimStyle]}>
          <Pressable style={StyleSheet.absoluteFill} onPress={onClose} accessibilityLabel="Close" />
        </Animated.View>
        <Animated.View
          accessibilityViewIsModal
          style={[
            { position: "absolute", left: 0, right: 0, bottom: 0, maxHeight: height - insets.top - 6, borderTopLeftRadius: 34, borderTopRightRadius: 34, backgroundColor: c.sheet, shadowColor: "#000", shadowOpacity: 0.18, shadowRadius: 40, shadowOffset: { width: 0, height: -10 }, elevation: 24 },
            sheetStyle,
          ]}
        >
          <GestureDetector gesture={drag}>
            <View>
              <View style={{ height: 26, alignItems: "center", justifyContent: "center" }}>
                <View style={{ width: 36, height: 5, borderRadius: 3, backgroundColor: c.fill2 }} />
              </View>
              {head}
            </View>
          </GestureDetector>
          {fixed ? (
            <View style={{ paddingTop: 6, paddingHorizontal: 20, paddingBottom: 34 + insets.bottom }}>{children}</View>
          ) : (
            <ScrollView showsVerticalScrollIndicator={false} keyboardShouldPersistTaps="handled" contentContainerStyle={{ paddingTop: 6, paddingHorizontal: 20, paddingBottom: 34 + insets.bottom }}>
              {children}
            </ScrollView>
          )}
        </Animated.View>
      </GestureHandlerRootView>
    </Modal>
  );
}

/* .opt: a row in a sheet; checked rows get a tick */
export function Opt({ left, title, sub, checked, onPress, right }: { left?: ReactNode; title: string; sub?: ReactNode; checked?: boolean; onPress?: () => void; right?: ReactNode }) {
  const { c } = useTheme();
  return (
    <Pressable
      accessibilityRole={checked !== undefined ? "radio" : "button"}
      accessibilityState={checked !== undefined ? { checked } : undefined}
      onPress={() => {
        tap("select");
        onPress?.();
      }}
      style={({ pressed }) => [{ flexDirection: "row", alignItems: "center", gap: 12, minHeight: 56, paddingVertical: 10, paddingHorizontal: 14, borderRadius: 14 }, (pressed || checked) && { backgroundColor: c.fill }]}
    >
      {left}
      <View style={{ flex: 1, minWidth: 0 }}>
        <T w={600}>{title}</T>
        {typeof sub === "string" ? (
          <T size={13.5} muted style={{ marginTop: 1 }}>
            {sub}
          </T>
        ) : (
          sub
        )}
      </View>
      {right}
      {checked !== undefined && <View style={{ opacity: checked ? 1 : 0 }}><Icon id="m-tick" size={22} /></View>}
    </Pressable>
  );
}
