// Home, ported from design-source/mobile/home.html.
import { Image } from "expo-image";
import { useState } from "react";
import { ScrollView, StyleSheet, TextInput, View } from "react-native";
import { FAVOURITES, FRESH, MY_WORK, NEEDS, RECENT, type Activity, type Need } from "@/mock/home";
import { useGo } from "@/nav";
import { mix, useTheme } from "@/theme/theme";
import { Icon, type IconId } from "@/ui/Icon";
import { Av, Btn, Chip, Cell, Dot, Group, Ic, Press, Sec, Sev } from "@/ui/kit";
import { ME, PEOPLE, type Person } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

const CARD_W = 292;
const GAP = 12;

export default function Home() {
  const { c } = useTheme();
  const go = useGo();
  const toast = useToast();
  const [page, setPage] = useState(0);
  const [feed, setFeed] = useState<Activity[]>(RECENT);
  const [sheet, setSheet] = useState<null | "new" | "new-issue" | "switch">(null);

  const refresh = () => {
    if (feed[0] !== FRESH) {
      setFeed([FRESH, ...feed]);
      toast("1 new update", "d-bell");
    } else toast("You’re up to date", "d-okc");
  };

  return (
    <Screen
      title="Home"
      tabs
      onRefresh={refresh}
      left={
        <NavBtn label="Switch account" onPress={() => setSheet("switch")}>
          <Image source={PEOPLE[ME]} style={{ width: 32, height: 32, borderRadius: 16 }} />
        </NavBtn>
      }
      right={<NavBtn icon="d-plus" label="New" onPress={() => setSheet("new")} />}
      overlay={
        <>
          <NewSheet open={sheet === "new"} onClose={() => setSheet(null)} onIssue={() => setSheet("new-issue")} />
          <NewIssueSheet open={sheet === "new-issue"} onClose={() => setSheet(null)} />
          <SwitchSheet open={sheet === "switch"} onClose={() => setSheet(null)} />
        </>
      }
    >
      {/* .greet */}
      <View style={{ flexDirection: "row", alignItems: "center", gap: 10, paddingHorizontal: 20, marginTop: 2 }}>
        <Dot kind="run" />
        <T size={15} muted style={{ flex: 1 }}>
          <T size={15} w={600}>
            3 things
          </T>{" "}
          need you. ci #319 is running on{" "}
          <T size={15} w={600}>
            feat/dag
          </T>
          .
        </T>
      </View>

      {/* Needs you: snap carousel with a pager */}
      <Sec title="Needs you" small={`${page + 1} of ${NEEDS.length}`} flush>
        <ScrollView
          horizontal
          showsHorizontalScrollIndicator={false}
          snapToInterval={CARD_W + GAP}
          decelerationRate="fast"
          contentContainerStyle={{ paddingHorizontal: 20, paddingBottom: 4, gap: GAP }}
          onScroll={(e) => setPage(Math.max(0, Math.min(NEEDS.length - 1, Math.round(e.nativeEvent.contentOffset.x / (CARD_W + GAP)))))}
          scrollEventThrottle={16}
        >
          {NEEDS.map((n) => (
            <NeedCard key={n.href} need={n} onPress={() => go(n.href)} />
          ))}
        </ScrollView>
        <View style={{ flexDirection: "row", justifyContent: "center", gap: 6, marginTop: 12 }} accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
          {NEEDS.map((_, k) => (
            <View key={k} style={{ width: k === page ? 18 : 6, height: 6, borderRadius: 3, backgroundColor: k === page ? c.fg : c.fill2 }} />
          ))}
        </View>
      </Sec>

      <Sec title="My work">
        <Group>
          {MY_WORK.map((w, i) => (
            <Cell
              key={w.href}
              first={i === 0}
              left={<Ic id={w.icon} />}
              title={w.title}
              val={
                w.live ? (
                  <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
                    <Dot kind="run" />
                    <T size={15} muted tnum>
                      {w.val}
                    </T>
                  </View>
                ) : (
                  w.val
                )
              }
              chevron
              onPress={() => go(w.href)}
            />
          ))}
        </Group>
      </Sec>

      <Sec title="Favourites" actionLabel="Edit" action={() => toast("Drag to reorder, swipe to remove.", "d-edit")}>
        <Group>
          {FAVOURITES.map((f, i) => (
            <Cell
              key={f.repo}
              first={i === 0}
              left={<RepoAv av={f.av} />}
              title={
                <T mono={500} size={15} numberOfLines={1}>
                  {f.repo}
                </T>
              }
              sub={
                <View style={{ flexDirection: "row", alignItems: "center", gap: 6, marginTop: 1 }}>
                  <Dot kind={f.ci} />
                  <T size={13} muted numberOfLines={1}>
                    {f.sub}
                  </T>
                </View>
              }
              chevron
              onPress={() => go(f.href)}
            />
          ))}
        </Group>
      </Sec>

      <Sec title="Recent">
        <Group>
          {feed.map((a, i) => (
            <ActivityRow key={a.small + i} a={a} first={i === 0} />
          ))}
        </Group>
      </Sec>
    </Screen>
  );
}

