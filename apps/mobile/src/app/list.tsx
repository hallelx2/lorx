// Change requests and issues, ported from design-source/mobile/list.html (?kind=cr | issues).
import { Image } from "expo-image";
import { useLocalSearchParams } from "expo-router";
import { useState, type ReactNode } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import { CR_CHIPS, CRS, crMatch, ISSUE_CHIPS, ISSUE_PAGES, ISSUES, issueMatch, type CR, type Issue } from "@/mock/list";
import { useGo } from "@/nav";
import { useTheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Cell, Chip, Dot, Group, Lb, Sev, SField, tap } from "@/ui/kit";
import { PEOPLE, type Person } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

export default function List() {
  const { c } = useTheme();
  const go = useGo();
  const toast = useToast();
  const kind = useLocalSearchParams<{ kind?: string }>().kind === "issues" ? "issues" : "cr";
  const chips = kind === "cr" ? CR_CHIPS : ISSUE_CHIPS;
  const title = kind === "cr" ? "Change requests" : "Issues";
  const [f, setF] = useState(chips[0][0]);
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<"updated" | "new" | "prio">("updated");
  const [sortOpen, setSortOpen] = useState(false);

  const query = q.trim().toLowerCase();
  const text = (x: CR | Issue) => `${x.n} ${x.t} ${x.who}`.toLowerCase();
  let crs = CRS.filter((x) => crMatch(x, f) && (!query || text(x).includes(query)));
  let issues = ISSUES.filter((x) => issueMatch(x, f) && (!query || text(x).includes(query)));
  if (sort === "new") {
    crs = [...crs].sort((a, b) => b.n - a.n);
    issues = [...issues].sort((a, b) => b.n.localeCompare(a.n, undefined, { numeric: true }));
  }
  if (sort === "prio") issues = [...issues].sort((a, b) => a.p - b.p);
  const n = kind === "cr" ? crs.length : issues.length;
  const count = (k: string) => (kind === "cr" ? CRS.filter((x) => crMatch(x, k)).length : ISSUES.filter((x) => issueMatch(x, k)).length);

  return (
    <Screen
      title={title}
      back="lorx"
      subtitle={
        <T mono size={13.5} muted style={{ marginTop: 2 }}>
          lorx/lorx
        </T>
      }
      right={<NavBtn icon="d-sort" label="Sort" onPress={() => setSortOpen(true)} />}
      onRefresh={() => toast("Up to date", "d-okc")}
      overlay={
        <Sheet open={sortOpen} onClose={() => setSortOpen(false)} title="Sort by">
          {(
            [
              ["updated", "Recently updated"],
              ["new", "Newest"],
              ["prio", "Priority", "Issues only; change requests follow their issue"],
            ] as const
          ).map(([k, label, sub]) => (
            <Opt
              key={k}
              title={label}
              sub={sub}
              checked={sort === k}
              onPress={() => {
                setSort(k);
                setTimeout(() => setSortOpen(false), 180);
              }}
            />
          ))}
        </Sheet>
      }
    >
      <View style={{ paddingTop: 6, paddingHorizontal: 16, paddingBottom: 12 }}>
        <SField value={q} onChangeText={setQ} placeholder="Filter" />
      </View>
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={{ gap: 8, paddingHorizontal: 20 }} style={{ flexGrow: 0 }}>
        {chips.map(([k, l]) => (
          <Chip key={k} label={l} n={count(k)} pressed={f === k} onPress={() => setF(k)} />
        ))}
      </ScrollView>
      <T size={13} w={600} muted style={{ paddingTop: 18, paddingHorizontal: 24, paddingBottom: 8 }}>
        {n} {n === 1 ? (kind === "cr" ? "change request" : "issue") : title.toLowerCase()}
      </T>
      <Group style={{ marginHorizontal: 16 }}>
        {n === 0 ? (
          <Cell first title="Nothing here" sub="Try another filter." />
        ) : kind === "cr" ? (
          crs.map((x, i) => (
            <Row key={x.n} first={i === 0} icon={x.st === "merged" ? "i-merge" : "i-cr"} onPress={() => go("cr.html")}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
                <T mono size={12.5} muted>
                  #{x.n}
                </T>
                {x.iss ? (
                  <T size={13} muted>
                    · {x.iss}
                  </T>
                ) : null}
                {x.stack ? (
                  <View style={{ height: 20, paddingHorizontal: 7, borderRadius: 10, backgroundColor: c.fill2, justifyContent: "center" }}>
                    <T mono={500} size={11.5} color={c.ink2} lh={1.2}>
                      stack {x.stack}
                    </T>
                  </View>
                ) : null}
                <View style={{ flex: 1 }} />
                {x.st === "draft" ? <Lb>Draft</Lb> : x.st === "merged" ? <Lb>Merged</Lb> : null}
              </View>
              <RowTitle>{x.t}</RowTitle>
              <Meta>
                <Who who={x.who} img={x.img} bot={x.bot} />
                <MetaItem>
                  <Dot kind={x.ci} />
                  <T size={13} muted>
                    {x.ci === "run" ? "running" : x.ci === "bad" ? "failing" : "passed"}
                  </T>
                </MetaItem>
                <T mono size={12} muted>
                  {x.diff}
                </T>
                <MetaItem>
                  <Icon id="i-chat" size={14} color={c.muted} />
                  <T size={13} muted>
                    {x.c}
                  </T>
                </MetaItem>
                {x.rv.length ? (
                  <View style={{ flexDirection: "row" }}>
                    {x.rv.map((r, k) => (
                      <Image key={r} source={PEOPLE[r]} style={{ width: 18, height: 18, borderRadius: 9, marginLeft: k ? -5 : 0, borderWidth: k ? 1.5 : 0, borderColor: c.surface }} />
                    ))}
                  </View>
                ) : null}
              </Meta>
            </Row>
          ))
        ) : (
          issues.map((x, i) => (
            <Row key={x.n} first={i === 0} icon={x.st} onPress={() => go(ISSUE_PAGES.includes(x.n) ? `issue.html?id=${x.n}` : "issue.html")}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
                <T mono size={12.5} muted>
                  {x.n}
                </T>
                <T size={13} muted>
                  · {x.cyc}
                </T>
                <View style={{ flex: 1 }} />
                <Sev high={x.p === 0}>{x.prio}</Sev>
              </View>
              <RowTitle>{x.t}</RowTitle>
              <Meta>
                <Who who={x.who} img={x.img} bot={x.bot} />
                <Lb>{x.lbl}</Lb>
                <MetaItem>
                  <Icon id="i-chat" size={14} color={c.muted} />
                  <T size={13} muted>
                    {x.c}
                  </T>
                </MetaItem>
              </Meta>
            </Row>
          ))
        )}
      </Group>
    </Screen>
  );
}

