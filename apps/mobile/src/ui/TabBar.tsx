// .tabbar from the design: frosted, four tabs, an unread pip on Inbox, your avatar on You.
import type { ComponentProps } from "react";
import type { Tabs } from "expo-router";
import { Frost } from "./Frost";
import { Image } from "expo-image";
import { Pressable, StyleSheet, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useApp } from "@/state/app";
import { useTheme } from "@/theme/theme";
import { Icon, type IconId } from "./Icon";
import { tap } from "./kit";
import { ME, PEOPLE } from "./people";
import { TABBAR_H } from "./Screen";
import { T } from "./T";

// Expo Router bundles its tab navigator privately; take the tab bar's props from its public Tabs.
type BottomTabBarProps = Parameters<NonNullable<ComponentProps<typeof Tabs>["tabBar"]>>[0];

const TABS: Record<string, [string, IconId | null]> = {
  index: ["Home", "d-home"],
  inbox: ["Inbox", "m-inbox"],
  search: ["Search", "i-search"],
  profile: ["You", null],
};

export function TabBar({ state, navigation }: BottomTabBarProps) {
  const { c } = useTheme();
  const insets = useSafeAreaInsets();
  const { unread } = useApp();
  return (
    <View style={{ position: "absolute", left: 0, right: 0, bottom: 0, height: TABBAR_H + insets.bottom, paddingTop: 7, paddingHorizontal: 8, flexDirection: "row", borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: c.line }}>
      <Frost />
      {state.routes.map((route, i) => {
        const [label, icon] = TABS[route.name] ?? [route.name, null];
        const on = state.index === i;
        const colour = on ? c.fg : c.muted;
        return (
          <Pressable
            key={route.key}
            accessibilityRole="tab"
            accessibilityState={{ selected: on }}
            accessibilityLabel={label}
            onPress={() => {
              tap("select");
              const e = navigation.emit({ type: "tabPress", target: route.key, canPreventDefault: true });
              if (!on && !e.defaultPrevented) navigation.navigate(route.name);
            }}
            style={{ flex: 1, alignItems: "center", height: 48, gap: 3 }}
          >
            {icon ? (
              <Icon id={icon} size={26} color={colour} />
            ) : (
              <View style={on ? { borderRadius: 16, borderWidth: 1.5, borderColor: c.fg, padding: 1.5, margin: -3 } : null}>
                <Image source={PEOPLE[ME]} style={{ width: 26, height: 26, borderRadius: 13, opacity: on ? 1 : 0.75 }} />
              </View>
            )}
            {route.name === "inbox" && unread > 0 && (
              <View style={{ position: "absolute", top: -2, left: "50%", marginLeft: 7, minWidth: 17, height: 17, paddingHorizontal: 5, borderRadius: 9, backgroundColor: c.accent, alignItems: "center", justifyContent: "center", borderWidth: 2, borderColor: c.bg }}>
                <T size={11} w={700} color={c.onFill} lh={1} tnum>
                  {unread}
                </T>
              </View>
            )}
            <T size={10.5} w={550} ls={0} lh={1.2} color={colour}>
              {label}
            </T>
          </Pressable>
        );
      })}
    </View>
  );
}
