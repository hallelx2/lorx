// Code: a folder listing or a highlighted file, ported from design-source/mobile/code.html.
import * as Clipboard from "expo-clipboard";
import { Image } from "expo-image";
import { useLocalSearchParams } from "expo-router";
import { useEffect, useRef, useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import type Animated from "react-native-reanimated";
import { highlight, LANG, type Seg } from "@/code/highlight";
import { COMMITS, FILES } from "@/mock/code";
import { useGo } from "@/nav";
import { monoItalic } from "@/theme/fonts";
import { alpha, useTheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Group, Cell, Lb, Sec, Tgl } from "@/ui/kit";
import { PEOPLE } from "@/ui/people";
import { NavBtn, Screen } from "@/ui/Screen";
import { Opt, Sheet } from "@/ui/Sheet";
import { T } from "@/ui/T";
import { useToast } from "@/ui/Toast";

const ALL = Object.keys(FILES);

function lastFor(p: string): [string, string] {
  const k = Object.keys(COMMITS)
    .filter((c) => p === c || p.startsWith(c + "/") || c.startsWith(p + "/"))
    .sort((a, b) => b.length - a.length)[0];
  return COMMITS[k] ?? ["Initial commit", "2mo"];
}

export default function Code() {
  const { c, scheme } = useTheme();
  const go = useGo();
  const toast = useToast();
  const params = useLocalSearchParams<{ path?: string; ref?: string; line?: string }>();
  const path = (params.path ?? "").replace(/^\/+|\/+$/g, "");
  const ref = params.ref ?? "main";
  const isFile = path in FILES;
  const parts = path ? path.split("/") : [];
  const name = parts.length ? parts[parts.length - 1] : "lorx";
  const [wrap, setWrap] = useState(true);
  const [sel, setSel] = useState<number | null>(params.line ? Number(params.line) : null);
  const [opts, setOpts] = useState(false);
  const scroll = useRef<Animated.ScrollView>(null);
  const lineY = useRef<Record<number, number>>({});
  const codeY = useRef(0);

  // scroll a linked line (search results, run logs) into the middle of the screen
  useEffect(() => {
    if (!params.line) return;
    const t = setTimeout(() => {
      const y = lineY.current[Number(params.line)];
      if (y != null) scroll.current?.scrollTo({ y: Math.max(0, codeY.current + y - 300), animated: true });
    }, 350);
    return () => clearTimeout(t);
  }, [params.line]);

  const kids = (() => {
    const pre = path ? path + "/" : "";
    const set = new Map<string, boolean>();
    ALL.filter((f) => f.startsWith(pre)).forEach((f) => {
      const [head, ...more] = f.slice(pre.length).split("/");
      set.set(head, set.get(head) || more.length > 0);
    });
    return [...set].sort((a, b) => Number(b[1]) - Number(a[1]) || a[0].localeCompare(b[0]));
  })();

  const src = isFile ? FILES[path] : "";
  const lines = src.split("\n");
  const ext = path.split(".").pop() ?? "";
  const [msg, when] = lastFor(isFile ? path : path || "crates");
  const link = (to: string) => go(`code.html?ref=${encodeURIComponent(ref)}${to ? `&path=${encodeURIComponent(to)}` : ""}`);

  const lastCommit = (extra?: React.ReactNode) => (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 10, marginTop: 14, marginHorizontal: 16, paddingVertical: 12, paddingHorizontal: 14, borderRadius: 16, backgroundColor: c.surface, borderWidth: scheme === "light" ? StyleSheet.hairlineWidth : 0, borderColor: c.line }}>
      <Image source={PEOPLE["women-21"]} style={{ width: 26, height: 26, borderRadius: 13 }} />
      <View style={{ flex: 1, minWidth: 0 }}>
        <T size={14} w={550} numberOfLines={1}>
          {msg}
        </T>
        <T size={12.5} muted>
          tomi · {when} ago ·{" "}
          <T mono size={12.5} muted>
            a41c9e2
          </T>
        </T>
      </View>
      {extra}
    </View>
  );

  return (
    <Screen
      title={name}
      titleMono
      back={parts.length > 1 ? parts[parts.length - 2] : "lorx"}
      scrollRef={scroll}
      largeContent={
        <T mono={600} size={26} lh={1.12} style={{ letterSpacing: 26 * -0.04 }} accessibilityRole="header">
          {name}
        </T>
      }
      right={isFile ? <NavBtn icon="d-dots" label="More" onPress={() => setOpts(true)} /> : undefined}
      overlay={
        <Sheet open={opts} onClose={() => setOpts(false)} title="File">
          <Opt title="Wrap long lines" onPress={() => setWrap(!wrap)} right={<Tgl value={wrap} onChange={setWrap} label="Wrap long lines" />} />
          <Opt left={<Icon id="d-link" size={22} />} title="Copy permalink" sub={<T mono size={13} muted>@a41c9e2</T>} onPress={() => { Clipboard.setStringAsync(`https://lorx.dev/lorx/lorx/blob/a41c9e2/${path}`).catch(() => {}); setOpts(false); toast("Permalink copied", "d-link"); }} />
          <Opt left={<Icon id="d-copy" size={22} />} title="Copy contents" onPress={() => { Clipboard.setStringAsync(src).catch(() => {}); setOpts(false); toast("Raw file copied", "d-copy"); }} />
          <Opt left={<Icon id="d-history" size={22} />} title="History" sub="14 commits" onPress={() => { setOpts(false); toast("Showing history on the web", "d-history"); }} />
        </Sheet>
      }
    >
      {/* .crumbs */}
      <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", columnGap: 4, rowGap: 2, paddingHorizontal: 20 }}>
        <Icon id="i-branch" size={13} color={c.muted} />
        <T mono size={13.5} muted>
          {ref}
        </T>
        <T mono size={13.5} muted>
          ·
        </T>
        <T mono size={13.5} onPress={() => link("")}>
          lorx
        </T>
        {parts.map((p, k) => (
          <View key={k} style={{ flexDirection: "row", gap: 4 }}>
            <T mono size={13.5} muted>
              /
            </T>
            {k === parts.length - 1 ? (
              <T mono={600} size={13.5}>
                {p}
              </T>
            ) : (
              <T mono size={13.5} onPress={() => link(parts.slice(0, k + 1).join("/"))}>
                {p}
              </T>
            )}
          </View>
        ))}
      </View>

      {isFile ? (
        <>
          {lastCommit()}
          <View style={{ flexDirection: "row", alignItems: "center", gap: 8, marginTop: 14, marginHorizontal: 16 }}>
            <T size={13} muted style={{ flex: 1 }}>
              {lines.length} lines · {(new TextEncoder().encode(src).length / 1024).toFixed(1)} KB
            </T>
            <Lb>{LANG[ext] ?? ext}</Lb>
          </View>
          <View onLayout={(e) => (codeY.current = e.nativeEvent.layout.y)} style={{ marginTop: 10, backgroundColor: c.surface, borderTopWidth: StyleSheet.hairlineWidth, borderBottomWidth: StyleSheet.hairlineWidth, borderColor: c.line, paddingVertical: 10 }}>
            <ScrollView horizontal={!wrap} scrollEnabled={!wrap} showsHorizontalScrollIndicator={false}>
              <View style={!wrap ? { minWidth: "100%" } : { width: "100%" }}>
                {lines.map((l, i) => (
                  <Pressable
                    key={i}
                    onLayout={(e) => (lineY.current[i + 1] = e.nativeEvent.layout.y)}
                    onPress={() => {
                      const on = sel !== i + 1;
                      setSel(on ? i + 1 : null);
                      if (on) {
                        Clipboard.setStringAsync(`https://lorx.dev/lorx/lorx/blob/${ref}/${path}#L${i + 1}`).catch(() => {});
                        toast(`Link to line ${i + 1} copied`, "d-link");
                      }
                    }}
                    accessibilityLabel={`Line ${i + 1}`}
                    style={({ pressed }) => [{ flexDirection: "row" }, (pressed || sel === i + 1) && { backgroundColor: alpha(c.accent, 0.12) }]}
                  >
                    <T mono size={12.5} lh={1.65} muted style={{ width: 40, textAlign: "right", paddingRight: 12, opacity: 0.7 }}>
                      {i + 1}
                    </T>
                    <CodeLine segs={highlight(l, ext)} wrap={wrap} />
                  </Pressable>
                ))}
              </View>
            </ScrollView>
          </View>
        </>
      ) : (
        <>
          {lastCommit(<Lb>{`${ALL.length * 23 + 1188} commits`}</Lb>)}
          <Sec style={{ marginTop: 14 }}>
            <Group>
              {kids.map(([n, dir], i) => {
                const p = path ? `${path}/${n}` : n;
                const [m, w] = lastFor(p);
                return (
                  <Cell
                    key={n}
                    first={i === 0}
                    left={<View style={{ width: 22, alignItems: "center" }}><Icon id={dir ? "d-folder" : "d-file"} size={18} color={dir ? c.fg : c.muted} /></View>}
                    title={<T mono={500} size={15} numberOfLines={1}>{n}</T>}
                    sub={m}
                    val={<T size={13} muted>{w}</T>}
                    onPress={() => link(p)}
                  />
                );
              })}
            </Group>
          </Sec>
        </>
      )}
    </Screen>
  );
}

function CodeLine({ segs, wrap }: { segs: Seg[]; wrap: boolean }) {
  const { c } = useTheme();
  const colour = { k: c.fg, s: c.accentText, c: c.muted, n: c.ink2, t: c.ink2, "": c.fg };
  return (
    <T mono size={12.5} lh={1.65} style={[{ paddingRight: 14 }, wrap && { flex: 1 }]} numberOfLines={wrap ? undefined : 1}>
      {segs.length ? segs.map(([k, t], i) => (
        <T key={i} mono={k === "k" ? 600 : k === "n" ? 500 : 400} size={12.5} lh={1.65} color={colour[k]} style={k === "c" ? monoItalic : undefined}>
          {t}
        </T>
      )) : " "}
    </T>
  );
}
