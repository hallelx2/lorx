// Change request #42, ported from design-source/mobile/cr.html: conversation, files, checks, review and merge.
import MaskedView from "@react-native-masked-view/masked-view";
import * as Clipboard from "expo-clipboard";
import { Image } from "expo-image";
import { LinearGradient } from "expo-linear-gradient";
import * as LocalAuthentication from "expo-local-authentication";
import { useLocalSearchParams } from "expo-router";
import { useEffect, useRef, useState } from "react";
import { Share, StyleSheet, TextInput, View } from "react-native";
import { Gesture, GestureDetector } from "react-native-gesture-handler";
import Animated, { Easing, interpolate, runOnJS, useAnimatedStyle, useSharedValue, withRepeat, withTiming } from "react-native-reanimated";
import { APPLY_F1, CHECK_TIMES, FILES, FINDINGS, METHODS, type ChangedFile, type Finding } from "@/mock/cr";
import { useGo } from "@/nav";
import { RUN_JOBS, useApp } from "@/state/app";
import { mix, useTheme } from "@/theme/theme";
import { Icon, type IconId } from "@/ui/Icon";
import { Btn, Cell, Group, Ic, Lb, Press, Sec, Seg, Sev, Tgl, tap } from "@/ui/kit";
import { ME, PEOPLE } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { B, Bubble, Bullets, C, DiffRow, Event, Msg, P } from "@/ui/thread";
import { T } from "@/ui/T";
import type Reanimated from "react-native-reanimated";
import { useToast } from "@/ui/Toast";

type Pane = "conv" | "files" | "checks";
type Review = "Approved" | "Commented" | "Changes requested";

