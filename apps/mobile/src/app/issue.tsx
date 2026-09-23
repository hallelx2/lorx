// An issue, ported from design-source/mobile/issue.html (?id=LX-123 | LX-131 | LX-127).
import * as Clipboard from "expo-clipboard";
import { Image } from "expo-image";
import { useLocalSearchParams } from "expo-router";
import { useRef, useState } from "react";
import { KeyboardAvoidingView, StyleSheet, TextInput, View } from "react-native";
import type Reanimated from "react-native-reanimated";
import { ISSUES, PRIORITIES, STATES } from "@/mock/issue";
import { useGo } from "@/nav";
import { useSession } from "@/state/app";
import { mix, useTheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Card, Cell, Dot, Group, Ic, Lb, Press, Sec, Sev, tap } from "@/ui/kit";
import { PEOPLE } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { Bullets, Rich } from "@/ui/thread";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

export default function Issue() {
  const { c, scheme } = useTheme();
  const go = useGo();
  const toast = useToast();
  const param = useLocalSearchParams<{ id?: string }>().id;
  const id = param && ISSUES[param] ? param : "LX-123";
  const X = ISSUES[id];
  const [S, setS] = useSession(`issue-${id}`, () => ({ st: X.st, pr: X.pr, subs: X.subs.map((s) => s[1]), cm: [] as string[] }));
  const [sheet, setSheet] = useState<null | "status" | "prio" | "more">(null);
  const [draft, setDraft] = useState("");
  const scroll = useRef<Reanimated.ScrollView>(null);
  const doneSubs = S.subs.filter(Boolean).length;
  const agent = id === "LX-127";

  const send = () => {
    const v = draft.trim();
    if (!v) return;
    setS((s) => ({ ...s, cm: [...s.cm, v] }));
    setDraft("");
    tap();
    setTimeout(() => scroll.current?.scrollToEnd({ animated: true }), 60);
  };
  const who = X.who[1] ? <Image source={PEOPLE[X.who[1]]} style={{ width: 20, height: 20, borderRadius: 10, marginLeft: -4 }} /> : <Icon id="d-agent" size={17} />;

  const header = (
    <View style={{ paddingTop: 4 }}>
      <T mono size={13.5} muted>
        {id} · lorx/lorx
      </T>
      <T size={26} lh={1.18} w={700} ls={-0.03} style={{ marginTop: 8 }} accessibilityRole="header">
        {X.t}
      </T>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 14 }}>
        <Pill solid={S.st === 4} onPress={() => setSheet("status")}>
          <Icon id={STATES[S.st][0]} size={17} color={S.st === 4 ? c.bg : c.fg} />
          <T size={14.5} w={550} color={S.st === 4 ? c.bg : c.fg}>
            {STATES[S.st][1]}
          </T>
        </Pill>
        <Pill onPress={() => setSheet("prio")}>
          <Sev high={S.pr === 0}>{PRIORITIES[S.pr]}</Sev>
        </Pill>
        <Pill>
          {who}
          <T size={14.5} w={550}>
            {X.who[0]}
          </T>
        </Pill>
      </View>
    </View>
  );

  return (
    <KeyboardAvoidingView style={{ flex: 1 }} behavior="padding">
      <Screen
        title={id}
        titleMono
        back="Back"
        largeContent={header}
        scrollRef={scroll}
        right={<NavBtn icon="d-dots" label="More" onPress={() => setSheet("more")} />}
        dock={
          <View style={{ flex: 1, flexDirection: "row", alignItems: "flex-end", gap: 8, paddingTop: 6 }}>
            <Press onPress={() => toast("Attach a screenshot, a file or a log", "d-plus")} accessibilityLabel="Attach" style={{ width: 44, height: 44, borderRadius: 22, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}>
              <Icon id="d-plus" size={20} />
            </Press>
            <TextInput
              value={draft}
              onChangeText={setDraft}
              placeholder="Comment"
              placeholderTextColor={c.muted}
              accessibilityLabel="Comment"
              multiline
              // a multiline input grows with its text; the design caps it at 120px
              style={{ flex: 1, minHeight: 44, maxHeight: 120, paddingVertical: 11, paddingHorizontal: 16, borderRadius: 22, backgroundColor: c.surface, borderWidth: StyleSheet.hairlineWidth, borderColor: c.line, fontSize: 16, lineHeight: 21.6, fontFamily: "Geist_400Regular", color: c.fg, shadowColor: "#000", shadowOpacity: 0.1, shadowRadius: 8, shadowOffset: { width: 0, height: 4 }, elevation: 2 }}
            />
            <Press onPress={send} disabled={!draft.trim()} accessibilityLabel="Send" style={{ width: 44, height: 44, borderRadius: 22, backgroundColor: c.fg, alignItems: "center", justifyContent: "center", opacity: draft.trim() ? 1 : 0.3 }}>
              <Icon id="m-send" size={20} color={c.bg} />
            </Press>
          </View>
        }
        overlay={
          <>
            <Sheet open={sheet === "status"} onClose={() => setSheet(null)} title="Status">
              {STATES.map(([ic, l], i) => (
                <Opt key={l} left={<Icon id={ic} size={22} />} title={l} checked={i === S.st} onPress={() => { setS((s) => ({ ...s, st: i })); setTimeout(() => setSheet(null), 160); toast(`${id} moved to ${l}`, ic); }} />
              ))}
            </Sheet>
            <Sheet open={sheet === "prio"} onClose={() => setSheet(null)} title="Priority">
              {PRIORITIES.map((l, i) => (
                <Opt key={l} title={l} sub={i === 0 ? "Notifies the team and jumps the queue" : undefined} checked={i === S.pr} onPress={() => { setS((s) => ({ ...s, pr: i })); setTimeout(() => setSheet(null), 160); }} />
              ))}
            </Sheet>
            <Sheet open={sheet === "more"} onClose={() => setSheet(null)} header={<View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingHorizontal: 20, paddingBottom: 8 }}><T size={20} w={650}>{id}</T><Press onPress={() => setSheet(null)} accessibilityLabel="Close" style={{ width: 32, height: 32, borderRadius: 16, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}><Icon id="d-x" size={15} /></Press></View>}>
              <Opt left={<Icon id="d-link" size={22} />} title="Copy link" onPress={() => { Clipboard.setStringAsync(`https://lorx.dev/lorx/lorx/issues/${id}`).catch(() => {}); setSheet(null); toast("Link copied", "d-link"); }} />
              <Opt left={<Icon id="i-branch" size={22} />} title="Copy branch name" sub={<T mono size={13} muted>{X.br}</T>} onPress={() => { Clipboard.setStringAsync(X.br).catch(() => {}); setSheet(null); toast("Branch name copied", "i-branch"); }} />
              <Opt left={<Icon id="d-bell" size={22} />} title="Subscribe" onPress={() => { setSheet(null); toast("You’ll be notified about this issue", "d-bell"); }} />
            </Sheet>
          </>
        }
      >
        {/* .life: the five states, with how the issue moves on its own */}
        <Sec style={{ marginTop: 20 }}>
          <Card>
            <View style={{ flexDirection: "row", gap: 4 }}>
              {STATES.map(([, l], i) => (
                <View key={l} style={{ flex: 1, gap: 6, alignItems: "stretch" }}>
                  <View style={{ height: 5, borderRadius: 3, backgroundColor: i < S.st ? mix(c.fg, c.fill2, 0.45) : i === S.st ? c.accent : c.fill2 }} />
                  <T size={11.5} w={i === S.st ? 600 : 400} color={i === S.st ? c.fg : c.muted} style={{ textAlign: "center" }}>
                    {l}
                  </T>
                </View>
              ))}
            </View>
            <View style={{ flexDirection: "row", gap: 8, marginTop: 12 }}>
              <View style={{ marginTop: 1 }}>
                <Icon id="d-cycle" size={15} color={c.muted} />
              </View>
              <T size={13} muted lh={1.4} style={{ flex: 1 }}>
                {S.st >= 4 ? "Done. Shipped with the change request that closed it." : "Moves to In review when a linked change request is ready, and to Done when it merges."}
              </T>
            </View>
          </Card>
        </Sec>

        <Sec>
          <Card style={{ gap: 10 }}>
            {X.d.map((b, i) => (b[0] === "p" ? <Rich key={i} text={b[1]} size={16} /> : <Bullets key={i} size={16} items={b[1].map((t, k) => <Rich key={k} text={t} size={16} />)} />))}
          </Card>
        </Sec>

        <Sec>
          <Group>
            {(
              [
                ["Assignee", <View key="a" style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>{X.who[1] ? <Image source={PEOPLE[X.who[1]]} style={{ width: 24, height: 24, borderRadius: 12 }} /> : <Icon id="d-agent" size={17} />}<T size={15} w={500}>{X.who[0]}</T></View>],
                ["Cycle", <View key="c" style={{ flexDirection: "row", alignItems: "center", gap: 8 }}><Icon id="d-cycle" size={17} /><T size={15} w={500}>{X.cyc}</T></View>],
                ["Project", <View key="p" style={{ flexDirection: "row", alignItems: "center", gap: 8 }}><Icon id="d-board" size={17} /><T size={15} w={500}>{X.proj}</T></View>],
                ["Labels", <View key="l" style={{ flexDirection: "row", gap: 8 }}>{X.lbl.map((l) => <Lb key={l}>{l}</Lb>)}</View>],
                ["Branch", <T key="b" mono size={13} numberOfLines={1} style={{ flex: 1 }}>{X.br}</T>],
              ] as [string, React.ReactNode][]
            ).map(([k, v], i) => (
              <Cell key={k} first={i === 0} flush minHeight={48}>
                <T size={15} muted style={{ width: 92 }}>
                  {k}
                </T>
                <View style={{ flex: 1, minWidth: 0, flexDirection: "row" }}>{v}</View>
              </Cell>
            ))}
          </Group>
        </Sec>

        <Sec title="Linked">
          <Group>
            {X.linked.map(([h, ic, t, s, d], i) => (
              <Cell key={t} first={i === 0} left={<Ic id={ic} />} title={t} sub={s} right={<Dot kind={d} />} chevron onPress={() => go(h)} />
            ))}
          </Group>
        </Sec>

        {X.subs.length > 0 && (
          <Sec>
            <View style={{ flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", paddingHorizontal: 4, paddingBottom: 8 }}>
              <T size={20} w={650} ls={-0.025}>
                Sub-issues
              </T>
              <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
                <T size={13} muted>
                  {doneSubs} of {X.subs.length}
                </T>
                <View style={{ width: 60, height: 5, borderRadius: 3, backgroundColor: c.fill2, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: "transparent" }}>
                  <View style={{ width: `${(doneSubs / X.subs.length) * 100}%`, height: "100%", backgroundColor: c.accent }} />
                </View>
              </View>
            </View>
            <Group>
              {X.subs.map(([t], i) => {
                const on = !!S.subs[i];
                return (
                  <Cell
                    key={t}
                    first={i === 0}
                    minHeight={48}
                    onPress={() => setS((s) => ({ ...s, subs: s.subs.map((x, k) => (k === i ? !x : x)) }))}
                    left={
                      <View accessibilityRole="checkbox" accessibilityState={{ checked: on }} style={{ width: 22, height: 22, borderRadius: 11, alignItems: "center", justifyContent: "center", backgroundColor: on ? c.fg : "transparent", borderWidth: on ? 0 : 1.5, borderColor: c.muted }}>
                        <View style={{ opacity: on ? 1 : 0 }}>
                          <Icon id="m-tick" size={13} color={c.bg} />
                        </View>
                      </View>
                    }
                    title={<T w={500} color={on ? c.muted : c.fg} style={on ? { textDecorationLine: "line-through" } : undefined}>{t}</T>}
                    sub={<T mono size={13.5} muted>{`${id}-${i + 1}`}</T>}
                  />
                );
              })}
            </Group>
          </Sec>
        )}

        <Sec>
          <Press scale={0.98} onPress={() => go("agent.html")} accessibilityRole="link" style={{ flexDirection: "row", alignItems: "center", gap: 12, padding: 14, borderRadius: 18, backgroundColor: c.fg }}>
            <Icon id="d-agent" size={24} color={c.bg} />
            <View style={{ flex: 1 }}>
              <T size={15.5} w={600} color={c.bg}>
                {agent ? "Agent session 7f3b is waiting for you" : "Hand it to an agent"}
              </T>
              <T size={13} color={c.bg} style={{ opacity: 0.7 }}>
                {agent ? "It wants to push fix/lx-127 and open #48." : "Runs in a sandbox. You approve before it pushes."}
              </T>
            </View>
            <Icon id="d-chev-r" size={20} color={c.bg} />
          </Press>
        </Sec>

        <Sec title="Activity">
          {[...X.act, ...S.cm.map((text) => ({ kind: "c" as const, who: "hallelx2", img: "men-32" as const, text, when: "just now", me: true }))].map((a, i) =>
            a.kind === "ev" ? (
              <View key={i} style={{ flexDirection: "row", alignItems: "center", gap: 8, marginTop: 14, marginLeft: 6 }}>
                <Icon id={a.icon} size={15} />
                <T size={13.5} muted style={{ flex: 1 }}>
                  <T size={13.5} w={600}>
                    {a.who}
                  </T>{" "}
                  {a.what} · {a.when}
                </T>
              </View>
            ) : (
              <View key={i} style={{ flexDirection: "row", gap: 10, marginTop: 16 }}>
                <Image source={PEOPLE[a.img]} style={{ width: 32, height: 32, borderRadius: 16 }} />
                <View style={{ flex: 1 }}>
                  <T size={14} muted>
                    <T size={14} w={600}>
                      {a.who}
                    </T>{" "}
                    · {a.when}
                  </T>
                  <View style={[{ marginTop: 6, paddingVertical: 12, paddingHorizontal: 14, borderTopLeftRadius: 4, borderTopRightRadius: 18, borderBottomLeftRadius: 18, borderBottomRightRadius: 18, backgroundColor: "me" in a ? c.fg : c.surface }, !("me" in a) && scheme === "light" && { borderWidth: StyleSheet.hairlineWidth, borderColor: c.line }]}>
                    <Rich text={a.text} color={"me" in a ? c.bg : undefined} />
                  </View>
                </View>
              </View>
            ),
          )}
        </Sec>
      </Screen>
    </KeyboardAvoidingView>
  );

}

function Pill({ children, onPress, solid }: { children: React.ReactNode; onPress?: () => void; solid?: boolean }) {
  const { c } = useTheme();
  return (
    <Press onPress={onPress} disabled={!onPress} style={{ flexDirection: "row", alignItems: "center", gap: 7, height: 34, paddingHorizontal: 13, borderRadius: 17, backgroundColor: solid ? c.fg : c.surface, borderWidth: solid ? 0 : 1, borderColor: c.line }}>
      {children}
    </Press>
  );
}
