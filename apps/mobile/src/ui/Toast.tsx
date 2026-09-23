// .toast from the design: an iOS-style banner that springs down from the top for 2.6 s.
import { Frost } from "./Frost";
import * as Haptics from "expo-haptics";
import { createContext, useCallback, useContext, useRef, useState, type ReactNode } from "react";
import { StyleSheet, View } from "react-native";
import Animated, { useAnimatedStyle, useSharedValue, withSpring, withTiming } from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { alpha, useTheme } from "@/theme/theme";
import { Icon, type IconId } from "./Icon";
import { T } from "./T";

type Toast = (msg: string, icon?: IconId) => void;
const ToastContext = createContext<Toast>(() => {});
export const useToast = () => useContext(ToastContext);

export function ToastProvider({ children }: { children: ReactNode }) {
  const { c } = useTheme();
  const insets = useSafeAreaInsets();
  const [msg, setMsg] = useState<{ text: string; icon: IconId }>({ text: "", icon: "d-okc" });
  const y = useSharedValue(-160);
  const o = useSharedValue(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

  const toast = useCallback<Toast>(
    (text, icon = "d-okc") => {
      setMsg({ text, icon });
      Haptics.notificationAsync(Haptics.NotificationFeedbackType.Success).catch(() => {});
      y.set(withSpring(0, { damping: 16, stiffness: 180 }));
      o.set(withTiming(1, { duration: 300 }));
      clearTimeout(timer.current);
      timer.current = setTimeout(() => {
        y.set(withTiming(-160, { duration: 450 }));
        o.set(withTiming(0, { duration: 300 }));
      }, 2600);
    },
    [y, o],
  );
  const style = useAnimatedStyle(() => ({ opacity: o.value, transform: [{ translateY: y.value }] }));

  return (
    <ToastContext.Provider value={toast}>
      {children}
      <Animated.View
        pointerEvents="none"
        accessibilityLiveRegion="polite"
        accessibilityRole="alert"
        style={[{ position: "absolute", left: 12, right: 12, top: insets.top + 4, borderRadius: 22, overflow: "hidden", shadowColor: "#000", shadowOpacity: 0.18, shadowRadius: 40, shadowOffset: { width: 0, height: 10 }, elevation: 12 }, style]}
      >
        <Frost intensity={60} tint={null} />
        <View style={{ flexDirection: "row", alignItems: "center", gap: 12, paddingVertical: 14, paddingHorizontal: 16, backgroundColor: alpha(c.surface, 0.88), borderRadius: 22, borderWidth: StyleSheet.hairlineWidth, borderColor: c.line }}>
          <Icon id={msg.icon} size={20} color={c.accentText} />
          <T size={14.5} style={{ flex: 1 }}>
            {msg.text}
          </T>
        </View>
      </Animated.View>
    </ToastContext.Provider>
  );
}