export default function ChangeRequest() {
  const { c } = useTheme();
  const go = useGo();
  const toast = useToast();
  const { cr, setCr, progress, run } = useApp();
  const params = useLocalSearchParams<{ tab?: string }>();
  const [pane, setPane] = useState<Pane>(params.tab === "files" || params.tab === "checks" ? params.tab : "conv");
  const [sheet, setSheet] = useState<null | "review" | "merge" | "more">(null);
  const [rx, setRx] = useState<[boolean, number][]>([[true, 3], [false, 2]]);
  const scroll = useRef<Reanimated.ScrollView>(null);

  const openFindings = FINDINGS.filter((f) => !cr.resolved.includes(f.id));
  const openHigh = FINDINGS.some((f) => f.sev === "high" && !cr.resolved.includes(f.id));
  const done = progress >= 1;
  const cancelled = run.cancelled != null;

  // Auto-merge is one piece of state: armed once, merged once, when ci #319 passes.
  useEffect(() => {
    if (cr.autoMerge && done && !cr.merged) {
      setCr((s) => ({ ...s, merged: true, autoMerge: false }));
      toast("ci #319 passed. Merged #42 into main.", "i-merge");
    }
  }, [cr.autoMerge, done, cr.merged, setCr, toast]);

  const resolve = (id: string, applied: boolean) => {
    setCr((s) => ({ ...s, resolved: [...s.resolved, id], applied: applied ? [...s.applied, id] : s.applied }));
    toast(applied ? "Suggestion committed to feat/dag as 9b1f2e4. ci restarts." : "Finding resolved", applied ? "i-commit" : "d-okc");
  };

  const mergeLabel = openHigh ? "Resolve 1 finding" : cancelled ? "Checks cancelled" : cr.autoMerge ? "Merging when ready" : done ? "Merge" : "Merge when ready";
  const onMerge = () => {
    if (done) setSheet("merge");
    else {
      setCr((s) => ({ ...s, autoMerge: true }));
      toast("Auto-merge on. #42 merges when ci #319 passes.", "i-merge");
    }
  };

  const header = (
    <View style={{ paddingTop: 4 }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 5, height: 26, paddingHorizontal: 10, borderRadius: 13, backgroundColor: cr.merged ? c.accent : c.fg }}>
          <Icon id={cr.merged ? "i-merge" : "i-cr"} size={14} color={cr.merged ? c.onFill : c.bg} />
          <T size={13} w={600} color={cr.merged ? c.onFill : c.bg} lh={1.2}>
            {cr.merged ? "Merged" : "Open"}
          </T>
        </View>
        <T mono size={14} muted>
          lorx/lorx #42
        </T>
      </View>
      <T size={26} lh={1.18} w={700} ls={-0.03} style={{ marginTop: 10 }} accessibilityRole="header">
        Planner: run jobs as a DAG
      </T>
      <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 6, marginTop: 12 }}>
        <Image source={PEOPLE["women-21"]} style={{ width: 22, height: 22, borderRadius: 11 }} />
        <T size={14.5} muted>
          <T size={14.5} w={600}>
            tomi
          </T>{" "}
          wants to merge
        </T>
        <BranchPill name="feat/dag" />
        <Icon id="i-right" size={14} color={c.muted} />
        <BranchPill name="main" />
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 12 }}>
        <LinkPill icon="s-prog" label="LX-123" onPress={() => go("issue.html")} />
        <LinkPill icon="d-list" label="Stack 1 of 2 · #43 next" onPress={() => go("list.html?kind=cr")} />
      </View>
    </View>
  );

  const tabs = (
    <View style={{ paddingVertical: 10, paddingHorizontal: 16 }}>
      <Seg<Pane>
        options={[
          ["conv", "Conversation"],
          ["files", "Files 6"],
          ["checks", `Checks ${done ? 6 : `${Math.min(5, Math.floor(progress * 6))}/6`}`],
        ]}
        value={pane}
        onChange={setPane}
      />
    </View>
  );

  return (
    <Screen
      title="#42 Planner: run jobs as a DAG"
      back="Back"
      largeContent={header}
      stickyBar={tabs}
      scrollRef={scroll}
      right={<NavBtn icon="d-dots" label="More" onPress={() => setSheet("more")} />}
      dock={
        cr.merged ? (
          <>
            <Btn kind="soft" style={{ flex: 1 }} onPress={() => go("list.html?kind=cr")}>
              Open #43 next
            </Btn>
            <Btn style={{ flex: 1 }} onPress={() => toast("bit sync: switched to main and pulled 5c0e7d1", "i-terminal")}>
              bit sync
            </Btn>
          </>
        ) : (
          <>
            <Btn kind="soft" style={{ flex: 0.8 }} onPress={() => setSheet("review")}>
              Review
            </Btn>
            <Btn kind="accent" style={{ flex: 1 }} disabled={openHigh || cancelled || cr.autoMerge} onPress={onMerge}>
              {mergeLabel}
            </Btn>
          </>
        )
      }
      overlay={
        <>
          <ReviewSheet open={sheet === "review"} onClose={() => setSheet(null)} />
          <MergeSheet open={sheet === "merge"} onClose={() => setSheet(null)} onMerged={(del) => { setCr((s) => ({ ...s, merged: true })); setSheet(null); scroll.current?.scrollTo({ y: 0, animated: true }); toast(`Merged #42 into main${del ? ". Deleted feat/dag." : ""}`, "i-merge"); }} />
          <Sheet open={sheet === "more"} onClose={() => setSheet(null)} title="#42">
            <Opt left={<Icon id="m-share" size={22} />} title="Share" onPress={() => Share.share({ message: "https://lorx.dev/lorx/lorx/cr/42" }).catch(() => {})} />
            <Opt left={<Icon id="i-terminal" size={22} />} title="Check out on your machine" sub={<T mono size={13} muted>bit switch feat/dag</T>} onPress={() => { Clipboard.setStringAsync("bit switch feat/dag").catch(() => {}); setSheet(null); toast("Copied: bit switch feat/dag", "i-terminal"); }} />
            <Opt left={<Icon id="d-bell" size={22} />} title="Subscribe" onPress={() => { setSheet(null); toast("You’ll be notified about #42", "d-bell"); }} />
            <Opt left={<Icon id="d-edit" size={22} />} title="Convert to draft" onPress={() => { setSheet(null); toast("Marked as draft", "d-edit"); }} />
          </Sheet>
        </>
      }
    >
      <View style={{ paddingTop: 4, paddingHorizontal: 16 }}>
        {pane === "conv" && (
          <>
            <Msg who="women-21" whoLine={<><B>tomi</B> · 3 hours ago</>}>
              <Bubble>
                <P>
                  Jobs used to run in declaration order. Now the planner builds a graph from <C>needs:</C> and starts each job the moment its needs are done.
                </P>
                <Bullets items={["Ready jobs are scheduled in topological order", "A failure cancels everything downstream", "Diamond graphs are tested"]} />
                <P>ci on this branch drops from 3m 10s to 1m 24s.</P>
              </Bubble>
              <View style={{ flexDirection: "row", gap: 6, marginTop: 8 }}>
                {(["+1", "ship it"] as const).map((label, i) => (
                  <Press
                    key={label}
                    onPress={() => { tap("select"); setRx((r) => r.map((x, k) => (k === i ? [!x[0], x[1] + (x[0] ? -1 : 1)] : x))); }}
                    accessibilityRole="button"
                    accessibilityState={{ selected: rx[i][0] }}
                    style={{ height: 28, paddingHorizontal: 10, borderRadius: 14, borderWidth: rx[i][0] ? 1.5 : 1, borderColor: rx[i][0] ? c.fg : c.line, justifyContent: "center" }}
                  >
                    <T size={13} w={rx[i][0] ? 600 : 400}>
                      {label} · {rx[i][1]}
                    </T>
                  </Press>
                ))}
              </View>
            </Msg>
            <Event icon="i-commit">
              <B>tomi</B> pushed 3 commits · <T mono size={12.5} muted>a41c9e2</T>
            </Event>
            <Msg bot="d-sparkle" whoLine={<><B>Review engine</B> · 2 hours ago</>}>
              <Summary icon="i-review" title={openFindings.length ? `${openFindings.length} open finding${openFindings.length > 1 ? "s" : ""}${openHigh ? " · 1 high" : ""}` : "All findings resolved"}>
                Read 6 files and 214 lines. Merging waits on the high one.
              </Summary>
              {FINDINGS.map((f) => (
                <FindingCard key={f.id} f={f} resolved={cr.resolved.includes(f.id)} applied={cr.applied.includes(f.id)} onApply={() => resolve(f.id, true)} onResolve={() => resolve(f.id, false)} onExplain={() => toast("Asked the engine to explain in a reply", "d-sparkle")} />
              ))}
            </Msg>
            <Msg who="women-68" whoLine={<><B>anna</B> approved · 1 hour ago</>}>
              <Bubble>
                <P>Looks right to me. Once the lease issue the engine found is fixed, ship it. The diamond test is a nice touch.</P>
              </Bubble>
            </Msg>
            <Event icon="i-eye">
              <B>anna</B> asked <B>you</B> to review
            </Event>
            {cr.review && (
              <Event icon={cr.review === "Approved" ? "d-okc" : cr.review === "Commented" ? "i-chat" : "d-edit"}>
                <B>You</B> {cr.review.toLowerCase()}
                {cr.rtext ? `: “${cr.rtext}”` : ""} · just now
              </Event>
            )}
            {cr.merged && (
              <Event icon="i-merge">
                <B>You</B> merged into <T mono size={12.5} muted>main</T> as <T mono size={12.5} muted>5c0e7d1</T> · just now
              </Event>
            )}
            <Sec title="Reviewers" flush style={{ marginTop: 22, paddingHorizontal: 0 }}>
              <Group>
                <Cell first left={<Image source={PEOPLE["women-68"]} style={{ width: 30, height: 30, borderRadius: 15 }} />} title="anna" val="Approved" />
                <Cell left={<Image source={PEOPLE[ME]} style={{ width: 30, height: 30, borderRadius: 15 }} />} title="You" val={cr.review ?? "Waiting"} />
                <Cell left={<View style={{ width: 30, height: 30, borderRadius: 15, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}><Icon id="d-sparkle" size={18} /></View>} title="Review engine" val={openFindings.length ? `${openFindings.length} open finding${openFindings.length > 1 ? "s" : ""}` : "Satisfied"} />
              </Group>
            </Sec>
          </>
        )}

        {pane === "files" && (
          <>
            <Summary icon="d-file" title={`${cr.viewed.length} of 6 viewed`} style={{ marginTop: 4 }}>
              <T mono size={12.5} muted>
                +214 −61
              </T>
            </Summary>
            {FILES.map((f, i) => (
              <FileDiff
                key={f.n}
                f={f}
                startOpen={i === 0}
                viewed={cr.viewed.includes(i)}
                onViewed={(on) => setCr((s) => ({ ...s, viewed: on ? [...s.viewed, i] : s.viewed.filter((x) => x !== i) }))}
                applied={cr.applied}
                resolved={cr.resolved}
              />
            ))}
          </>
        )}

        {pane === "checks" && (
          <>
            <Summary icon={cancelled ? "d-stop" : done ? "d-okc" : "d-run"} title={cancelled ? "ci #319 was cancelled" : done ? "All checks passed" : `ci #319 · ${Math.min(5, Math.floor(progress * 6))} of ${RUN_JOBS.length} done`} style={{ marginTop: 4 }}>
              {cancelled ? "Re-run it from the run screen before merging" : done ? "6 jobs in 1m 24s on the warm pool" : "Started by tomi’s push 2 minutes ago"}
            </Summary>
            <Group style={{ marginTop: 10 }}>
              {RUN_JOBS.map((j, i) => {
                const k = Math.min(RUN_JOBS.length - 1, Math.floor(progress * RUN_JOBS.length));
                const st = done || i < k ? "ok" : cancelled ? "skip" : i === k ? "run" : "wait";
                return (
                  <Cell
                    key={j}
                    first={i === 0}
                    left={<Icon id={st === "ok" ? "d-okc" : st === "run" ? "d-run" : st === "skip" ? "d-skip" : "d-wait"} size={20} />}
                    title={<T mono={500} size={14.5}>{j}</T>}
                    sub={st === "ok" ? "passed" : st === "skip" ? "cancelled" : st === "run" ? "running on warm/ubuntu-24.04" : `waiting for ${i === 5 ? "test, lint" : RUN_JOBS[i - 1]}`}
                    val={<T mono size={13} muted>{st === "ok" ? CHECK_TIMES[i] : ""}</T>}
                    onPress={() => go("run.html")}
                  />
                );
              })}
              <Cell
                left={<Icon id={openHigh ? "d-fail" : "d-okc"} size={20} />}
                title={<T mono={500} size={14.5}>review engine</T>}
                sub={openHigh ? "1 high finding is open" : "no open high findings"}
                onPress={() => { setPane("conv"); scroll.current?.scrollTo({ y: 0, animated: true }); }}
              />
            </Group>
            <Group style={{ marginTop: 14 }}>
              <Cell first left={<Ic id="i-shield" />} title="Branch rules for main" sub="1 approval, checks pass, no open high findings" />
            </Group>
          </>
        )}
      </View>
    </Screen>
  );

}

