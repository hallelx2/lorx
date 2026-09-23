// Agent session 7f3b, ported from design-source/mobile/agent.html.
// The op log advances every 2.6 s until the agent is ready to push, then waits for your approval.
import * as Clipboard from "expo-clipboard";
import * as Haptics from "expo-haptics";
import { useEffect, useRef, useState } from "react";
import { TextInput, View } from "react-native";
import Animated, { cancelAnimation, Keyframe, useAnimatedStyle, useSharedValue, withDelay, withRepeat, withSequence, withTiming } from "react-native-reanimated";
import { ATTACH, CHANGES, DONE_OPS, ELAPSED_MS, OPS, type Op, START, STEP_MS, STOP_OP, askOps } from "@/mock/agent";
import { useGo } from "@/nav";
import { useSession } from "@/state/app";
import { useTheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Btn, Cell, Group, Press, Seg, Term, tap } from "@/ui/kit";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { Rich } from "@/ui/thread";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

type State = { shown: number; approved: boolean; stopped: boolean; paused: boolean; t0: number; extra: Op[] };
type Pane = "live" | "changes" | "snaps";
type SheetId = null | "takeover" | "stop" | "more" | "ask";

const fresh = (shown: number, elapsed: number): State => ({ shown, approved: false, stopped: false, paused: false, t0: Date.now() - elapsed, extra: [] });
// @keyframes opin: from { opacity: 0; transform: translateY(8px) }, .45s
const opIn = new Keyframe({ 0: { opacity: 0, transform: [{ translateY: 8 }] }, 100: { opacity: 1, transform: [{ translateY: 0 }] } }).duration(450);