/* .need: a card in the carousel; the first is inverted (.need.dark) */
function NeedCard({ need: n, onPress }: { need: Need; onPress: () => void }) {
  const { c, scheme } = useTheme();
  const bg = n.dark ? c.fg : c.surface;
  const fg = n.dark ? c.bg : c.fg;
  const dim = n.dark ? mix(c.bg, c.fg, 0.62) : c.muted;
  return (
    <Press
      scale={0.98}
      onPress={onPress}
      accessibilityRole="link"
      style={[
        { width: CARD_W, minHeight: 172, padding: 16, borderRadius: 22, backgroundColor: bg, gap: 10 },
        !n.dark && scheme === "light" && { borderWidth: StyleSheet.hairlineWidth, borderColor: c.line, shadowColor: "#000", shadowOpacity: 0.08, shadowRadius: 12, shadowOffset: { width: 0, height: 8 }, elevation: 2 },
      ]}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <Icon id={n.icon} size={16} color={fg} />
        <T size={13} color={dim}>
          {n.ctx}
        </T>
        <View style={{ flex: 1 }} />
        {n.tag.live ? <Dot kind="run" /> : <Sev high={n.tag.high} color={n.dark ? dim : undefined}>{n.tag.text}</Sev>}
      </View>
      <T size={17} w={600} lh={1.3} ls={-0.02} color={fg} numberOfLines={2}>
        {n.title}
      </T>
      <T size={14} color={dim}>
        {n.why.map(([t, b], i) =>
          b ? (
            <T key={i} size={14} w={550} color={fg}>
              {t}
            </T>
          ) : t === "planner.rs" ? (
            <T key={i} mono size={12.5} color={dim}>
              {t}
            </T>
          ) : (
            t
          ),
        )}
      </T>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8, marginTop: "auto" }}>
        {n.people && (
          <View style={{ flexDirection: "row" }}>
            {n.people.map((p, i) => (
              <Image key={p} source={PEOPLE[p]} style={{ width: 24, height: 24, borderRadius: 12, borderWidth: 2, borderColor: bg, marginLeft: i ? -7 : 0 }} />
            ))}
          </View>
        )}
        <T size={13} color={n.footMuted ? dim : fg}>
          {n.foot}
        </T>
        <View style={{ flex: 1 }} />
        <Btn kind="soft" sm onPress={onPress} bg={n.dark ? mix(c.bg, c.fg, 0.16) : undefined} fg={n.dark ? c.bg : undefined}>
          {n.action}
        </Btn>
      </View>
    </Press>
  );
}

/* .repo-av */
function RepoAv({ av, size = 34, radius = 10 }: { av: IconId | Person; size?: number; radius?: number }) {
  const { c } = useTheme();
  const isPerson = av in PEOPLE;
  return (
    <View style={{ width: size, height: size, borderRadius: radius, backgroundColor: c.fg, alignItems: "center", justifyContent: "center", overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: "transparent" }}>
      {isPerson ? <Image source={PEOPLE[av as Person]} style={{ width: size, height: size }} /> : <Icon id={av as IconId} size={size * 0.59} color={c.bg} />}
    </View>
  );
}

/* .act */
function ActivityRow({ a, first }: { a: Activity; first: boolean }) {
  const { c } = useTheme();
  return (
    <View style={[{ flexDirection: "row", gap: 12, paddingVertical: 12, paddingHorizontal: 16 }, !first && { borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: c.line }]}>
      <Av who={a.who} />
      <View style={{ flex: 1, minWidth: 0 }}>
        <T size={15}>
          {a.line.map(([t, k], i) =>
            k === "b" ? (
              <T key={i} size={15} w={600}>
                {t}
              </T>
            ) : k === "o" ? (
              <T key={i} mono size={13.5}>
                {t}
              </T>
            ) : (
              t
            ),
          )}
        </T>
        {a.commits && (
          <View style={{ marginTop: 8, gap: 4 }}>
            {a.commits.map(([sha, msg]) => (
              <T key={sha} size={13.5} color={c.ink2} numberOfLines={1}>
                <T mono size={12.5} muted>
                  {sha}
                </T>
                {"  "}
                {msg}
              </T>
            ))}
          </View>
        )}
        <T size={13} muted style={{ marginTop: 2 }}>
          {a.small}
        </T>
      </View>
    </View>
  );
}