function Summary({ icon, title, children, style }: { icon: IconId; title: string; children: React.ReactNode; style?: object }) {
  const { c } = useTheme();
  return (
    <View style={[{ flexDirection: "row", alignItems: "center", gap: 10, padding: 14, borderRadius: 18, backgroundColor: c.fill, marginTop: 14 }, style]}>
      <Icon id={icon} size={22} />
      <View style={{ flex: 1 }}>
        <T size={15.5} w={600}>
          {title}
        </T>
        {typeof children === "string" ? (
          <T size={14} muted lh={1.4}>
            {children}
          </T>
        ) : (
          children
        )}
      </View>
    </View>
  );
}

function BranchPill({ name }: { name: string }) {
  const { c } = useTheme();
  return (
    <View style={{ height: 24, paddingHorizontal: 8, borderRadius: 7, backgroundColor: c.fill2, justifyContent: "center" }}>
      <T mono={500} size={12.5} lh={1.2}>
        {name}
      </T>
    </View>
  );
}

function LinkPill({ icon, label, onPress }: { icon: IconId; label: string; onPress: () => void }) {
  const { c } = useTheme();
  return (
    <Press onPress={onPress} accessibilityRole="link" style={{ flexDirection: "row", alignItems: "center", gap: 6, height: 30, paddingHorizontal: 11, borderRadius: 15, borderWidth: 1, borderColor: c.line }}>
      <Icon id={icon} size={15} />
      <T size={13.5} w={500} lh={1.2}>
        {label}
      </T>
    </Press>
  );
}

