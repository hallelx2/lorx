// A CI run, ported from design-source/mobile/run.html: ci #319 live, or ci #318 failed (?fail).
import { useLocalSearchParams, useRouter } from "expo-router";
import { useEffect, useState } from "react";
import { StyleSheet, View } from "react-native";
import Svg, { Circle } from "react-native-svg";
import { FAIL_LOG, JOB_SECONDS, LOGS } from "@/mock/run";
import { useGo } from "@/nav";
import { RUN_JOBS, useApp } from "@/state/app";
import { useTheme } from "@/theme/theme";
import { Icon, type IconId } from "@/ui/Icon";
import { Btn, Card, Dot, Press, Sec, termLines, tap } from "@/ui/kit";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

type St = "ok" | "run" | "fail" | "skip" | "wait";
const R = 50,
  C = 2 * Math.PI * R;

export default function Run() {
  const { c, scheme } = useTheme();
  const go = useGo();
  const router = useRouter();
  const toast = useToast();
  const app = useApp();
  const failParam = useLocalSearchParams<{ fail?: string }>().fail !== undefined;
  const [rerun, setRerun] = useState(false);
  const fail = failParam && !rerun;
  const [open, setOpen] = useState<Set<number>>(new Set(failParam ? [4] : []));
  const [sheet, setSheet] = useState<null | "cancel" | "more">(null);

  const cancelled = !fail && app.run.cancelled != null;
  const p = fail ? 1 : app.progress;
  const k = fail ? 6 : Math.min(RUN_JOBS.length - 1, Math.floor(p * RUN_JOBS.length));
  const sub = p * RUN_JOBS.length - Math.floor(p * RUN_JOBS.length);
  const done = fail || cancelled || p >= 1;
  const js = (i: number): St => (fail ? (i === 4 ? "fail" : "ok") : cancelled ? (i < k ? "ok" : "skip") : p >= 1 || i < k ? "ok" : i === k ? "run" : "wait");
  const name = fail ? "ci #318" : "ci #319";
  const secs = fail ? 150 : Math.round(p * 84);
  const passedJobs = RUN_JOBS.filter((_, i) => js(i) === "ok").length;
  const statusIcon = (st: St): IconId => (st === "ok" ? "d-okc" : st === "run" ? "d-run" : st === "fail" ? "d-fail" : st === "skip" ? "d-skip" : "d-wait");

  const restart = () => {
    app.restartRun();
    setRerun(true);
    if (failParam) router.replace("/run");
  };

  const hero = (
    <View style={{ flexDirection: "row", gap: 18, alignItems: "center", paddingTop: 6 }}>
      <View style={{ width: 116, height: 116 }}>
        <Svg width={116} height={116} viewBox="0 0 116 116" style={{ transform: [{ rotate: "-90deg" }] }}>
          <Circle cx={58} cy={58} r={R} fill="none" strokeWidth={9} stroke={c.fill2} />
          <Circle cx={58} cy={58} r={R} fill="none" strokeWidth={9} stroke={fail ? c.bad : c.accent} strokeLinecap="round" strokeDasharray={`${C}`} strokeDashoffset={fail ? 0 : C * (1 - p)} />
        </Svg>
        <View style={[StyleSheet.absoluteFill, { alignItems: "center", justifyContent: "center" }]}>
          <T mono={600} size={28} lh={1} tnum style={{ letterSpacing: 28 * -0.05 }}>
            {fail ? "5/6" : `${Math.round(p * 100)}%`}
          </T>
          <T size={12} muted style={{ marginTop: 4 }}>
            {fail ? "passed" : cancelled ? "cancelled" : done ? "done" : "running"}
          </T>
        </View>
      </View>
      <View style={{ flex: 1, minWidth: 0 }}>
        <T size={28} w={700} ls={-0.035} lh={1.1} accessibilityRole="header">
          {name}
        </T>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 6, marginTop: 6 }}>
          {fail ? <Icon id="d-fail" size={17} color={c.bad} /> : cancelled ? <Icon id="d-stop" size={17} /> : done ? <Icon id="d-okc" size={17} /> : <Dot kind="run" />}
          <T size={14.5} w={600} color={fail ? c.bad : c.fg}>
            {fail ? "Failed" : cancelled ? "Cancelled" : done ? "Passed" : "Running"}
          </T>
        </View>
        <T size={14} muted lh={1.45} style={{ marginTop: 6 }}>
          {fail ? "Merge #45 · " : "Planner: run jobs as a DAG · "}
          <T mono={500} size={12} style={{ backgroundColor: c.fill2 }}>
            {` ${fail ? "main" : "feat/dag"} `}
          </T>{" "}
          <T mono size={12.5} muted>
            {fail ? "3c9d2a0" : "a41c9e2"}
          </T>{" "}
          · {fail ? "aliva" : "tomi"}
        </T>
      </View>
    </View>
  );

  const node = (i: number) => {
    const st = js(i);
    return (
      <View key={i} style={{ flexDirection: "row", alignItems: "center", gap: 6, height: 32, paddingHorizontal: 11, borderRadius: 10, backgroundColor: st === "ok" ? c.fg : c.fill, borderWidth: st === "ok" ? 0 : st === "run" || st === "fail" ? 1.5 : 1, borderColor: st === "fail" ? c.bad : st === "run" ? c.fg : c.line }}>
        <Icon id={statusIcon(st)} size={14} color={st === "ok" ? c.bg : st === "fail" ? c.bad : c.fg} />
        <T mono={500} size={12.5} color={st === "ok" ? c.bg : st === "fail" ? c.bad : c.fg}>
          {RUN_JOBS[i]}
        </T>
      </View>
    );
  };
  const edge = <View style={{ height: 16, alignItems: "center" }}><View style={{ width: 1.5, height: 16, backgroundColor: c.line }} /></View>;

  return (
    <Screen
      title={name}
      back="Back"
      largeContent={hero}
      right={<NavBtn icon="d-dots" label="More" onPress={() => setSheet("more")} />}
      dock={
        fail ? (
          <>
            <Btn kind="soft" style={{ flex: 1 }} onPress={() => go("code.html?path=crates/lorx-server/src/queue.rs&line=10")}>
              Open queue.rs
            </Btn>
            <Btn icon="d-rerun" style={{ flex: 1 }} onPress={() => { toast("Re-running test (macos) on a fresh runner", "d-rerun"); setTimeout(restart, 700); }}>
              Re-run failed
            </Btn>
          </>
        ) : done ? (
          <>
            <Btn kind="soft" style={{ flex: 1 }} onPress={() => go("cr.html")}>
              Open #42
            </Btn>
            <Btn icon="d-rerun" style={{ flex: 1 }} onPress={restart}>
              {cancelled ? "Run again" : "Re-run"}
            </Btn>
          </>
        ) : (
          <>
            <Btn kind="soft" icon="d-stop" style={{ flex: 1 }} onPress={() => setSheet("cancel")}>
              Cancel
            </Btn>
            <Btn style={{ flex: 1 }} onPress={() => go("cr.html")}>
              Open #42
            </Btn>
          </>
        )
      }
      overlay={
        <>
          <Sheet open={sheet === "cancel"} onClose={() => setSheet(null)} header={<View />} fixed>
            <View style={{ alignItems: "center", paddingTop: 10 }}>
              <T size={19} w={650}>
                Cancel ci #319?
              </T>
              <T size={14.5} muted style={{ marginTop: 6, marginBottom: 20, textAlign: "center" }}>
                Running jobs stop now. Jobs that finished keep their results and logs.
              </T>
            </View>
            <Btn block bg={c.bad} fg={c.onFill} onPress={() => { app.cancelRun(); setSheet(null); toast("Cancelled ci #319. Running jobs were stopped.", "d-stop"); }}>
              Cancel run
            </Btn>
            <Btn kind="soft" block style={{ marginTop: 10 }} onPress={() => setSheet(null)}>
              Keep running
            </Btn>
          </Sheet>
          <Sheet open={sheet === "more"} onClose={() => setSheet(null)} title={name}>
            <Opt left={<Icon id="i-cr" size={22} />} title="Open #42" sub="Planner: run jobs as a DAG" onPress={() => { setSheet(null); go("cr.html"); }} />
            <Opt left={<Icon id="d-file" size={22} />} title="View ci.yml" sub={<T mono size={13} muted>.lorx/workflows/ci.yml</T>} onPress={() => { setSheet(null); go("code.html?path=.lorx/workflows/ci.yml"); }} />
            <Opt left={<Icon id="d-download" size={22} />} title="Download logs" onPress={() => { setSheet(null); toast("Logs for all jobs downloaded", "d-download"); }} />
            <Opt left={<Icon id="d-rerun" size={22} />} title="Re-run all jobs" sub="Follow it in the Dynamic Island" onPress={() => { setSheet(null); restart(); }} />
          </Sheet>
        </>
      }
    >
      <Sec style={{ marginTop: 20 }}>
        <View style={{ flexDirection: "row", gap: 10 }}>
          {[
            ["Duration", `${Math.floor(secs / 60)}m ${String(secs % 60).padStart(2, "0")}s`],
            ["Jobs", `${passedJobs}/6`],
            ["Runners", "warm"],
          ].map(([l, v]) => (
            <View key={l} style={{ flex: 1, padding: 12, borderRadius: 16, backgroundColor: c.surface, borderWidth: StyleSheet.hairlineWidth, borderColor: scheme === "light" ? c.line : "transparent" }}>
              <T size={12} muted>
                {l}
              </T>
              <T mono={600} size={18} tnum style={{ marginTop: 2, letterSpacing: 18 * -0.03 }}>
                {v}
              </T>
            </View>
          ))}
        </View>
      </Sec>

      <Sec title="Graph" small="from needs:">
        <Card style={{ paddingVertical: 16, paddingHorizontal: 14 }}>
          <View style={{ flexDirection: "row", justifyContent: "center", gap: 8 }}>{node(0)}</View>
          {edge}
          <View style={{ flexDirection: "row", justifyContent: "center", gap: 8 }}>{[node(1), node(2)]}</View>
          {edge}
          <View style={{ flexDirection: "row", justifyContent: "center", gap: 8 }}>{[node(3), node(4)]}</View>
          {edge}
          <View style={{ flexDirection: "row", justifyContent: "center", gap: 8 }}>{node(5)}</View>
        </Card>
      </Sec>

      <Sec title="Jobs" small={fail ? "1 failed" : cancelled ? `cancelled after ${passedJobs}` : p >= 1 ? "all passed" : `${passedJobs} of 6`}>
        {RUN_JOBS.map((j, i) => {
          const st = js(i);
          let lines = st === "fail" ? FAIL_LOG : LOGS[j];
          if (st === "run") lines = lines.slice(0, Math.max(1, Math.ceil(sub * lines.length)));
          if (st === "skip") lines = ['<span class="d">cancelled by hallelx2 before this job started</span>'];
          if (st === "wait") lines = [`<span class="d">waiting for ${i === 5 ? "test, lint" : i >= 3 ? "build" : "plan"}</span>`];
          const t = st === "ok" ? `${JOB_SECONDS[i]}s` : st === "fail" ? "30s" : st === "run" ? `${Math.round(sub * JOB_SECONDS[i])}s` : "";
          const isOpen = open.has(i);
          return (
            <View key={j} style={{ borderRadius: 18, backgroundColor: c.surface, marginTop: 10, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: scheme === "light" ? c.line : "transparent" }}>
              <Press
                dim={0.7}
                onPress={() => { tap(); setOpen((o) => { const n = new Set(o); if (n.has(i)) n.delete(i); else n.add(i); return n; }); }}
                accessibilityRole="button"
                accessibilityState={{ expanded: isOpen }}
                style={{ flexDirection: "row", alignItems: "center", gap: 12, minHeight: 58, paddingVertical: 10, paddingHorizontal: 14 }}
              >
                <Icon id={statusIcon(st)} size={20} color={st === "fail" ? c.bad : c.fg} />
                <View style={{ flex: 1, minWidth: 0 }}>
                  <T mono={500} size={15}>
                    {j}
                  </T>
                  <T size={13} muted>
                    {st === "fail" ? "queue::lease_renews_under_load" : st === "wait" ? "queued" : st === "skip" ? "cancelled" : i === 4 ? "warm/macos-15" : "warm/ubuntu-24.04"}
                  </T>
                </View>
                <T mono={500} size={13} muted tnum>
                  {t}
                </T>
                <View style={{ transform: [{ rotate: isOpen ? "180deg" : "0deg" }] }}>
                  <Icon id="d-chev-d" size={16} color={c.muted} />
                </View>
              </Press>
              {isOpen && (
                <View style={{ marginHorizontal: 10, marginBottom: 10, borderRadius: 14, backgroundColor: c.logBg, paddingVertical: 12, paddingHorizontal: 14 }}>
                  {lines.map((l, n) => (
                    <View key={n} style={{ flexDirection: "row" }}>
                      <T mono size={12.5} lh={1.7} color={c.logDim} style={{ width: 26, textAlign: "right", paddingRight: 10, opacity: 0.6 }}>
                        {n + 1}
                      </T>
                      <T mono size={12.5} lh={1.7} color={c.logFg} style={{ flex: 1 }}>
                        {termLines(l || " ")[0].map(([kk, tt], q) => (
                          <T key={q} mono size={12.5} lh={1.7} color={kk === "d" ? c.logDim : kk === "ok" ? c.termOk : kk === "e" ? c.termErr : c.logFg}>
                            {tt}
                          </T>
                        ))}
                        {st === "run" && n === lines.length - 1 ? <Cursor /> : null}
                      </T>
                    </View>
                  ))}
                </View>
              )}
            </View>
          );
        })}
      </Sec>
    </Screen>
  );
}

/* .cursor: a blinking block at the end of a streaming log */
function Cursor() {
  const { c } = useTheme();
  const [on, setOn] = useState(true);
  useEffect(() => {
    const t = setInterval(() => setOn((x) => !x), 500);
    return () => clearInterval(t);
  }, []);
  return <T mono size={12.5} color={c.logFg} style={{ opacity: on ? 1 : 0 }}>{" █"}</T>;
}