function SheetIc({ id }: { id: IconId }) {
  return <Ic id={id} />;
}

function NewSheet({ open, onClose, onIssue }: { open: boolean; onClose: () => void; onIssue: () => void }) {
  const toast = useToast();
  const say = (m: string, i: IconId) => () => {
    onClose();
    toast(m, i);
  };
  return (
    <Sheet open={open} onClose={onClose} title="New">
      <Opt left={<SheetIc id="d-issue" />} title="Issue" sub="Track a bug, a task or an idea" onPress={onIssue} />
      <Opt left={<SheetIc id="i-cr" />} title="Change request" sub="From a branch you’ve pushed" onPress={say("Push a branch with bit, then open it from here.", "i-cr")} />
      <Opt left={<SheetIc id="d-agent" />} title="Agent session" sub="Hand an issue to an agent in a sandbox" onPress={say("Agent sessions start from an issue. Open LX-127 to try.", "d-agent")} />
      <Opt
        left={<SheetIc id="i-repo" />}
        title="Repository"
        sub={
          <T size={13.5} muted style={{ marginTop: 1 }}>
            Or run <T mono size={13}>bit init</T> on your machine
          </T>
        }
        onPress={say("Repositories are created from the web or with bit init.", "i-repo")}
      />
    </Sheet>
  );
}

const PRIO = ["No priority", "Urgent", "High", "Medium", "Low"];
const STATE = ["Todo", "In progress", "Backlog"];

function NewIssueSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { c } = useTheme();
  const toast = useToast();
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [prio, setPrio] = useState(0);
  const [state, setState] = useState(0);
  const [me, setMe] = useState(false);
  const create = () => {
    onClose();
    toast(`LX-142 created: ${title.trim()}`, "d-issue");
    setTitle("");
    setBody("");
  };
  const field = { paddingVertical: 13, paddingHorizontal: 14, borderRadius: 14, backgroundColor: c.fill, fontSize: 16, fontFamily: "Geist_400Regular", color: c.fg };
  return (
    <Sheet
      open={open}
      onClose={onClose}
      header={
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingHorizontal: 20, paddingBottom: 8 }}>
          <NavBtn onPress={onClose} label="Cancel">
            <T size={17}>Cancel</T>
          </NavBtn>
          <T size={17} w={650} ls={-0.025} accessibilityRole="header">
            New issue
          </T>
          <NavBtn onPress={title.trim() ? create : undefined} label="Create">
            <T size={17} w={600} color={c.accentText} style={{ opacity: title.trim() ? 1 : 0.4 }}>
              Create
            </T>
          </NavBtn>
        </View>
      }
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: 13, paddingBottom: 12 }}>
        <RepoAv av="d-mark" size={26} radius={8} />
        <T mono={500} size={14}>
          lorx/lorx
        </T>
      </View>
      <TextInput value={title} onChangeText={setTitle} placeholder="Title" placeholderTextColor={c.muted} accessibilityLabel="Title" autoFocus style={field} />
      <TextInput value={body} onChangeText={setBody} placeholder="Describe it. Markdown works." placeholderTextColor={c.muted} accessibilityLabel="Description" multiline textAlignVertical="top" style={[field, { marginTop: 10, minHeight: 120, lineHeight: 23 }]} />
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 14 }}>
        <Chip label={PRIO[prio]} pressed={prio > 0} onPress={() => setPrio((prio + 1) % PRIO.length)} />
        <Chip label={STATE[state]} pressed={state > 0} onPress={() => setState((state + 1) % STATE.length)} />
        <Chip label="Labels" onPress={() => toast("Labels: bug, runner, planner, docs", "d-tag")} />
        <Chip label={me ? "hallelx2" : "Assign to me"} pressed={me} onPress={() => setMe(!me)} />
      </View>
    </Sheet>
  );
}

function SwitchSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { c } = useTheme();
  const toast = useToast();
  return (
    <Sheet open={open} onClose={onClose} title="Accounts">
      <Opt left={<Av who={ME} size={40} />} title="hallelx2" sub="lorx.dev · signed in with a passkey" checked />
      <Opt
        left={
          <View style={{ width: 40, height: 40, borderRadius: 20, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}>
            <Icon id="d-plus" size={20} />
          </View>
        }
        title="Add account"
        sub="Another account or a self-hosted server"
        onPress={() => {
          onClose();
          toast("Add another Lorx account or a self-hosted server.", "d-user-plus");
        }}
      />
    </Sheet>
  );
}