export default function Agent() {
  const { c } = useTheme();
  const go = useGo();
  const toast = useToast();
  const [S, setS] = useSession<State>("agent-7f3b", () => fresh(START, ELAPSED_MS));
  const [pane, setPane] = useState<Pane>("live");
  const [sheet, setSheet] = useState<SheetId>(null);
  const [ask, setAsk] = useState("");
  const [pushing, setPushing] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const scroll = useRef<Animated.ScrollView>(null);
  // ops already on screen when the page opened are drawn still; only new ones animate in
  const [seen, setSeen] = useState(() => S.shown + S.extra.length);

  const ops = [...OPS, ...S.extra];
  const shown = ops.slice(0, S.shown);
  const ready = S.shown >= ops.length;
  const over = S.approved || S.stopped;
  const snaps = shown.filter((o) => o.v === "snapshot");

  // the clock, once a second while the session is live
  useEffect(() => {
    if (over) return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [over]);

  // the agent's next step
  useEffect(() => {
    if (S.paused || over || ready) return;
    const id = setTimeout(() => {
      setS((s) => ({ ...s, shown: s.shown + 1 }));
      if (S.shown + 1 === ops.length) {
        Haptics.notificationAsync(Haptics.NotificationFeedbackType.Warning).catch(() => {});
        toast("Session 7f3b is waiting for your approval", "m-hand");
      }
      if (pane === "live") setTimeout(() => scroll.current?.scrollToEnd({ animated: true }), 80);
    }, STEP_MS);
    return () => clearTimeout(id);
  }, [S.shown, S.paused, over, ready, ops.length, pane, setS, toast]);

  const secs = Math.max(0, Math.floor((now - S.t0) / 1000));
  const label = S.approved ? "Done · opened #48" : S.stopped ? "Stopped" : `${S.paused ? "Paused" : "Live"} · ${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;

  const approve = () => {
    setPushing(true);
    setTimeout(() => {
      setPushing(false);
      setS((s) => ({ ...s, approved: true }));
      Haptics.notificationAsync(Haptics.NotificationFeedbackType.Success).catch(() => {});
      toast("Pushed fix/lx-127 and opened #48", "i-cr");
      setTimeout(() => scroll.current?.scrollToEnd({ animated: true }), 120);
    }, 900);
  };
  const togglePause = () => {
    const p = !S.paused;
    setS((s) => ({ ...s, paused: p }));
    tap();
    toast(p ? "Paused. The sandbox stays up." : "Resumed", p ? "m-pause" : "i-play");
  };
  const copyAttach = () => Clipboard.setStringAsync(ATTACH).catch(() => {});
  const sendAsk = () => {
    const v = ask.trim();
    if (!v) return;
    setS((s) => ({ ...s, extra: [...s.extra, ...askOps(v)] }));
    setAsk("");
    setSheet(null);
    setPane("live");
    toast("Sent. The agent is on it.", "i-chat");
  };

  const header = (
    <View style={{ paddingTop: 4 }}>
      <LivePill label={label} paused={S.paused} done={over} />
      <T size={25} lh={1.2} w={700} ls={-0.03} style={{ marginTop: 12 }} accessibilityRole="header">
        Fix LX-127: planner ignores needs: on matrix jobs
      </T>
      <View style={{ flexDirection: "row", flexWrap: "wrap", columnGap: 12, rowGap: 6, marginTop: 10 }}>
        <Meta icon="d-agent">
          <T size={13.5} muted>agent 7f3b</T>
        </Meta>
        <Meta icon="i-branch">
          <T mono size={12.5} muted>fix/lx-127</T>
        </Meta>
        <Meta icon="i-runner">
          <T mono size={12.5} muted>sandbox · warm/ubuntu-24.04</T>
        </Meta>
        <T size={13.5} muted>
          started by{" "}
          <T size={13.5} w={600}>
            you
          </T>
        </T>
      </View>
    </View>
  );

  return (
    <Screen
      title="Session 7f3b"
      back="Back"
      largeContent={header}
      scrollRef={scroll}
      right={<NavBtn icon="d-dots" label="More" onPress={() => setSheet("more")} />}
      stickyBar={
        <View style={{ paddingVertical: 10, paddingHorizontal: 16 }}>
          <Seg
            options={[
              ["live", "Live"],
              ["changes", "Changes", 4],
              ["snaps", "Snapshots", snaps.length],
            ]}
            value={pane}
            onChange={setPane}
          />
        </View>
      }
      dock={
        over ? undefined : (
          <View style={{ flex: 1, flexDirection: "row", gap: 8 }}>
            <Btn kind="soft" icon={S.paused ? "i-play" : "m-pause"} onPress={togglePause} style={{ flex: 1, paddingHorizontal: 14 }}>
              {S.paused ? "Resume" : "Pause"}
            </Btn>
            <Btn kind="soft" icon="m-hand" onPress={() => setSheet("takeover")} style={{ flex: 1, paddingHorizontal: 14 }}>
              Take over
            </Btn>
            <Press onPress={() => setSheet("stop")} accessibilityLabel="Stop" style={{ width: 50, height: 50, borderRadius: 25, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}>
              <Icon id="d-stop" size={18} />
            </Press>
          </View>
        )
      }
      overlay={
        <>
          <Sheet open={sheet === "takeover"} onClose={() => setSheet(null)} title="Take over">
            <View style={{ paddingHorizontal: 20 }}>
              <T size={15} lh={1.5} color={c.ink2}>
                The agent pauses and the sandbox is yours. Attach from your machine and it picks up from wherever you leave it.
              </T>
              <View style={{ marginTop: 14, flexDirection: "row", alignItems: "center", gap: 10, borderRadius: 16, backgroundColor: c.logBg, paddingVertical: 12, paddingHorizontal: 14 }}>
                <T mono size={12.5} lh={1.7} color={c.logFg} style={{ flex: 1 }}>
                  <T mono size={12.5} color={c.logDim}>
                    ${" "}
                  </T>
                  {ATTACH}
                </T>
                <Press onPress={() => { copyAttach(); toast("Copied", "d-copy"); }} accessibilityLabel="Copy">
                  <Icon id="d-copy" size={18} color={c.logFg} />
                </Press>
              </View>
              <Btn block style={{ marginTop: 16 }} onPress={() => { setS((s) => ({ ...s, paused: true })); setSheet(null); copyAttach(); toast("Paused. Attach command copied.", "m-hand"); }}>
                Pause the agent and copy
              </Btn>
            </View>
          </Sheet>

          <Sheet open={sheet === "stop"} onClose={() => setSheet(null)}>
            <View style={{ paddingHorizontal: 20, paddingTop: 10, alignItems: "stretch" }}>
              <T size={19} w={650} style={{ textAlign: "center" }}>
                Stop session 7f3b?
              </T>
              <T size={14.5} muted style={{ textAlign: "center", marginTop: 6, marginBottom: 20 }}>
                The sandbox shuts down. Snapshots are kept for 7 days, so you can restore it.
              </T>
              <Btn block bg={c.bad} fg={c.onFill} onPress={() => { setS((s) => ({ ...s, stopped: true })); setSheet(null); toast("Session stopped. Snapshots kept for 7 days.", "d-stop"); }}>
                Stop session
              </Btn>
              <Btn kind="soft" block style={{ marginTop: 10 }} onPress={() => setSheet(null)}>
                Keep it running
              </Btn>
            </View>
          </Sheet>

          <Sheet open={sheet === "more"} onClose={() => setSheet(null)} title="Session 7f3b">
            <Opt left={<Icon id="s-rev" size={22} />} title="Open LX-127" sub="Planner ignores needs: on matrix jobs" onPress={() => { setSheet(null); go("issue.html?id=LX-127"); }} />
            <Opt left={<Icon id="d-copy" size={22} />} title="Copy the op log" onPress={() => { Clipboard.setStringAsync(shown.map((o) => `${o.t}  ${o.v}  ${o.w.replace(/`|\*\*/g, "")}`).join("\n")).catch(() => {}); setSheet(null); toast("Session log copied", "d-copy"); }} />
            <Opt left={<Icon id="d-rerun" size={22} />} title="Replay from the start" sub="Watch the session again" onPress={() => { setSeen(3); setS(() => fresh(3, 0)); setNow(Date.now()); setPane("live"); setSheet(null); scroll.current?.scrollTo({ y: 0, animated: true }); }} />
          </Sheet>

          <Sheet open={sheet === "ask"} onClose={() => setSheet(null)} title="Ask for changes">
            <View style={{ paddingHorizontal: 20 }}>
              <TextInput
                value={ask}
                onChangeText={setAsk}
                placeholder="Also cover a matrix with include: entries"
                placeholderTextColor={c.muted}
                accessibilityLabel="What should change"
                multiline
                autoFocus
                textAlignVertical="top"
                style={{ minHeight: 110, paddingVertical: 12, paddingHorizontal: 14, borderRadius: 14, backgroundColor: c.fill, fontSize: 16, lineHeight: 23.2, fontFamily: "Geist_400Regular", color: c.fg }}
              />
              <Btn block style={{ marginTop: 14 }} onPress={sendAsk} disabled={!ask.trim()}>
                Send to the agent
              </Btn>
            </View>
          </Sheet>
        </>
      }
    >
      {pane === "live" && (
        <View style={{ paddingTop: 4, paddingHorizontal: 16 }}>
          {[...shown, ...(S.approved ? DONE_OPS : []), ...(S.stopped ? [STOP_OP] : [])].map((o, i, all) => (
            <OpRow key={`${i}-${o.v}-${o.t}`} op={o} last={i === all.length - 1} animate={i >= seen} />
          ))}
          {!ready && !S.paused && !over ? <Typing /> : null}
          {ready && !over ? (
            <Animated.View entering={opIn} style={{ marginTop: 14, padding: 16, borderRadius: 22, backgroundColor: c.surface, borderWidth: 1.5, borderColor: c.fg, shadowColor: "#000", shadowOpacity: 0.3, shadowRadius: 20, shadowOffset: { width: 0, height: 16 }, elevation: 8 }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
                <Icon id="m-hand" size={16} />
                <T size={13} w={600} muted>
                  Waiting for you
                </T>
              </View>
              <T size={18} w={650} ls={-0.02} lh={1.3} style={{ marginTop: 8 }}>
                Push fix/lx-127 and open a change request
              </T>
              <View style={{ gap: 6, marginTop: 12 }}>
                {(
                  [
                    ["d-file", "4 files, +68 −9"],
                    ["d-okc", `${S.extra.length ? 51 : 50} tests pass in the sandbox`],
                    ["i-shield", "No secrets read, no network after setup"],
                  ] as const
                ).map(([ic, t]) => (
                  <View key={t} style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
                    <Icon id={ic} size={16} color={c.muted} />
                    <T size={14.5} color={c.ink2}>
                      {t}
                    </T>
                  </View>
                ))}
              </View>
              <View style={{ flexDirection: "row", gap: 10, marginTop: 16 }}>
                <Btn kind="soft" sm style={{ flex: 1 }} onPress={() => setSheet("ask")}>
                  Ask for changes
                </Btn>
                <Btn kind="accent" sm style={{ flex: 1 }} onPress={approve} disabled={pushing}>
                  {pushing ? "Pushing…" : "Approve"}
                </Btn>
              </View>
            </Animated.View>
          ) : null}
          <View style={{ height: 10 }} />
        </View>
      )}

      {pane === "changes" && (
        <View style={{ paddingTop: 10, paddingHorizontal: 16 }}>
          <Group>
            {CHANGES.map(([path, stat, href], i) => (
              <Cell
                key={path}
                first={i === 0}
                left={<Icon id="d-file" size={20} color={c.muted} />}
                title={
                  <T mono size={13.5} w={500} numberOfLines={1} ellipsizeMode="middle">
                    {path}
                  </T>
                }
                sub={
                  <T mono size={13} muted>
                    {stat}
                  </T>
                }
                chevron={!!href}
                onPress={href ? () => go(href) : undefined}
              />
            ))}
          </Group>
          <T size={13} muted lh={1.45} style={{ marginTop: 12, marginHorizontal: 4 }}>
            Nothing is pushed until you approve. The branch lives in the sandbox and in snapshot s3.
          </T>
        </View>
      )}

      {pane === "snaps" && (
        <View style={{ paddingTop: 10, paddingHorizontal: 16 }}>
          <Group>
            {snaps.map((o, i) => {
              const cur = i === snaps.length - 1;
              return (
                <Cell
                  key={`s${i + 1}`}
                  first={i === 0}
                  left={
                    <View style={{ width: 36, height: 36, borderRadius: 10, backgroundColor: cur ? c.fg : c.fill2, alignItems: "center", justifyContent: "center" }}>
                      <T mono size={12.5} w={600} color={cur ? c.bg : c.fg}>{`s${i + 1}`}</T>
                    </View>
                  }
                  title={o.w.split(" · ")[1]}
                  sub={
                    <T mono size={13} muted>
                      at {o.t}
                    </T>
                  }
                  right={
                    cur ? (
                      <T size={15} muted>
                        current
                      </T>
                    ) : (
                      <Btn kind="soft" sm onPress={() => toast(`Restoring s${i + 1}. The agent will continue from there.`, "d-history")}>
                        Restore
                      </Btn>
                    )
                  }
                />
              );
            })}
          </Group>
          <T size={13} muted lh={1.45} style={{ marginTop: 12, marginHorizontal: 4 }}>
            A snapshot saves the sandbox’s files and processes. Restoring one rewinds the session to that point.
          </T>
        </View>
      )}
    </Screen>
  );
}

