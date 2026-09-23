// Search, ported from design-source/mobile/search.html.
import { useLocalSearchParams } from "expo-router";
import { Fragment, useMemo, useRef, useState } from "react";
import { StyleSheet, TextInput, View } from "react-native";
import { DATA, JUMP, RECENT, TRY, type Hit } from "@/mock/search";
import { useGo } from "@/nav";
import { alpha, useTheme } from "@/theme/theme";
import { Icon } from "@/ui/Icon";
import { Av, Cell, Group, Ic, Press, Sec, Seg } from "@/ui/kit";
import { Screen } from "@/ui/Screen";
import { T } from "@/ui/T";

/**
 * Splits text into [segment, isMatch] pairs for every query word, in one pass.
 * (The design's highlighter re-ran a regex per word over already-marked HTML, which broke
 * its own <mark> tags on queries like "lease ma"; HAL-1463.)
 */
function highlight(text: string, words: string[]): [string, boolean][] {
  const ws = words.filter((w) => w.length > 1).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (!ws.length) return [[text, false]];
  return text.split(new RegExp(`(${ws.join("|")})`, "ig")).filter(Boolean).map((part) => [part, ws.some((w) => new RegExp(`^${w}$`, "i").test(part))]);
}

export default function Search() {
  const { c } = useTheme();
  const go = useGo();
  const params = useLocalSearchParams<{ q?: string }>();
  const input = useRef<TextInput>(null);
  const [q, setQ] = useState(params.q ?? "");
  const [focus, setFocus] = useState(!!params.q);
  const [scope, setScope] = useState<"all" | "repo">("all");
  const [recent, setRecent] = useState(RECENT);

  const v = q.trim();
  const words = v.toLowerCase().split(/\s+/).map((w) => w.replace(/^[\w-]+:/, "")).filter(Boolean);
  const hits = useMemo(() => DATA.filter((d) => (scope === "all" || d.repo) && words.every((w) => `${d.t} ${d.s} ${d.code ? d.code[1] : ""} ${d.tags ?? ""}`.toLowerCase().includes(w))), [v, scope]); // eslint-disable-line react-hooks/exhaustive-deps
  const groups = [...new Set(hits.map((h) => h.g))];

  const remember = () => v && setRecent((r) => [v, ...r.filter((x) => x !== v)].slice(0, 6));
  const tryQuery = (t: string) => {
    setQ(t);
    setFocus(true);
  };
  const cancel = () => {
    setQ("");
    setFocus(false);
    input.current?.blur();
  };

  const bar = (
    <View>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 10, paddingTop: 4, paddingHorizontal: 16, paddingBottom: 10 }}>
        <View style={{ flex: 1, flexDirection: "row", alignItems: "center", gap: 8, height: 38, paddingHorizontal: 10, borderRadius: 12, backgroundColor: c.fill2 }}>
          <Icon id="i-search" size={17} color={c.muted} />
          <TextInput
            ref={input}
            value={q}
            onChangeText={setQ}
            onFocus={() => setFocus(true)}
            onSubmitEditing={remember}
            placeholder="Code, changes, issues, people"
            placeholderTextColor={c.muted}
            accessibilityLabel="Search Lorx"
            returnKeyType="search"
            autoCapitalize="none"
            autoCorrect={false}
            style={{ flex: 1, height: "100%", fontFamily: "Geist_400Regular", fontSize: 16.5, color: c.fg, paddingVertical: 0 }}
          />
          {v ? (
            <Press onPress={() => { setQ(""); input.current?.focus(); }} accessibilityLabel="Clear" style={{ width: 20, height: 20, borderRadius: 10, backgroundColor: c.muted, opacity: 0.8, alignItems: "center", justifyContent: "center" }}>
              <Icon id="d-x" size={11} color={c.surface} />
            </Press>
          ) : null}
        </View>
        {focus ? (
          <Press onPress={cancel} accessibilityRole="button">
            <T size={17}>Cancel</T>
          </Press>
        ) : null}
      </View>
      {v ? (
        <View style={{ paddingHorizontal: 16, paddingBottom: 6 }}>
          <Seg options={[["all", "Everywhere"], ["repo", "lorx/lorx"]]} value={scope} onChange={setScope} />
        </View>
      ) : null}
    </View>
  );

  return (
    <Screen title="Search" tabs stickyBar={bar} focus={focus} scrollProps={{ keyboardShouldPersistTaps: "handled", keyboardDismissMode: "on-drag" }}>
      {!v ? (
        <>
          <Sec title="Recent" actionLabel="Clear" action={() => setRecent([])} style={{ marginTop: 14 }}>
            <Group>
              {recent.length ? (
                recent.map((r, i) => (
                  <View key={r} style={{ flexDirection: "row", alignItems: "center", minHeight: 52, paddingHorizontal: 16 }}>
                    {i > 0 && <View style={{ position: "absolute", top: 0, left: 51, right: 0, height: StyleSheet.hairlineWidth, backgroundColor: c.line }} />}
                    <Icon id="d-clock" size={18} color={c.muted} />
                    <Press onPress={() => tryQuery(r)} style={{ flex: 1, paddingVertical: 14, paddingLeft: 13 }}>
                      <T w={500}>{r}</T>
                    </Press>
                    <Press onPress={() => setRecent((x) => x.filter((y) => y !== r))} accessibilityLabel={`Remove ${r}`} style={{ width: 32, height: 32, alignItems: "center", justifyContent: "center", marginRight: -8 }}>
                      <Icon id="d-x" size={14} color={c.muted} />
                    </Press>
                  </View>
                ))
              ) : (
                <Cell first title={<T size={13.5} muted>Nothing yet</T>} />
              )}
            </Group>
          </Sec>
          <Sec title="Jump to">
            <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 10 }}>
              {JUMP.map((j) => (
                <Press key={j.t} scale={0.97} onPress={() => go(j.href)} style={{ width: "48.5%", gap: 14, padding: 14, borderRadius: 18, backgroundColor: c.surface, borderWidth: StyleSheet.hairlineWidth, borderColor: c.line }}>
                  <Icon id={j.ic} size={22} />
                  <View>
                    <T size={15} w={600}>
                      {j.t}
                    </T>
                    <T size={13} muted>
                      {j.s}
                    </T>
                  </View>
                </Press>
              ))}
            </View>
          </Sec>
          <Sec title="Try">
            <Group>
              {TRY.map(([t, s], i) => (
                <Cell key={t} first={i === 0} flush title={<T mono={500} size={14.5}>{t}</T>} sub={s} onPress={() => tryQuery(t)} />
              ))}
            </Group>
          </Sec>
        </>
      ) : !hits.length ? (
        <View style={{ paddingVertical: 60, paddingHorizontal: 40 }}>
          <T size={19} w={650} style={{ textAlign: "center", marginBottom: 4 }}>
            No results for “{v}”
          </T>
          <T size={15} muted style={{ textAlign: "center" }}>
            Try fewer words, or search everywhere.
          </T>
        </View>
      ) : (
        groups.map((g) => {
          const hs = hits.filter((h) => h.g === g);
          return (
            <Fragment key={g}>
              <View style={{ flexDirection: "row", justifyContent: "space-between", paddingTop: 20, paddingHorizontal: 20, paddingBottom: 8 }}>
                <T size={13} w={600} muted>
                  {g}
                </T>
                <T size={13} w={600} muted>
                  {hs.length}
                </T>
              </View>
              <Group style={{ marginHorizontal: 16 }}>
                {hs.map((h, i) => (
                  <Result key={h.t} hit={h} words={words} first={i === 0} mono={!!h.code || g === "Repositories"} onPress={() => { remember(); go(h.href); }} />
                ))}
              </Group>
            </Fragment>
          );
        })
      )}
    </Screen>
  );
}