/* .lrow */
function Row({ first, icon, onPress, children }: { first: boolean; icon: Parameters<typeof Icon>[0]["id"]; onPress: () => void; children: ReactNode }) {
  const { c } = useTheme();
  return (
    <Pressable onPress={() => { tap(); onPress(); }} accessibilityRole="link" style={({ pressed }) => [{ flexDirection: "row", gap: 12, paddingVertical: 14, paddingHorizontal: 16 }, pressed && { backgroundColor: c.fill }]}>
      {!first && <View style={{ position: "absolute", top: 0, left: 50, right: 0, height: StyleSheet.hairlineWidth, backgroundColor: c.line }} />}
      <View style={{ width: 22, paddingTop: 1 }}>
        <Icon id={icon} size={20} />
      </View>
      <View style={{ flex: 1, minWidth: 0 }}>{children}</View>
    </Pressable>
  );
}
const RowTitle = ({ children }: { children: string }) => (
  <T size={16} w={550} lh={1.32} ls={-0.015} style={{ marginTop: 2 }}>
    {children}
  </T>
);
const Meta = ({ children }: { children: ReactNode }) => <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", columnGap: 10, rowGap: 6, marginTop: 8 }}>{children}</View>;
const MetaItem = ({ children }: { children: ReactNode }) => <View style={{ flexDirection: "row", alignItems: "center", gap: 5 }}>{children}</View>;
function Who({ who, img, bot }: { who: string; img?: Person; bot?: boolean }) {
  const { c } = useTheme();
  return (
    <MetaItem>
      {bot ? <Icon id="d-agent" size={14} color={c.muted} /> : img ? <Image source={PEOPLE[img]} style={{ width: 18, height: 18, borderRadius: 9 }} /> : null}
      <T size={13} muted>
        {who}
      </T>
    </MetaItem>
  );
}