/* .lpill: live (pulsing accent dot), paused (still muted dot), done (accent pill, no dot) */
function LivePill({ label, paused, done }: { label: string; paused: boolean; done: boolean }) {
  const { c } = useTheme();
  const o = useSharedValue(1);
  useEffect(() => {
    if (!paused && !done) o.set(withRepeat(withSequence(withTiming(0.25, { duration: 650 }), withTiming(1, { duration: 650 })), -1));
    else {
      cancelAnimation(o);
      o.set(1);
    }
  }, [paused, done, o]);
  const dot = useAnimatedStyle(() => ({ opacity: o.value }));
  return (
    <View style={{ alignSelf: "flex-start", flexDirection: "row", alignItems: "center", gap: 7, height: 28, paddingHorizontal: 11, borderRadius: 14, backgroundColor: done ? c.accent : c.fg }} accessibilityLiveRegion="polite">
      {done ? null : <Animated.View style={[{ width: 8, height: 8, borderRadius: 4, backgroundColor: paused ? c.muted : c.accent }, dot]} />}
      <T size={13} w={600} tnum color={done ? c.onFill : c.bg}>
        {label}
      </T>
    </View>
  );
}

function Meta({ icon, children }: { icon: "d-agent" | "i-branch" | "i-runner"; children: React.ReactNode }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 5 }}>
      <Icon id={icon} size={14} color={c.muted} />
      {children}
    </View>
  );
}