function Marked({ text, words, size, mono, w, muted, lines }: { text: string; words: string[]; size: number; mono?: boolean; w?: 400 | 500; muted?: boolean; lines?: number }) {
  const { c } = useTheme();
  return (
    <T size={size} mono={mono ? (w ?? 400) as 400 | 500 : undefined} w={mono ? undefined : w} muted={muted} numberOfLines={lines}>
      {highlight(text, words).map(([part, hit], i) =>
        hit ? (
          <T key={i} size={size} mono={mono ? (w ?? 400) as 400 | 500 : undefined} w={mono ? undefined : w} muted={muted} style={{ backgroundColor: alpha(c.accent, 0.24), borderRadius: 3 }}>
            {part}
          </T>
        ) : (
          part
        ),
      )}
    </T>
  );
}

function Result({ hit: h, words, first, mono, onPress }: { hit: Hit; words: string[]; first: boolean; mono: boolean; onPress: () => void }) {
  const { c } = useTheme();
  return (
    <Cell
      first={first}
      onPress={onPress}
      left={h.img ? <Av who={h.img} /> : <Ic id={h.code ? "d-file" : h.ic!} />}
      title={
        <View>
          <Marked text={h.t} words={words} size={mono ? 14 : 16} mono={mono} w={500} lines={mono ? 1 : 2} />
          <Marked text={h.s} words={words} size={13.5} muted lines={1} />
          {h.code ? (
            <View style={{ marginTop: 6, paddingVertical: 8, paddingHorizontal: 10, borderRadius: 10, backgroundColor: c.fill }}>
              <T mono size={12.5} lh={1.6} color={c.ink2} numberOfLines={1}>
                <T mono size={12.5} muted>
                  {h.code[0]}
                  {"   "}
                </T>
                {highlight(h.code[1], words).map(([part, hit], i) =>
                  hit ? (
                    <T key={i} mono size={12.5} color={c.ink2} style={{ backgroundColor: alpha(c.accent, 0.24) }}>
                      {part}
                    </T>
                  ) : (
                    part
                  ),
                )}
              </T>
            </View>
          ) : null}
        </View>
      }
    />
  );
}