function FindingCard({ f, resolved, applied, onApply, onResolve, onExplain }: { f: Finding; resolved: boolean; applied: boolean; onApply: () => void; onResolve: () => void; onExplain: () => void }) {
  const { c, scheme } = useTheme();
  return (
    <View style={[{ marginTop: 10, borderRadius: 18, backgroundColor: c.surface, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: scheme === "light" ? c.line : "transparent" }, resolved && { opacity: 0.55 }]}>
      {f.sev === "high" && <View style={{ position: "absolute", left: 0, top: 0, bottom: 0, width: 3, backgroundColor: c.bad }} />}
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8, paddingTop: 12, paddingHorizontal: 14 }}>
        <Sev high={f.sev === "high"}>{f.sev}</Sev>
        <T mono size={12.5} muted>
          {f.loc}
        </T>
        <View style={{ flex: 1 }} />
        {resolved && <Lb>{applied ? "Applied" : "Resolved"}</Lb>}
      </View>
      <T size={15.5} w={600} lh={1.35} ls={-0.015} style={[{ paddingTop: 6, paddingHorizontal: 14 }, resolved && { textDecorationLine: "line-through", textDecorationColor: c.muted, paddingBottom: 14 }]}>
        {f.h}
      </T>
      {!resolved && (
        <>
          <T size={14.5} lh={1.45} muted style={{ paddingTop: 4, paddingHorizontal: 14 }}>
            {f.p}
          </T>
          {f.sug && (
            <View style={{ marginTop: 10, marginHorizontal: 14, borderRadius: 12, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: "transparent" }}>
              {f.sug.map(([k, n, t], i) => (
                <DiffRow key={i} kind={k} a={k === "del" ? n : undefined} b={k === "add" ? n : undefined} text={t} />
              ))}
            </View>
          )}
          <View style={{ flexDirection: "row", gap: 8, paddingTop: 12, paddingHorizontal: 14, paddingBottom: 14 }}>
            {f.sug && (
              <Btn sm onPress={onApply}>
                Apply suggestion
              </Btn>
            )}
            <Btn kind="soft" sm onPress={onResolve}>
              Resolve
            </Btn>
            <Btn kind="soft" sm onPress={onExplain}>
              Explain
            </Btn>
          </View>
        </>
      )}
    </View>
  );
}

