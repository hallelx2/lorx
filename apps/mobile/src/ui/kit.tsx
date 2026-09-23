// The design's shared components from design-source/mobile/mobile.css, one per CSS class family.
import * as Haptics from "expo-haptics";
import { Image } from "expo-image";
import { useEffect, type ReactNode } from "react";
import { Pressable, StyleSheet, TextInput, View, type StyleProp, type ViewStyle, type PressableProps } from "react-native";
import Animated, { interpolate, interpolateColor, useAnimatedStyle, useSharedValue, withRepeat, withSequence, withSpring, withTiming } from "react-native-reanimated";
import { alpha, useTheme } from "@/theme/theme";
import { Icon, type IconId } from "./Icon";
import { PEOPLE, type Person } from "./people";
import { T } from "./T";

export const tap = (style: "light" | "select" = "light") =>
  style === "select" ? Haptics.selectionAsync().catch(() => {}) : Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light).catch(() => {});

/** Pressable that dims or scales while pressed, like the design's :active rules. */
export function Press({ style, dim = 0.5, scale, children, ...rest }: PressableProps & { style?: StyleProp<ViewStyle>; dim?: number; scale?: number; children: ReactNode }) {
  return (
    <Pressable {...rest} style={({ pressed }) => [style, pressed && (scale ? { transform: [{ scale }] } : { opacity: dim })]}>
      {children}
    </Pressable>
  );
}

/* .dot */
export function Dot({ kind, size = 8 }: { kind?: "ok" | "bad" | "run"; size?: number }) {
  const { c } = useTheme();
  const o = useSharedValue(1);
  useEffect(() => {
    if (kind === "run") o.set(withRepeat(withSequence(withTiming(0.25, { duration: 650 }), withTiming(1, { duration: 650 })), -1));
  }, [kind, o]);
  const pulse = useAnimatedStyle(() => ({ opacity: kind === "run" ? o.value : kind ? 1 : 0.45 }));
  const bg = kind === "ok" ? c.accent : kind === "bad" ? c.bad : kind === "run" ? c.fg : c.muted;
  return <Animated.View style={[{ width: size, height: size, borderRadius: size / 2, backgroundColor: bg }, pulse]} />;
}

/* .badge */
export function Badge({ children, solid }: { children: ReactNode; solid?: boolean }) {
  const { c } = useTheme();
  return (
    <View style={{ minWidth: 22, height: 22, paddingHorizontal: 7, borderRadius: 11, backgroundColor: solid ? c.fg : c.fill2, alignItems: "center", justifyContent: "center" }}>
      <T size={13} w={600} tnum color={solid ? c.bg : c.fg} lh={1.2}>
        {children}
      </T>
    </View>
  );
}

/* .lb */
export function Lb({ children }: { children: ReactNode }) {
  const { c } = useTheme();
  return (
    <View style={{ height: 22, paddingHorizontal: 8, borderRadius: 11, borderWidth: 1, borderColor: c.line, justifyContent: "center" }}>
      <T size={12.5} w={550} color={c.ink2} lh={1.2} numberOfLines={1}>
        {children}
      </T>
    </View>
  );
}

/* .sev */
export function Sev({ children, high, color }: { children: ReactNode; high?: boolean; color?: string }) {
  const { c } = useTheme();
  return (
    <T mono={600} size={11} lh={1.2} color={color ?? (high ? c.bad : c.muted)} style={{ textTransform: "uppercase", letterSpacing: 11 * 0.04 }}>
      {children}
    </T>
  );
}

