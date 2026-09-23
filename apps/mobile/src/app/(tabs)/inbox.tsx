// Inbox, ported from design-source/mobile/inbox.html: swipe left for done, right to save.
import { Image } from "expo-image";
import { useEffect, useMemo, useState } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { Gesture, GestureDetector } from "react-native-gesture-handler";
import Animated, { FadeOut, LinearTransition, runOnJS, useAnimatedStyle, useSharedValue, withTiming, Easing } from "react-native-reanimated";
import { FILTERS, ITEMS, type Item } from "@/mock/inbox";
import { useGo } from "@/nav";
import { useApp } from "@/state/app";
import { useTheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Cell, Chip, Group, Tgl, tap } from "@/ui/kit";
import { PEOPLE } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

const EASE = Easing.bezier(0.2, 0.8, 0.2, 1);

export default function Inbox() {
  const { c } = useTheme();
  const toast = useToast();
  const go = useGo();
  const { setUnread } = useApp();
  const [done, setDone] = useState<number[]>([]);
  const [saved, setSaved] = useState<number[]>([]);
  const [read, setRead] = useState<number[]>([]);
  const [filter, setFilter] = useState("all");
  const [unreadOnly, setUnreadOnly] = useState(false);
  const [grouped, setGrouped] = useState(true);
  const [opts, setOpts] = useState(false);
  const [notify, setNotify] = useState([true, true, true, false]);
  const [clearing, setClearing] = useState(false);

  const live = useMemo(() => ITEMS.filter((i) => !done.includes(i.id)), [done]);
  const unread = live.filter((i) => i.unread && !read.includes(i.id)).length;
  useEffect(() => setUnread(unread), [unread, setUnread]);

  let items = live;
  if (filter === "saved") items = items.filter((i) => saved.includes(i.id));
  else if (filter !== "all") items = items.filter((i) => i.k === filter);
  if (unreadOnly) items = items.filter((i) => i.unread && !read.includes(i.id));
  const count = (k: string) => (k === "all" ? live.length : k === "saved" ? live.filter((i) => saved.includes(i.id)).length : live.filter((i) => i.k === k).length);
  const days = grouped ? [...new Set(items.map((i) => i.day))] : [null];

  const markDone = (id: number) => {
    setDone((d) => [...d, id]);
    toast("Done. Find it in the web inbox under Done.", "m-archive");
  };
  const toggleSave = (id: number) => {
    const on = !saved.includes(id);
    setSaved((s) => (on ? [...s, id] : s.filter((x) => x !== id)));
    toast(on ? "Saved for later" : "Removed from saved", "m-bookmark");
  };
  const open = (i: Item) => {
    if (!read.includes(i.id)) setRead((r) => [...r, i.id]);
    go(i.href);
  };
  const doneAll = () => {
    if (!items.length) return;
    setClearing(true);
    setTimeout(() => {
      setDone((d) => [...d, ...items.map((i) => i.id)]);
      setClearing(false);
      toast("Marked everything done", "m-archive");
    }, items.length * 45 + 320);
  };

  return (
    <Screen
      title="Inbox"
      tabs
      subtitle={unread ? `${unread} unread` : "All caught up"}
      left={<NavBtn icon="d-filter" label="Inbox options" onPress={() => setOpts(true)} />}
      right={
        <NavBtn onPress={doneAll} label="Done all">
          <T size={16} style={{ paddingHorizontal: 6 }}>
            Done all
          </T>
        </NavBtn>
      }
      onRefresh={() => {
        if (done.length) {
          setDone([]);
          toast("Restored the demo inbox", "d-history");
        } else toast("You’re up to date", "d-okc");
      }}
      overlay={
        <Sheet open={opts} onClose={() => setOpts(false)} title="Inbox">
          <T size={13} w={600} muted style={{ paddingTop: 4, paddingHorizontal: 14, paddingBottom: 6 }}>
            Show
          </T>
          <Opt title="Unread only" checked={unreadOnly} onPress={() => setUnreadOnly(!unreadOnly)} />
          <Opt title="Group by day" checked={grouped} onPress={() => setGrouped(!grouped)} />
          <T size={13} w={600} muted style={{ paddingTop: 14, paddingHorizontal: 14, paddingBottom: 6 }}>
            Notify me on this phone
          </T>
          <Group style={{ backgroundColor: c.fill, borderWidth: 0 }}>
            {(
              [
                ["Review requests"],
                ["Runs that fail", "Only on branches you pushed"],
                ["Agent approvals"],
                ["Mentions and comments"],
              ] as [string, string?][]
            ).map(([t, s], i) => (
              <Cell key={t} first={i === 0} flush title={t} sub={s} right={<Tgl value={notify[i]} label={t} onChange={(v) => setNotify((n) => n.map((x, k) => (k === i ? v : x)))} />} />
            ))}
          </Group>
        </Sheet>
      }
    >
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={{ gap: 8, paddingHorizontal: 20 }} style={{ marginTop: 4, flexGrow: 0 }}>
        {FILTERS.map(([k, label]) => (
          <Chip key={k} label={label} n={count(k) || undefined} pressed={filter === k} onPress={() => setFilter(k)} />
        ))}
      </ScrollView>

      {!items.length ? (
        <View style={{ alignItems: "center", gap: 6, paddingTop: 90, paddingHorizontal: 40 }}>
          <View style={{ width: 76, height: 76, borderRadius: 24, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center", marginBottom: 10 }}>
            <Icon id={filter === "saved" ? "m-bookmark" : "m-inbox"} size={36} />
          </View>
          <T size={22} w={650} ls={-0.02} style={{ textAlign: "center" }}>
            {filter === "saved" ? "Nothing saved" : "Inbox zero"}
          </T>
          <T size={15} muted style={{ textAlign: "center" }}>
            {filter === "saved" ? "Swipe right on anything to keep it here." : "You’re all caught up. We’ll tell you when something needs you."}
          </T>
        </View>
      ) : (
        <>
          {days.map((d) => (
            <View key={d ?? "all"}>
              {d ? (
                <T size={13} w={600} muted style={{ paddingTop: 22, paddingHorizontal: 24, paddingBottom: 8 }}>
                  {d}
                </T>
              ) : (
                <View style={{ height: 16 }} />
              )}
              <Animated.View layout={LinearTransition} style={{ marginHorizontal: 16, borderRadius: 18, overflow: "hidden", backgroundColor: c.surface, borderWidth: StyleSheet.hairlineWidth, borderColor: c.line }}>
                {items
                  .filter((i) => !d || i.day === d)
                  .map((i, k) => (
                    <SwipeRow
                      key={i.id}
                      item={i}
                      index={k}
                      first={k === 0}
                      unread={i.unread && !read.includes(i.id)}
                      saved={saved.includes(i.id)}
                      clearing={clearing}
                      onOpen={() => open(i)}
                      onDone={() => markDone(i.id)}
                      onSave={() => toggleSave(i.id)}
                    />
                  ))}
              </Animated.View>
            </View>
          ))}
          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 8, paddingTop: 18 }}>
            <Icon id="d-swap" size={15} color={c.muted} />
            <T size={13} muted>
              Swipe left for done, right to save
            </T>
          </View>
        </>
      )}
    </Screen>
  );
}