/* .fl: a changed file, collapsible, with a Viewed checkbox and change bars */
function FileDiff({ f, startOpen, viewed, onViewed, applied, resolved }: { f: ChangedFile; startOpen: boolean; viewed: boolean; onViewed: (on: boolean) => void; applied: string[]; resolved: string[] }) {
  const { c, scheme } = useTheme();
  const [open, setOpen] = useState(startOpen);
  const ka = Math.round((f.a / (f.a + f.d)) * 5);
  return (
    <View style={{ borderRadius: 18, backgroundColor: c.surface, marginTop: 10, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: scheme === "light" ? c.line : "transparent" }}>
      <Press dim={0.7} onPress={() => setOpen(!open)} accessibilityRole="button" accessibilityState={{ expanded: open }} style={{ flexDirection: "row", alignItems: "center", gap: 10, minHeight: 54, paddingVertical: 10, paddingHorizontal: 14 }}>
        <Press
          onPress={() => {
            tap("select");
            onViewed(!viewed);
            if (!viewed) setOpen(false);
          }}
          accessibilityRole="checkbox"
          accessibilityState={{ checked: viewed }}
          accessibilityLabel="Viewed"
          style={{ width: 24, height: 24, borderRadius: 7, alignItems: "center", justifyContent: "center", backgroundColor: viewed ? c.fg : "transparent", borderWidth: viewed ? 0 : 1.5, borderColor: c.line }}
        >
          <View style={{ opacity: viewed ? 1 : 0 }}>
            <Icon id="m-tick" size={15} color={c.bg} />
          </View>
        </Press>
        {/* long paths keep their end visible, like the design's direction: rtl */}
        <T mono={500} size={13.5} numberOfLines={1} ellipsizeMode="head" style={{ flex: 1, minWidth: 0 }}>
          {f.n}
        </T>
        <T mono={500} size={12} muted>
          +{f.a} −{f.d}
        </T>
        <View style={{ flexDirection: "row", gap: 2 }}>
          {Array.from({ length: 5 }, (_, i) => (
            <View key={i} style={{ width: 6, height: 6, borderRadius: 1.5, backgroundColor: i < ka ? c.accent : mix(c.fg, c.fill2, 0.45) }} />
          ))}
        </View>
        <View style={{ transform: [{ rotate: open ? "180deg" : "0deg" }] }}>
          <Icon id="d-chev-d" size={16} color={c.muted} />
        </View>
      </Press>
      {open && (
        <View style={{ borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: c.line, paddingVertical: 4 }}>
          {f.diff.map(([k, a, b, t, fid], i) => (
            <View key={i}>
              <DiffRow kind={k} a={a} b={b} text={fid && applied.includes(fid) ? t.replace(APPLY_F1[0], APPLY_F1[1]) : t} />
              {fid && !resolved.includes(fid) && (
                <View style={{ marginVertical: 6, marginHorizontal: 10, paddingVertical: 10, paddingLeft: 15, paddingRight: 12, borderRadius: 12, backgroundColor: c.surface, borderWidth: StyleSheet.hairlineWidth, borderColor: c.line, overflow: "hidden" }}>
                  <View style={{ position: "absolute", left: 0, top: 0, bottom: 0, width: 3, backgroundColor: c.bad }} />
                  <T size={13.5} lh={1.4} color={c.ink2}>
                    <Sev high>high</Sev> ·{" "}
                    <T size={13.5} w={600}>
                      A job can start after its lease expired.
                    </T>{" "}
                    Check the lease before scheduling.
                  </T>
                </View>
              )}
            </View>
          ))}
        </View>
      )}
    </View>
  );
}

function ReviewSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { c } = useTheme();
  const toast = useToast();
  const { setCr } = useApp();
  const [choice, setChoice] = useState<Review>("Approved");
  const [text, setText] = useState("");
  const OPTIONS: [Review, IconId, string, string][] = [
    ["Approved", "d-okc", "Approve", "It can merge once the rules pass"],
    ["Commented", "i-chat", "Comment", "Feedback without a verdict"],
    ["Changes requested", "d-edit", "Request changes", "Blocks merging until tomi pushes again"],
  ];
  return (
    <Sheet open={open} onClose={onClose} title="Your review">
      <View accessibilityRole="radiogroup" accessibilityLabel="Review">
        {OPTIONS.map(([k, ic, t, s]) => (
          <Press
            key={k}
            onPress={() => { tap("select"); setChoice(k); }}
            accessibilityRole="radio"
            accessibilityState={{ checked: choice === k }}
            style={[{ flexDirection: "row", alignItems: "center", gap: 12, minHeight: 58, paddingVertical: 10, paddingHorizontal: 14, borderRadius: 14 }, choice === k && { backgroundColor: c.fill, borderWidth: 1.5, borderColor: c.fg }]}
          >
            <Icon id={ic} size={22} />
            <View>
              <T w={600}>{t}</T>
              <T size={13.5} muted>
                {s}
              </T>
            </View>
          </Press>
        ))}
      </View>
      <TextInput value={text} onChangeText={setText} placeholder="Leave a comment (optional)" placeholderTextColor={c.muted} accessibilityLabel="Comment" multiline textAlignVertical="top" style={{ minHeight: 100, marginTop: 12, paddingVertical: 12, paddingHorizontal: 14, borderRadius: 14, backgroundColor: c.fill, fontSize: 16, lineHeight: 23, fontFamily: "Geist_400Regular", color: c.fg }} />
      <Btn
        block
        style={{ marginTop: 14 }}
        onPress={() => {
          setCr((s) => ({ ...s, review: choice, rtext: text.trim() }));
          onClose();
          toast(`Review submitted: ${choice.toLowerCase()}`, choice === "Approved" ? "d-okc" : "i-chat");
        }}
      >
        Submit review
      </Btn>
    </Sheet>
  );
}