/* .btn */
type BtnKind = "ink" | "accent" | "soft";
export function Btn({ kind = "ink", sm, block, disabled, icon, children, onPress, style, fg, bg }: { kind?: BtnKind; sm?: boolean; block?: boolean; disabled?: boolean; icon?: IconId; children?: ReactNode; onPress?: () => void; style?: StyleProp<ViewStyle>; fg?: string; bg?: string }) {
  const { c } = useTheme();
  let background = kind === "ink" ? c.fg : kind === "accent" ? c.accent : c.fill2;
  let color = kind === "ink" ? c.bg : kind === "accent" ? c.onFill : c.fg;
  if (disabled && kind === "accent") {
    background = c.fill2;
    color = c.muted;
  }
  return (
    <Press
      scale={0.97}
      disabled={disabled}
      onPress={() => {
        tap();
        onPress?.();
      }}
      style={[
        { height: sm ? 36 : 50, paddingHorizontal: sm ? 15 : 22, borderRadius: sm ? 18 : 25, flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 8, backgroundColor: bg ?? background },
        block && { alignSelf: "stretch" },
        disabled && kind !== "accent" && { opacity: 0.4 },
        style,
      ]}
    >
      {icon && <Icon id={icon} size={sm ? 16 : 19} color={fg ?? color} />}
      {typeof children === "string" ? (
        <T size={sm ? 14.5 : 16.5} w={600} ls={-0.015} color={fg ?? color} lh={1.2}>
          {children}
        </T>
      ) : (
        children
      )}
    </Press>
  );
}

/* .chip */
export function Chip({ label, pressed, n, icon, onPress }: { label: string; pressed?: boolean; n?: number | string; icon?: IconId; onPress?: () => void }) {
  const { c } = useTheme();
  return (
    <Press
      onPress={() => {
        tap("select");
        onPress?.();
      }}
      style={{ height: 34, paddingHorizontal: 14, borderRadius: 17, backgroundColor: pressed ? c.fg : c.surface, borderWidth: pressed ? 0 : 1, borderColor: c.line, flexDirection: "row", alignItems: "center", gap: 6 }}
    >
      {icon && <Icon id={icon} size={16} color={pressed ? c.bg : c.fg} />}
      <T size={14.5} w={500} lh={1.2} color={pressed ? c.bg : c.fg}>
        {label}
      </T>
      {n != null && (
        <T size={12.5} tnum lh={1.2} color={pressed ? c.bg : c.fg} style={{ opacity: 0.7 }}>
          {n}
        </T>
      )}
    </Press>
  );
}

/* .seg */
/* .seg; an option may carry a muted count ("Changes 4") */
export function Seg<K extends string>({ options, value, onChange, style }: { options: ([K, string] | [K, string, string | number])[]; value: K; onChange: (k: K) => void; style?: StyleProp<ViewStyle> }) {
  const { c } = useTheme();
  return (
    <View style={[{ flexDirection: "row", padding: 2, borderRadius: 10, backgroundColor: c.fill2 }, style]} accessibilityRole="tablist">
      {options.map(([k, label, n]) => {
        const on = k === value;
        return (
          <Pressable
            key={k}
            accessibilityRole="tab"
            accessibilityState={{ selected: on }}
            onPress={() => {
              tap("select");
              onChange(k);
            }}
            style={[
              { flex: 1, height: 32, borderRadius: 8, alignItems: "center", justifyContent: "center" },
              on && { backgroundColor: c.segOn, shadowColor: "#000", shadowOpacity: 0.12, shadowRadius: 4, shadowOffset: { width: 0, height: 1 }, elevation: 1 },
            ]}
          >
            <T size={14} w={on ? 600 : 500} lh={1.2}>
              {label}
              {n !== undefined ? <T size={14} w={on ? 600 : 500} lh={1.2} muted>{` ${n}`}</T> : null}
            </T>
          </Pressable>
        );
      })}
    </View>
  );
}

/* .tgl: the iOS switch, drawn so it is the same on Android */
export function Tgl({ value, onChange, label }: { value: boolean; onChange: (v: boolean) => void; label?: string }) {
  const { c } = useTheme();
  const p = useSharedValue(value ? 1 : 0);
  useEffect(() => {
    p.set(withSpring(value ? 1 : 0, { damping: 14, stiffness: 220 }));
  }, [value, p]);
  const off = c.tglOff;
  const track = useAnimatedStyle(() => ({ backgroundColor: interpolateColor(p.value, [0, 1], [off, c.accent]) }));
  const knob = useAnimatedStyle(() => ({ transform: [{ translateX: interpolate(p.value, [0, 1], [0, 20]) }] }));
  return (
    <Pressable accessibilityRole="switch" accessibilityState={{ checked: value }} accessibilityLabel={label} onPress={() => { tap("select"); onChange(!value); }}>
      <Animated.View style={[{ width: 51, height: 31, borderRadius: 16, padding: 2 }, track]}>
        <Animated.View style={[{ width: 27, height: 27, borderRadius: 14, backgroundColor: "#fff", shadowColor: "#000", shadowOpacity: 0.22, shadowRadius: 6, shadowOffset: { width: 0, height: 2 }, elevation: 2 }, knob]} />
      </Animated.View>
    </Pressable>
  );
}

