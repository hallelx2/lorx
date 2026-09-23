// Repository, ported from design-source/mobile/repo.html.
import * as Clipboard from "expo-clipboard";
import { Image } from "expo-image";
import { useLocalSearchParams } from "expo-router";
import { useState } from "react";
import { Share, StyleSheet, View } from "react-native";
import { BRANCHES, CONTRIBUTORS, INSIDE, README_RUN, REPOS, UNKNOWN_REPO, WATCH } from "@/mock/repo";
import { useGo } from "@/nav";
import { mix, useTheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Btn, Card, Cell, Dot, Group, Ic, Lb, Press, Sec, SField, Term, termLines } from "@/ui/kit";
import { ME, PEOPLE } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

export default function Repo() {
  const { c, scheme } = useTheme();
  const go = useGo();
  const toast = useToast();
  const { repo = "lorx/lorx" } = useLocalSearchParams<{ repo?: string }>();
  const [owner, name] = repo.split("/");
  const R = REPOS[repo] ?? UNKNOWN_REPO;
  const [starred, setStarred] = useState(repo === "lorx/lorx");
  const [branch, setBranch] = useState("main");
  const [find, setFind] = useState("");
  const [watch, setWatch] = useState(WATCH[0][0]);
  const [sheet, setSheet] = useState<null | "branches" | "more" | "watch" | "release">(null);
  const b = BRANCHES.find((x) => x[0] === branch)!;
  const total = R.langs.reduce((a, [, p]) => a + p, 0);
  const shade = (k: number) => (k === 0 ? c.accent : mix(c.fg, c.fill2, [0.88, 0.55, 0.32, 0.16][k] ?? 0.12));

  const header = (
    <View style={{ paddingTop: 4 }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <View style={{ width: 22, height: 22, borderRadius: 7, backgroundColor: c.fg, alignItems: "center", justifyContent: "center", overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: "transparent" }}>
          {owner === "lorx" ? <Icon id="d-mark" size={14} color={c.bg} /> : <Image source={PEOPLE[ME]} style={{ width: 22, height: 22 }} />}
        </View>
        <T size={14.5} muted>
          {owner}
        </T>
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: 8, marginTop: 6 }}>
        <T mono={600} size={30} lh={1.1} style={{ letterSpacing: 30 * -0.04 }} accessibilityRole="header">
          {name}
        </T>
        <Lb>Public</Lb>
      </View>
      <T size={16} lh={1.45} color={c.ink2} style={{ marginTop: 8 }}>
        {R.d}
      </T>
      {R.site ? (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 6, marginTop: 8 }}>
          <Icon id="d-link" size={15} color={c.muted} />
          <T size={15} w={550}>
            {R.site}
          </T>
        </View>
      ) : null}
      <View style={{ flexDirection: "row", gap: 16, marginTop: 10 }}>
        {(
          [
            ["i-star", (R.st + (starred && repo !== "lorx/lorx" ? 1 : 0)).toLocaleString(), " stars"],
            ["i-fork", String(R.fk), " forks"],
            ["i-eye", String(R.w), ""],
          ] as const
        ).map(([ic, n, l]) => (
          <View key={ic} style={{ flexDirection: "row", alignItems: "center", gap: 5 }}>
            <Icon id={ic} size={15} color={c.muted} />
            <T size={14.5} muted>
              <T size={14.5} w={600} tnum>
                {n}
              </T>
              {l}
            </T>
          </View>
        ))}
      </View>
      <View style={{ flexDirection: "row", gap: 10, marginTop: 16 }}>
        <Btn
          kind={starred ? "soft" : "ink"}
          sm
          icon="i-star"
          style={{ flex: 1 }}
          onPress={() => {
            setStarred(!starred);
            toast(!starred ? `Starred ${repo}` : `Unstarred ${repo}`, "i-star");
          }}
        >
          {starred ? "Starred" : "Star"}
        </Btn>
        <Btn kind="soft" sm icon="i-eye" style={{ flex: 1 }} onPress={() => setSheet("watch")}>
          Watching
        </Btn>
      </View>
    </View>
  );

  return (
    <Screen
      title={repo}
      titleMono
      back="Back"
      largeContent={header}
      right={<NavBtn icon="d-dots" label="More" onPress={() => setSheet("more")} />}
      overlay={
        <>
          <Sheet open={sheet === "branches"} onClose={() => setSheet(null)} title="Branches">
            <View style={{ marginBottom: 10 }}>
              <SField value={find} onChangeText={setFind} placeholder="Find a branch or tag" />
            </View>
            {BRANCHES.filter((x) => x[0].includes(find.toLowerCase())).map(([n, s, d]) => (
              <Opt
                key={n}
                left={<Dot kind={d} />}
                title={n}
                sub={s}
                checked={n === branch}
                onPress={() => {
                  setBranch(n);
                  setTimeout(() => setSheet(null), 180);
                }}
              />
            ))}
          </Sheet>
          <Sheet open={sheet === "more"} onClose={() => setSheet(null)} header={<SheetTitle title={repo} onClose={() => setSheet(null)} />}>
            <T size={13} w={600} muted style={{ paddingTop: 2, paddingHorizontal: 4, paddingBottom: 8 }}>
              Clone with bit
            </T>
            <View style={{ flexDirection: "row", alignItems: "center", gap: 10, borderRadius: 16, backgroundColor: c.logBg, paddingVertical: 12, paddingHorizontal: 14 }}>
              <T mono size={12.5} lh={1.7} color={c.logFg} style={{ flex: 1 }}>
                bit clone {repo}
              </T>
              <Press
                accessibilityLabel="Copy"
                onPress={() => {
                  Clipboard.setStringAsync(`bit clone ${repo}`).catch(() => {});
                  toast("Copied the clone command", "d-copy");
                }}
              >
                <Icon id="d-copy" size={20} color={c.logFg} />
              </Press>
            </View>
            <View style={{ height: 14 }} />
            <Opt left={<Icon id="m-share" size={22} />} title="Share" onPress={() => Share.share({ message: `https://lorx.dev/${repo}` }).catch(() => toast("Link copied", "d-link"))} />
            <Opt left={<Icon id="i-eye" size={22} />} title="Notifications" sub={watch} onPress={() => setSheet("watch")} />
            <Opt left={<Icon id="i-fork" size={22} />} title="Fork" onPress={() => { setSheet(null); toast(`Forked to hallelx2/${name}`, "i-fork"); }} />
            <Opt left={<Icon id="i-globe" size={22} />} title="Open on the web" onPress={() => { setSheet(null); toast("Opening lorx.dev in Safari", "i-globe"); }} />
          </Sheet>
          <Sheet open={sheet === "watch"} onClose={() => setSheet(null)} title="Notifications">
            {WATCH.map(([w, s]) => (
              <Opt
                key={w}
                title={w}
                sub={s}
                checked={w === watch}
                onPress={() => {
                  setWatch(w);
                  setTimeout(() => {
                    setSheet(null);
                    toast(`Notifications: ${w.toLowerCase()}`, "i-eye");
                  }, 200);
                }}
              />
            ))}
          </Sheet>
          <Sheet open={sheet === "release"} onClose={() => setSheet(null)} title="v0.9.0">
            <T size={14} muted>
              Released yesterday by tobi · latest
            </T>
            <T w={600} color={c.ink2} style={{ marginTop: 10 }}>
              Stacks, signed pushes and a faster clone.
            </T>
            <View style={{ marginTop: 10, gap: 4, paddingLeft: 4 }}>
              {[
                [["bit stack", true], [" keeps dependent change requests rebased for you.", false]],
                [["Pushes are signed with your SSH key by default.", false]],
                [["Clone fetches blobs on demand: lorx/lorx clones in 1.8s.", false]],
              ].map((li, i) => (
                <T key={i} lh={1.5} color={c.ink2}>
                  {"•  "}
                  {li.map(([t, code], k) =>
                    code ? (
                      <T key={k} mono size={13.5} style={{ backgroundColor: c.fill2 }}>
                        {` ${t} `}
                      </T>
                    ) : (
                      (t as string)
                    ),
                  )}
                </T>
              ))}
            </View>
            <T size={14} muted style={{ marginTop: 14 }}>
              Ships LX-98, LX-104, LX-111 and 9 more.
            </T>
          </Sheet>
        </>
      }
    >
      {/* .cistrip */}
      <Sec style={{ marginTop: 20 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 12, paddingVertical: 12, paddingHorizontal: 14, borderRadius: 16, backgroundColor: c.surface, borderWidth: StyleSheet.hairlineWidth, borderColor: scheme === "light" ? c.line : "transparent" }}>
          <Press onPress={() => setSheet("branches")} accessibilityLabel={`Branch ${branch}`} style={{ flexDirection: "row", alignItems: "center", gap: 6, height: 32, paddingHorizontal: 12, borderRadius: 16, backgroundColor: c.fill2 }}>
            <Icon id="i-branch" size={15} />
            <T mono={500} size={14}>
              {branch}
            </T>
            <Icon id="d-chev-d" size={15} />
          </Press>
          <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: 8 }}>
            <Dot kind={b[2]} />
            <T size={14} muted numberOfLines={1} style={{ flex: 1 }}>
              {b[3]}
            </T>
          </View>
        </View>
      </Sec>

      <Sec style={{ marginTop: 14 }}>
        <Group>
          <Cell first left={<Ic id="i-code" />} title="Code" val={<T mono size={13.5} muted>{branch === "main" ? R.commit : "a41c9e2"}</T>} chevron onPress={() => go(`code.html?repo=${encodeURIComponent(repo)}&ref=${encodeURIComponent(branch)}`)} />
          <Cell left={<Ic id="i-cr" />} title="Change requests" val="4" chevron onPress={() => go("list.html?kind=cr")} />
          <Cell left={<Ic id="d-issue" />} title="Issues" val="12" chevron onPress={() => go("list.html?kind=issues")} />
          <Cell
            left={<Ic id="i-actions" />}
            title="Actions"
            val={
              <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
                <Dot kind="run" />
                <T size={15} muted>
                  1 running
                </T>
              </View>
            }
            chevron
            onPress={() => go("run.html")}
          />
          <Cell left={<Ic id="d-agent" />} title="Agent sessions" val="2" chevron onPress={() => go("agent.html")} />
          <Cell left={<Ic id="d-tag" />} title="Releases" val={<T mono size={14} muted>v0.9.0</T>} chevron onPress={() => setSheet("release")} />
          <Cell
            left={<Ic id="i-users" />}
            title="Contributors"
            right={
              // .people then .val, in that order
              <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
                <View style={{ flexDirection: "row" }}>
                  {CONTRIBUTORS.map((p, i) => (
                    <Image key={p} source={PEOPLE[p]} style={{ width: 26, height: 26, borderRadius: 13, borderWidth: 2, borderColor: c.surface, marginLeft: i ? -8 : 0 }} />
                  ))}
                </View>
                <T size={15} muted tnum>
                  14
                </T>
              </View>
            }
          />
        </Group>
      </Sec>

      {/* README */}
      <Sec>
        <Card style={{ padding: 18 }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 8, paddingBottom: 12, marginBottom: 14, borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: c.line }}>
            <Icon id="d-file" size={15} color={c.muted} />
            <T mono={500} size={13} muted>
              README.md
            </T>
          </View>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
            {repo === "lorx/lorx" && <Icon id="d-mark" size={26} />}
            <T size={22} w={700} ls={-0.03}>
              {name}
            </T>
          </View>
          <T lh={1.5} color={c.ink2} style={{ marginTop: 10 }}>
            {R.d}
          </T>
          {repo === "lorx/lorx" ? (
            <>
              <T size={16.5} w={650} style={{ marginTop: 18, marginBottom: 8 }}>
                Run it
              </T>
              <Term lines={termLines(README_RUN)} style={{ marginTop: 2 }} />
              <T size={16.5} w={650} style={{ marginTop: 18, marginBottom: 8 }}>
                What’s inside
              </T>
              <View style={{ gap: 4 }}>
                {INSIDE.map(([k, v]) => (
                  <T key={k} lh={1.5} color={c.ink2}>
                    {"•  "}
                    <T mono size={13.5} style={{ backgroundColor: c.fill2 }}>
                      {` ${k} `}
                    </T>
                    : {v}
                  </T>
                ))}
              </View>
            </>
          ) : (
            <Term lines={termLines(`<span class="d">$</span> bit clone ${repo}`)} style={{ marginTop: 10 }} />
          )}
        </Card>
      </Sec>

      <Sec title="Languages">
        <Card>
          <View style={{ flexDirection: "row", height: 8, borderRadius: 4, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: "transparent", gap: 2 }}>
            {R.langs.map(([l, p], k) => (
              <View key={l} style={{ flex: p, backgroundColor: shade(k) }} />
            ))}
          </View>
          <View style={{ flexDirection: "row", flexWrap: "wrap", columnGap: 14, rowGap: 6, marginTop: 10 }}>
            {R.langs.map(([l, p], k) => (
              <View key={l} style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
                <View style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: shade(k) }} />
                <T size={13.5} muted>
                  <T size={13.5} w={550}>
                    {l}
                  </T>{" "}
                  {Math.round((p / total) * 100)}%
                </T>
              </View>
            ))}
          </View>
        </Card>
      </Sec>
    </Screen>
  );
}

function SheetTitle({ title, onClose }: { title: string; onClose: () => void }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingHorizontal: 20, paddingBottom: 8 }}>
      <T mono={600} size={17} accessibilityRole="header">
        {title}
      </T>
      <Press onPress={onClose} accessibilityLabel="Close" style={{ width: 32, height: 32, borderRadius: 16, backgroundColor: c.fill2, alignItems: "center", justifyContent: "center" }}>
        <Icon id="d-x" size={15} />
      </Press>
    </View>
  );
}