/* merge sheet: method, commit message, options, slide to merge, then Face ID */
function MergeSheet({ open, onClose, onMerged }: { open: boolean; onClose: () => void; onMerged: (deletedBranch: boolean) => void }) {
  const { c } = useTheme();
  const [method, setMethod] = useState<keyof typeof METHODS>("squash");
  const [del, setDel] = useState(true);
  const [restack, setRestack] = useState(true);
  const [stage, setStage] = useState<"slide" | "scan" | "ok">("slide");
  const [width, setWidth] = useState(300);
  const x = useSharedValue(0);
  const hit = useSharedValue(false);
  const max = width - 64;

  // every time it opens: back to the slider, thumb at the start
  const [wasOpen, setWasOpen] = useState(open);
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) setStage("slide");
  }
  useEffect(() => {
    if (open) {
      x.set(0);
      hit.set(false);
    }
  }, [open, x, hit]);

  const confirm = async () => {
    setStage("scan");
    let ok = true;
    try {
      const [hardware, enrolled] = await Promise.all([LocalAuthentication.hasHardwareAsync(), LocalAuthentication.isEnrolledAsync()]);
      // the real biometric prompt when the phone has one set up; the design's scan otherwise
      if (hardware && enrolled) ok = (await LocalAuthentication.authenticateAsync({ promptMessage: "Merge #42 into main" })).success;
      else await new Promise((r) => setTimeout(r, 1100));
    } catch {
      await new Promise((r) => setTimeout(r, 1100));
    }
    if (!ok) {
      setStage("slide");
      x.set(withTiming(0, { duration: 350 }));
      return;
    }
    setStage("ok");
    tap();
    setTimeout(() => onMerged(del), 800);
  };

  const pan = Gesture.Pan()
    .onUpdate((e) => {
      x.set(Math.max(0, Math.min(max, e.translationX)));
      if (x.value >= max && !hit.value) {
        hit.set(true);
        runOnJS(tap)();
      }
    })
    .onEnd(() => {
      if (x.value >= max - 4) runOnJS(confirm)();
      else {
        hit.set(false);
        x.set(withTiming(0, { duration: 350, easing: Easing.bezier(0.2, 0.8, 0.2, 1) }));
      }
    });
  const knob = useAnimatedStyle(() => ({ transform: [{ translateX: x.value }] }));
  const fill = useAnimatedStyle(() => ({ width: x.value + 64 }));
  const label = useAnimatedStyle(() => ({ opacity: stage === "slide" ? interpolate(x.value, [0, max], [1, 0]) : 1 }));

  // the label's sheen: a light band sweeping across muted text
  const sheen = useSharedValue(0);
  useEffect(() => {
    sheen.set(withRepeat(withTiming(1, { duration: 2400, easing: Easing.linear }), -1));
  }, [sheen]);
  const sheenStyle = useAnimatedStyle(() => ({ transform: [{ translateX: interpolate(sheen.value, [0, 1], [-width, width]) }] }));

  return (
    <Sheet open={open} onClose={onClose} title="Merge #42">
      <Seg style={{ marginTop: 4 }} options={[["squash", "Squash"], ["merge", "Merge"], ["rebase", "Rebase"]]} value={method} onChange={setMethod} />
      <View style={{ marginTop: 14, paddingVertical: 12, paddingHorizontal: 14, borderRadius: 14, backgroundColor: c.fill }}>
        <T size={15} w={600}>
          {METHODS[method][0]}
        </T>
        <T size={13} muted lh={1.4} style={{ marginTop: 4 }}>
          {METHODS[method][1]}
        </T>
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", paddingTop: 14, paddingHorizontal: 4 }}>
        <T w={500} style={{ flex: 1 }}>
          Delete feat/dag after merging
        </T>
        <Tgl value={del} onChange={setDel} label="Delete feat/dag after merging" />
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", paddingTop: 14, paddingHorizontal: 4 }}>
        <T w={500} style={{ flex: 1 }}>
          Restack #43 onto main
        </T>
        <Tgl value={restack} onChange={setRestack} label="Restack #43 onto main" />
      </View>
      <View onLayout={(e) => setWidth(e.nativeEvent.layout.width)} style={{ height: 64, marginTop: 18, borderRadius: 32, backgroundColor: c.fill2, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: "transparent" }}>
        <Animated.View style={[{ position: "absolute", left: 0, top: 0, bottom: 0, borderRadius: 32, backgroundColor: c.accent }, stage === "slide" ? fill : { width: "100%" }]} />
        <Animated.View style={[StyleSheet.absoluteFill, { alignItems: "center", justifyContent: "center" }, label]} pointerEvents="none">
          {stage === "slide" ? (
            <MaskedView maskElement={<View style={[StyleSheet.absoluteFill, { alignItems: "center", justifyContent: "center" }]}><T size={16.5} w={600}>Slide to merge</T></View>} style={{ width: "100%", height: "100%" }}>
              <View style={[StyleSheet.absoluteFill, { backgroundColor: c.muted }]} />
              <Animated.View style={[StyleSheet.absoluteFill, sheenStyle]}>
                <LinearGradient start={{ x: 0, y: 0 }} end={{ x: 1, y: 0 }} colors={[c.muted, c.muted, c.fg, c.muted, c.muted]} locations={[0, 0.4, 0.5, 0.6, 1]} style={StyleSheet.absoluteFill} />
              </Animated.View>
            </MaskedView>
          ) : (
            <T size={16.5} w={600} color={c.onFill}>
              {stage === "scan" ? "Confirm with Face ID" : "Merged"}
            </T>
          )}
        </Animated.View>
        {stage === "slide" && (
          <GestureDetector gesture={pan}>
            <Animated.View
              accessible
              accessibilityRole="button"
              accessibilityLabel="Merge #42"
              accessibilityActions={[{ name: "activate" }]}
              onAccessibilityAction={() => confirm()}
              style={[{ position: "absolute", top: 4, left: 4, width: 56, height: 56, borderRadius: 28, backgroundColor: c.surface, alignItems: "center", justifyContent: "center", shadowColor: "#000", shadowOpacity: 0.18, shadowRadius: 8, shadowOffset: { width: 0, height: 2 }, elevation: 3 }, knob]}
            >
              <Icon id="d-chev-r" size={24} />
            </Animated.View>
          </GestureDetector>
        )}
      </View>
      {stage !== "slide" && (
        <View style={{ alignItems: "center", gap: 12, paddingTop: 30, paddingBottom: 10 }}>
          <Icon id={stage === "ok" ? "d-okc" : "m-face"} size={64} color={stage === "ok" ? c.accentText : c.fg} />
          <T size={15} w={600}>
            {stage === "ok" ? "Merged" : "Face ID"}
          </T>
        </View>
      )}
    </Sheet>
  );
}