/* .sfield */
export function SField({ value, onChangeText, placeholder, autoFocus, onSubmit }: { value: string; onChangeText: (v: string) => void; placeholder: string; autoFocus?: boolean; onSubmit?: () => void }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 8, height: 38, paddingHorizontal: 10, borderRadius: 12, backgroundColor: c.fill2 }}>
      <Icon id="i-search" size={17} color={c.muted} />
      <TextInput
        value={value}
        onChangeText={onChangeText}
        placeholder={placeholder}
        placeholderTextColor={c.muted}
        autoFocus={autoFocus}
        onSubmitEditing={onSubmit}
        returnKeyType="search"
        autoCorrect={false}
        autoCapitalize="none"
        style={{ flex: 1, height: "100%", fontFamily: "Geist_400Regular", fontSize: 16.5, color: c.fg, paddingVertical: 0 }}
      />
      {value ? (
        <Press onPress={() => onChangeText("")} accessibilityLabel="Clear" style={{ width: 20, height: 20, borderRadius: 10, backgroundColor: c.muted, opacity: 0.8, alignItems: "center", justifyContent: "center" }}>
          <Icon id="d-x" size={11} color={c.surface} />
        </Press>
      ) : null}
    </View>
  );
}

/* .term: a log block. Each line is a list of [kind, text] segments; kind is "" | "d" (dim) | "ok" | "e" (error). */
export type TermLine = [string, string][];
export function Term({ lines, style }: { lines: TermLine[]; style?: StyleProp<ViewStyle> }) {
  const { c } = useTheme();
  const colour = (k: string) => (k === "d" ? c.logDim : k === "ok" ? c.termOk : k === "e" ? c.termErr : c.logFg);
  return (
    <View style={[{ borderRadius: 16, backgroundColor: c.logBg, paddingVertical: 12, paddingHorizontal: 14 }, style]}>
      {lines.map((segs, i) => (
        <T key={i} mono size={12.5} lh={1.7} color={c.logFg}>
          {segs.map(([k, t], j) => (
            <T key={j} mono size={12.5} lh={1.7} color={colour(k)}>
              {t}
            </T>
          ))}
        </T>
      ))}
    </View>
  );
}

/** Parses the design's term markup shorthand: `<span class="d">$</span> cmd` lines into segments. */
export function termLines(src: string): TermLine[] {
  return src.split("\n").map((line) => {
    const segs: TermLine = [];
    const re = /<span class="(d|ok|e)">([\s\S]*?)<\/span>/g;
    let at = 0;
    for (const m of line.matchAll(re)) {
      if (m.index! > at) segs.push(["", line.slice(at, m.index)]);
      segs.push([m[1], m[2]]);
      at = m.index! + m[0].length;
    }
    if (at < line.length) segs.push(["", line.slice(at)]);
    return segs.map(([k, t]) => [k, t.replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">")] as [string, string]);
  });
}