/* .op: icon tile with a connector to the next op, the verb, what happened, its output, and when */
function OpRow({ op, last, animate }: { op: Op; last: boolean; animate: boolean }) {
  const { c } = useTheme();
  return (
    <Animated.View entering={animate ? opIn : undefined} style={{ flexDirection: "row", alignItems: "flex-start", gap: 10, paddingVertical: 9 }}>
      <View style={[{ width: 30, height: 30, borderRadius: 9, alignItems: "center", justifyContent: "center" }, op.think ? { borderWidth: 1.5, borderColor: c.line } : { backgroundColor: c.fill2 }]}>
        <Icon id={op.ic} size={16} />
        {last ? null : <View style={{ position: "absolute", top: 34, left: 14, width: 1.5, height: 32, backgroundColor: c.line }} />}
      </View>
      <View style={{ flex: 1, minWidth: 0 }}>
        <T mono size={12} w={600} ls={0.02} muted>
          {op.v}
        </T>
        <View style={{ marginTop: 1 }}>
          <Rich text={op.w} size={14.5} lh={1.4} code="plain" italic={op.think} color={op.think ? c.muted : c.fg}>
            {op.stat ? (
              <T mono size={12} muted>
                {` ${op.stat}`}
              </T>
            ) : null}
          </Rich>
        </View>
        {op.out ? <Term lines={[op.out]} style={{ marginTop: 6 }} /> : null}
      </View>
      <T mono size={12} muted style={{ paddingTop: 2 }}>
        {op.t}
      </T>
    </Animated.View>
  );
}

/* .typing: three bobbing dots while the agent works */
function Typing() {
  return (
    <View style={{ flexDirection: "row", gap: 4, paddingTop: 12, paddingBottom: 4, paddingLeft: 40 }} accessibilityLabel="Working">
      {[0, 150, 300].map((d) => (
        <Bob key={d} delay={d} />
      ))}
    </View>
  );
}
function Bob({ delay }: { delay: number }) {
  const { c } = useTheme();
  const p = useSharedValue(0);
  useEffect(() => {
    // @keyframes bob over 1.1 s: up and bright at 30%, rest from 60%
    p.set(withDelay(delay, withRepeat(withSequence(withTiming(1, { duration: 330 }), withTiming(0, { duration: 330 }), withTiming(0, { duration: 440 })), -1)));
  }, [delay, p]);
  const st = useAnimatedStyle(() => ({ opacity: 0.4 + 0.6 * p.value, transform: [{ translateY: -4 * p.value }] }));
  return <Animated.View style={[{ width: 6, height: 6, borderRadius: 3, backgroundColor: c.muted }, st]} />;
}