type RowProps = { item: Item; index: number; first: boolean; unread: boolean; saved: boolean; clearing: boolean; onOpen: () => void; onDone: () => void; onSave: () => void };

/* .swipe + .row: thresholds from the design: past 150 left is done, past 56 left opens Done, past 72 right toggles save */
function SwipeRow({ item: i, index, first, unread, saved, clearing, onOpen, onDone, onSave }: RowProps) {
  const { c } = useTheme();
  const x = useSharedValue(0);
  const openAt = useSharedValue(0);
  const hit = useSharedValue(false);

  useEffect(() => {
    if (clearing) {
      const t = setTimeout(() => (x.set(withTiming(-420, { duration: 350, easing: EASE })), index * 45));
      return () => clearTimeout(t);
    }
  }, [clearing, index, x]);

  const pan = Gesture.Pan()
    .activeOffsetX([-8, 8])
    .failOffsetY([-8, 8])
    .onUpdate((e) => {
      const dx = openAt.value + e.translationX;
      x.set(dx > 0 ? Math.min(dx, 120 + (dx - 120) * 0.3) : dx);
      if (dx < -150 && !hit.value) {
        hit.set(true);
        runOnJS(tap)();
      } else if (dx > -150) hit.set(false);
    })
    .onEnd((e) => {
      const dx = openAt.value + e.translationX;
      if (dx < -150) {
        x.set(withTiming(-420, { duration: 350, easing: EASE }, () => runOnJS(onDone)()));
        return;
      }
      if (dx < -56) {
        openAt.set(-96);
        x.set(withTiming(-96, { duration: 350, easing: EASE }));
        return;
      }
      if (dx > 72) runOnJS(onSave)();
      openAt.set(0);
      x.set(withTiming(0, { duration: 350, easing: EASE }));
    });
  const press = Gesture.Tap().onEnd(() => {
    if (openAt.value) {
      openAt.set(0);
      x.set(withTiming(0, { duration: 350, easing: EASE }));
    } else runOnJS(onOpen)();
  });

  const rowStyle = useAnimatedStyle(() => ({ transform: [{ translateX: x.value }] }));
  const saveStyle = useAnimatedStyle(() => ({ opacity: x.value > 0 ? 1 : 0 }));
  const doneStyle = useAnimatedStyle(() => ({ opacity: x.value < 0 ? 1 : 0 }));

  return (
    <Animated.View exiting={FadeOut.duration(300)} layout={LinearTransition.duration(320)}>
      {/* .under */}
      <View style={StyleSheet.absoluteFill}>
        <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: c.fg, flexDirection: "row", alignItems: "center", gap: 8, paddingHorizontal: 26 }, saveStyle]}>
          <Icon id="m-bookmark" size={22} color={c.bg} />
          <T size={15} w={600} color={c.bg}>
            {saved ? "Unsave" : "Save"}
          </T>
        </Animated.View>
        <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: c.accent, flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: 8, paddingHorizontal: 26 }, doneStyle]}>
          <T size={15} w={600} color={c.onFill} onPress={onDone} accessibilityRole="button">
            Done
          </T>
          <Icon id="m-archive" size={22} color={c.onFill} />
        </Animated.View>
      </View>
      <GestureDetector gesture={Gesture.Exclusive(pan, press)}>
        <Animated.View
          accessibilityRole="link"
          accessibilityLabel={`${i.t}. ${i.p}`}
          accessibilityActions={[{ name: "activate" }, { name: "done", label: "Done" }, { name: "save", label: saved ? "Unsave" : "Save" }]}
          onAccessibilityAction={(e) => (e.nativeEvent.actionName === "done" ? onDone() : e.nativeEvent.actionName === "save" ? onSave() : onOpen())}
          style={[{ flexDirection: "row", gap: 12, paddingVertical: 13, paddingHorizontal: 16, backgroundColor: c.surface }, rowStyle]}
        >
          {!first && <View style={{ position: "absolute", top: 0, left: 64, right: 0, height: StyleSheet.hairlineWidth, backgroundColor: c.line }} />}
          <View style={{ width: 36, height: 36 }}>
            {i.who ? (
              <>
                <Image source={PEOPLE[i.who]} style={{ width: 36, height: 36, borderRadius: 18 }} />
                <View style={{ position: "absolute", right: -4, bottom: -4, width: 20, height: 20, borderRadius: 10, backgroundColor: c.surface, alignItems: "center", justifyContent: "center", borderWidth: StyleSheet.hairlineWidth, borderColor: c.line }}>
                  <Icon id={i.kind!} size={13} />
                </View>
              </>
            ) : (
              <View style={{ width: 36, height: 36, borderRadius: 10, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}>
                <Icon id={i.sq!} size={19} />
              </View>
            )}
          </View>
          <View style={{ flex: 1, minWidth: 0 }}>
            <T mono size={12.5} muted numberOfLines={1}>
              {i.ctx}
            </T>
            <T size={15.5} w={unread ? 550 : 450} lh={1.3} ls={-0.015} style={{ marginTop: 1 }}>
              {i.t}
            </T>
            <T size={14} muted lh={1.35} numberOfLines={2} style={{ marginTop: 2 }}>
              {i.p}
            </T>
          </View>
          <View style={{ alignItems: "flex-end", gap: 8 }}>
            <T size={12.5} muted>
              {i.time}
            </T>
            <View style={{ width: 9, height: 9, borderRadius: 5, backgroundColor: c.accent, opacity: unread ? 1 : 0 }} />
            {saved && <Icon id="m-bookmark" size={14} />}
          </View>
        </Animated.View>
      </GestureDetector>
    </Animated.View>
  );
}