/* .sec + .sec-h */
export function Sec({ title, action, actionLabel, small, children, style, flush }: { title?: string; action?: () => void; actionLabel?: string; small?: string; children: ReactNode; style?: StyleProp<ViewStyle>; flush?: boolean }) {
  const { c } = useTheme();
  return (
    <View style={[{ paddingHorizontal: flush ? 0 : 16, marginTop: 26 }, style]}>
      {title ? (
        <View style={{ flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", paddingHorizontal: flush ? 24 : 4, paddingBottom: 8 }}>
          <T size={20} w={650} ls={-0.025} lh={1.2} accessibilityRole="header">
            {title}
          </T>
          {small ? (
            <T size={13} muted lh={1.2}>
              {small}
            </T>
          ) : null}
          {actionLabel ? (
            <Press onPress={action}>
              <T size={15} w={500} color={c.accentText} lh={1.2}>
                {actionLabel}
              </T>
            </Press>
          ) : null}
        </View>
      ) : null}
      {children}
    </View>
  );
}

/* .group: inset grouped list; hairline outline in light mode */
export function Group({ children, style }: { children: ReactNode; style?: StyleProp<ViewStyle> }) {
  const { c, scheme } = useTheme();
  // dark has no visible border, but keeps a transparent one: a rounded overflow clip without a border is an
  // outline clip on Android, and content clipped that way vanishes inside a BlurTargetView (see Frost.tsx)
  return <View style={[{ borderRadius: 18, backgroundColor: c.surface, overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderColor: scheme === "light" ? c.line : "transparent" }, style]}>{children}</View>;
}

/* .card */
export function Card({ children, style }: { children: ReactNode; style?: StyleProp<ViewStyle> }) {
  const { c, scheme } = useTheme();
  return <View style={[{ borderRadius: 20, backgroundColor: c.surface, padding: 16 }, scheme === "light" && { borderWidth: StyleSheet.hairlineWidth, borderColor: c.line }, style]}>{children}</View>;
}

/* .cell .ic */
export function Ic({ id, dark }: { id: IconId; dark?: boolean }) {
  const { c } = useTheme();
  return (
    <View style={{ width: 32, height: 32, borderRadius: 9, alignItems: "center", justifyContent: "center", backgroundColor: dark ? c.fg : c.fill2 }}>
      <Icon id={id} size={18} color={dark ? c.bg : c.fg} />
    </View>
  );
}

export function Av({ who, size = 34, ring }: { who: Person; size?: number; ring?: string }) {
  return <Image source={PEOPLE[who]} style={[{ width: size, height: size, borderRadius: size / 2 }, ring ? { borderWidth: 2, borderColor: ring } : null]} contentFit="cover" />;
}

/* .cell: one row of a group. Separator inset matches the design: 60px after an icon, 16px when flush. */
export function Cell({ left, title, sub, val, right, chevron, onPress, first, flush, titleStyle, minHeight = 52, children }: { left?: ReactNode; title?: ReactNode; sub?: ReactNode; val?: ReactNode; right?: ReactNode; chevron?: boolean; onPress?: () => void; first?: boolean; flush?: boolean; titleStyle?: object; minHeight?: number; children?: ReactNode }) {
  const { c } = useTheme();
  return (
    <Pressable onPress={onPress ? () => { tap(); onPress(); } : undefined} style={({ pressed }) => [{ flexDirection: "row", alignItems: "center", gap: 13, minHeight, paddingVertical: 10, paddingHorizontal: 16 }, pressed && onPress && { backgroundColor: c.fill }]}>
      {!first && <View style={{ position: "absolute", top: 0, right: 0, left: flush ? 16 : 60, height: StyleSheet.hairlineWidth, backgroundColor: c.line }} />}
      {left}
      {children ?? (
        <View style={{ flex: 1, minWidth: 0 }}>
          {typeof title === "string" ? (
            <T w={500} numberOfLines={1} style={titleStyle}>
              {title}
            </T>
          ) : (
            title
          )}
          {typeof sub === "string" ? (
            <T size={13.5} muted numberOfLines={1} style={{ marginTop: 1 }}>
              {sub}
            </T>
          ) : (
            sub
          )}
        </View>
      )}
      {typeof val === "string" || typeof val === "number" ? (
        <T size={15} muted tnum>
          {val}
        </T>
      ) : (
        val
      )}
      {right}
      {chevron && <View style={{ opacity: 0.7 }}><Icon id="d-chev-r" size={14} color={c.muted} /></View>}
    </Pressable>
  );
}

/** Inline code, like the design's .inl-code. Use inside a <T>. */
export function Code({ children }: { children: ReactNode }) {
  const { c } = useTheme();
  return (
    <T mono size={13.5} style={{ backgroundColor: c.fill2 }}>
      {` ${children} `}
    </T>
  );
}

export { alpha };
