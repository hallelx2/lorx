// You and other people's profiles, ported from design-source/mobile/profile.html.
import { Image } from "expo-image";
import { useState } from "react";
import { ScrollView, Share, StyleSheet, View } from "react-native";
import { contributions, USERS } from "@/mock/profile";
import { useGo } from "@/nav";
import { mix, useTheme, type Scheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Btn, Card, Cell, Group, Ic, Press, Sec, Seg, Tgl } from "@/ui/kit";
import { ME, PEOPLE } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Sheet } from "@/ui/Sheet";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

export function ProfileScreen({ id = "hallelx2", other }: { id?: string; other?: boolean }) {
  const { c, scheme, override, setOverride } = useTheme();
  const toast = useToast();
  const go = useGo();
  const u = USERS[id] ?? USERS.hallelx2;
  const me = !other;
  const [following, setFollowing] = useState(false);
  const [faceId, setFaceId] = useState(true);
  const [sheet, setSheet] = useState<null | "devices" | "notify" | "signout">(null);
  const [devices, setDevices] = useState([true, true]);
  const [notify, setNotify] = useState([true, true, true, true, false]);
  const { cells, total } = contributions(u.seed);
  const level = [c.fill2, mix(c.accent, c.fill2, 0.3), mix(c.accent, c.fill2, 0.55), mix(c.accent, c.fill2, 0.8), c.accent];

  return (
    <Screen
      title={id}
      large={false}
      tabs={me}
      back={other ? "Back" : undefined}
      right={<NavBtn icon="m-share" label="Share profile" onPress={() => Share.share({ message: `https://lorx.dev/${id}`, url: `https://lorx.dev/${id}` }).catch(() => toast("Link to your profile copied", "d-link"))} />}
      overlay={
        <>
          <Sheet open={sheet === "devices"} onClose={() => setSheet(null)} title="Signed-in devices">
            <Group style={{ backgroundColor: c.fill, borderWidth: 0 }}>
              <Cell first flush left={<Ic id="m-phone" />} title="iPhone 16 Pro" sub="This device · Lagos · now" />
              {devices[0] && <Cell flush left={<Ic id="m-laptop" />} title="bit on MacBook Pro" sub="Device code · 2 hours ago" right={<Btn kind="soft" sm onPress={() => { setDevices([false, devices[1]]); toast("Signed out. That device’s refresh token is revoked.", "d-logout"); }}>Sign out</Btn>} />}
              {devices[1] && <Cell flush left={<Ic id="i-globe" />} title="Firefox on Linux" sub="lorx.dev · yesterday" right={<Btn kind="soft" sm onPress={() => { setDevices([devices[0], false]); toast("Signed out. That device’s refresh token is revoked.", "d-logout"); }}>Sign out</Btn>} />}
            </Group>
            <T size={13} muted style={{ marginTop: 12, paddingHorizontal: 4 }}>
              Signing a device out ends its session and revokes its refresh token. bit asks you to sign in again.
            </T>
          </Sheet>
          <Sheet open={sheet === "notify"} onClose={() => setSheet(null)} title="Notifications">
            <Group style={{ backgroundColor: c.fill, borderWidth: 0 }}>
              {(
                [
                  ["Review requests"],
                  ["Failed runs", "On branches you pushed"],
                  ["Live Activities", "Follow runs in the Dynamic Island"],
                  ["Agent approvals"],
                  ["Mentions"],
                ] as [string, string?][]
              ).map(([t, s], i) => (
                <Cell key={t} first={i === 0} flush title={t} sub={s} right={<Tgl label={t} value={notify[i]} onChange={(v) => setNotify((n) => n.map((x, k) => (k === i ? v : x)))} />} />
              ))}
            </Group>
            <T size={13} muted style={{ marginTop: 12, paddingHorizontal: 4 }}>
              Quiet hours follow your Focus. Anything urgent still reaches you.
            </T>
          </Sheet>
          <Sheet open={sheet === "signout"} onClose={() => setSheet(null)} header={<View />} fixed>
            <View style={{ alignItems: "center", paddingTop: 10 }}>
              <Image source={PEOPLE[ME]} style={{ width: 56, height: 56, borderRadius: 28, marginBottom: 12 }} />
              <T size={19} w={650}>
                Sign out of hallelx2?
              </T>
              <T size={14.5} muted style={{ marginTop: 6, marginBottom: 20 }}>
                Drafts and your inbox state stay on lorx.dev.
              </T>
            </View>
            <Btn block bg={c.bad} fg={c.onFill} onPress={() => { setSheet(null); toast("This is a prototype, so you’re still signed in.", "d-logout"); }}>
              Sign out
            </Btn>
            <Btn kind="soft" block style={{ marginTop: 10 }} onPress={() => setSheet(null)}>
              Cancel
            </Btn>
          </Sheet>
        </>
      }
    >
      {/* .hero */}
      <View style={{ alignItems: "center", paddingTop: 6, paddingHorizontal: 24 }}>
        <View>
          <View style={{ padding: 4, borderRadius: 50, backgroundColor: c.bg, borderWidth: 1, borderColor: c.line }}>
            <Image source={PEOPLE[u.img]} style={{ width: 92, height: 92, borderRadius: 46 }} />
          </View>
          <View style={{ position: "absolute", right: -2, bottom: 2, height: 26, paddingHorizontal: 8, borderRadius: 13, backgroundColor: c.surface, flexDirection: "row", alignItems: "center", gap: 5, borderWidth: StyleSheet.hairlineWidth, borderColor: c.line, shadowColor: "#000", shadowOpacity: 0.1, shadowRadius: 10, shadowOffset: { width: 0, height: 4 }, elevation: 3 }}>
            <Icon id={u.status[0]} size={13} />
            <T size={12} w={600}>
              {u.status[1]}
            </T>
          </View>
        </View>
        <T size={25} w={700} ls={-0.03} style={{ marginTop: 14 }}>
          {u.name}
        </T>
        <T mono size={14.5} muted style={{ marginTop: 2 }}>
          {id}
        </T>
        <T size={15.5} lh={1.45} color={c.ink2} style={{ marginTop: 10, maxWidth: 270, textAlign: "center" }}>
          {u.bio}
        </T>
        <View style={{ flexDirection: "row", flexWrap: "wrap", justifyContent: "center", columnGap: 14, rowGap: 4, marginTop: 10 }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 3 }}>
            <Icon id="i-pin" size={14} color={c.muted} />
            <T size={14} muted>
              {u.where}
            </T>
          </View>
          <T size={14} muted>
            {u.site}
          </T>
          <T size={14} muted>
            <T size={14} w={600}>
              {u.fol}
            </T>{" "}
            followers
          </T>
          <T size={14} muted>
            <T size={14} w={600}>
              {u.fng}
            </T>{" "}
            following
          </T>
        </View>
        <View style={{ flexDirection: "row", gap: 10, marginTop: 16, alignSelf: "stretch" }}>
          {me ? (
            <>
              <Btn kind="soft" sm style={{ flex: 1 }} onPress={() => toast("Edit your profile on lorx.dev/settings", "d-edit")}>
                Edit profile
              </Btn>
              <Btn kind="soft" sm style={{ flex: 1 }} onPress={() => go("inbox.html")}>
                Inbox
              </Btn>
            </>
          ) : (
            <>
              <Btn kind={following ? "soft" : "ink"} sm style={{ flex: 1 }} onPress={() => setFollowing(!following)}>
                {following ? "Following" : "Follow"}
              </Btn>
              <Btn kind="soft" sm style={{ flex: 1 }} onPress={() => toast(`Mention @${id} in a comment to reach them.`, "i-chat")}>
                Mention
              </Btn>
            </>
          )}
        </View>
      </View>

      <Sec>
        <View style={{ flexDirection: "row", gap: 10 }}>
          {u.stats.map(([n, l]) => (
            <View key={l} style={{ flex: 1, paddingVertical: 14, paddingHorizontal: 12, borderRadius: 18, backgroundColor: c.surface, borderWidth: scheme === "light" ? StyleSheet.hairlineWidth : 0, borderColor: c.line }}>
              <T size={24} w={650} ls={-0.03} tnum lh={1.2}>
                {n}
              </T>
              <T size={12.5} muted lh={1.3} style={{ marginTop: 2 }}>
                {l} this year
              </T>
            </View>
          ))}
        </View>
      </Sec>

      <Sec title="Contributions" small={`${total.toLocaleString()} in 6 months`}>
        <Card>
          <View accessibilityRole="image" accessibilityLabel={`${total} contributions over the last 26 weeks`} style={{ flexDirection: "row", justifyContent: "space-between" }}>
            {Array.from({ length: 26 }, (_, w) => (
              <View key={w} style={{ gap: 3 }}>
                {cells.slice(w * 7, w * 7 + 7).map((l, d) => (
                  <View key={d} style={{ width: 9.5, height: 9.5, borderRadius: 2.5, backgroundColor: level[l] }} />
                ))}
              </View>
            ))}
          </View>
          <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", marginTop: 12 }}>
            {["Apr", "Jun", "Aug"].map((m) => (
              <T key={m} size={12.5} muted>
                {m}
              </T>
            ))}
            <View style={{ flexDirection: "row", alignItems: "center", gap: 3 }}>
              <T size={12.5} muted>
                Less{" "}
              </T>
              {[0, 1, 2, 4].map((l) => (
                <View key={l} style={{ width: 9.5, height: 9.5, borderRadius: 2.5, backgroundColor: level[l] }} />
              ))}
              <T size={12.5} muted>
                {" "}More
              </T>
            </View>
          </View>
        </Card>
      </Sec>

      <Sec title="Pinned" flush>
        <ScrollView horizontal showsHorizontalScrollIndicator={false} snapToInterval={262} decelerationRate="fast" contentContainerStyle={{ gap: 12, paddingHorizontal: 20, paddingBottom: 2 }}>
          {u.pins.map(([n, d, l, st, f]) => (
            <Press key={n} scale={0.98} onPress={() => go(n === "lorx/lorx" ? "repo.html" : `repo.html?repo=${n}`)} style={{ width: 250, gap: 8, padding: 16, borderRadius: 20, backgroundColor: c.surface, borderWidth: scheme === "light" ? StyleSheet.hairlineWidth : 0, borderColor: c.line }}>
              <T mono={500} size={15}>
                {n}
              </T>
              <T size={14} muted lh={1.4} style={{ minHeight: 39 }}>
                {d}
              </T>
              <View style={{ flexDirection: "row", gap: 14 }}>
                <View style={{ flexDirection: "row", alignItems: "center", gap: 5 }}>
                  <View style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: c.fg }} />
                  <T size={13} muted>
                    {l}
                  </T>
                </View>
                <View style={{ flexDirection: "row", alignItems: "center", gap: 5 }}>
                  <Icon id="i-star" size={14} color={c.muted} />
                  <T size={13} muted>
                    {st.toLocaleString()}
                  </T>
                </View>
                <View style={{ flexDirection: "row", alignItems: "center", gap: 5 }}>
                  <Icon id="i-fork" size={14} color={c.muted} />
                  <T size={13} muted>
                    {f}
                  </T>
                </View>
              </View>
            </Press>
          ))}
        </ScrollView>
      </Sec>

      {me && (
        <Sec title="Settings">
          <Group>
            <Cell
              first
              left={<Ic id="m-moon" />}
              title="Appearance"
              right={
                <Seg<"light" | "dark" | "system">
                  style={{ width: 188 }}
                  options={[["light", "Light"], ["dark", "Dark"], ["system", "Auto"]]}
                  value={override ?? "system"}
                  onChange={(v) => setOverride(v === "system" ? null : (v as Scheme))}
                />
              }
            />
            <Cell left={<Ic id="d-bell" />} title="Notifications" val="Reviews, failures" chevron onPress={() => setSheet("notify")} />
            <Cell left={<Ic id="m-face" />} title="Lock with Face ID" sub="Asked before merging and approving" right={<Tgl label="Lock with Face ID" value={faceId} onChange={(v) => { setFaceId(v); toast(v ? "Face ID will be asked before merges and approvals" : "Face ID lock is off", "m-face"); }} />} />
            <Cell left={<Ic id="m-phone" />} title="Signed-in devices" val={String(1 + devices.filter(Boolean).length)} chevron onPress={() => setSheet("devices")} />
            <Cell left={<Ic id="d-key" />} title="Keys" val="3" chevron onPress={() => toast("2 SSH keys and 1 signing key. Manage them on the web.", "d-key")} />
            <Cell left={<Ic id="d-mark" />} title="About Lorx" val="1.4.0" chevron onPress={() => toast("lorx 1.4.0 (812) · bit 0.9.0", "d-mark")} />
          </Group>
          <Group style={{ marginTop: 16 }}>
            <Press onPress={() => setSheet("signout")} style={{ minHeight: 52, alignItems: "center", justifyContent: "center" }}>
              <T w={500} color={c.bad}>
                Sign out
              </T>
            </Press>
          </Group>
          <T size={12.5} muted style={{ textAlign: "center", marginTop: 14 }}>
            Signed in to lorx.dev as hallelx2
          </T>
        </Sec>
      )}
    </Screen>
  );
}
