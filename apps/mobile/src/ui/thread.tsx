// Conversation pieces shared by change requests, issues and agent sessions (cr.html .msg, .bubble, .event, .dl).
import { Image } from "expo-image";
import type { ReactNode } from "react";
import { StyleSheet, View } from "react-native";
import { sansItalic } from "@/theme/fonts";
import { useTheme } from "@/theme/theme";
import { Icon, type IconId } from "./Icon";
import { PEOPLE, type Person } from "./people";
import { T } from "./T";

/* .msg: avatar (or a bot tile) beside a who-line and content */
export function Msg({ who, bot, whoLine, children }: { who?: Person; bot?: IconId; whoLine: ReactNode; children: ReactNode }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: "row", gap: 10, marginTop: 16 }}>
      {bot ? (
        <View style={{ width: 32, height: 32, borderRadius: 10, backgroundColor: c.fg, alignItems: "center", justifyContent: "center" }}>
          <Icon id={bot} size={18} color={c.bg} />
        </View>
      ) : (
        <Image source={PEOPLE[who!]} style={{ width: 32, height: 32, borderRadius: 16 }} />
      )}
      <View style={{ flex: 1, minWidth: 0 }}>
        <T size={14} muted>
          {whoLine}
        </T>
        {children}
      </View>
    </View>
  );
}

/* .bubble */
export function Bubble({ children }: { children: ReactNode }) {
  const { c, scheme } = useTheme();
  return (
    <View style={[{ marginTop: 6, padding: 14, borderTopLeftRadius: 4, borderTopRightRadius: 18, borderBottomLeftRadius: 18, borderBottomRightRadius: 18, backgroundColor: c.surface, gap: 8 }, scheme === "light" && { borderWidth: StyleSheet.hairlineWidth, borderColor: c.line }]}>
      {children}
    </View>
  );
}

export function P({ children }: { children: ReactNode }) {
  const { c } = useTheme();
  return (
    <T size={15.5} lh={1.5} color={c.ink2}>
      {children}
    </T>
  );
}

/** Inline code in prose. */
export function C({ children, size = 13 }: { children: ReactNode; size?: number }) {
  const { c } = useTheme();
  return (
    <T mono size={size} style={{ backgroundColor: c.fill2 }}>
      {` ${children} `}
    </T>
  );
}

/* .prose ul: 20px indent, the disc hanging in it, wrapped lines aligned with the text */
export function Bullets({ items, size = 15 }: { items: ReactNode[]; size?: number }) {
  const { c } = useTheme();
  return (
    <View style={{ gap: 4 }}>
      {items.map((it, i) => (
        <View key={i} style={{ flexDirection: "row" }}>
          <T size={size} lh={1.45} color={c.ink2} style={{ width: 20, paddingLeft: 4 }}>
            •
          </T>
          <View style={{ flex: 1 }}>{typeof it === "string" ? <T size={size} lh={1.45} color={c.ink2}>{it}</T> : it}</View>
        </View>
      ))}
    </View>
  );
}

/* .event: a line on the timeline, its icon sitting on the rail */
export function Event({ icon, children }: { icon: IconId; children: ReactNode }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 10, marginTop: 16, marginLeft: 11, paddingLeft: 21, borderLeftWidth: 1.5, borderLeftColor: c.line, minHeight: 30 }}>
      <View style={{ position: "absolute", left: -9, backgroundColor: c.bg, paddingVertical: 3 }}>
        <Icon id={icon} size={16} />
      </View>
      <T size={14} muted style={{ flex: 1 }}>
        {children}
      </T>
    </View>
  );
}

export const B = ({ children }: { children: ReactNode }) => (
  <T size={14} w={600}>
    {children}
  </T>
);

/* .dl: one diff line. Hunks span the row; add/del lines tint the row. */
export function DiffRow({ kind, a, b, text, size = 12 }: { kind: "hunk" | "ctx" | "add" | "del"; a?: number; b?: number; text: string; size?: number }) {
  const { c } = useTheme();
  if (kind === "hunk")
    return (
      <View style={{ backgroundColor: c.fill, paddingVertical: 3, paddingHorizontal: 8 }}>
        <T mono size={size} lh={1.6} muted>
          {text}
        </T>
      </View>
    );
  const bg = kind === "add" ? c.addBg : kind === "del" ? c.delBg : undefined;
  const num = (n?: number) => (
    <T mono size={11} lh={1.6 * (size / 11)} muted style={{ width: 30, textAlign: "right", paddingHorizontal: 6, opacity: 0.7 }}>
      {n || ""}
    </T>
  );
  return (
    <View style={{ flexDirection: "row", backgroundColor: bg }}>
      {num(a)}
      {num(b)}
      <T mono size={size} lh={1.6} style={{ flex: 1, paddingLeft: 6, paddingRight: 6 }}>
        {kind === "add" ? "+" : kind === "del" ? "−" : " "}
        {text}
      </T>
    </View>
  );
}

/** Prose where `backticks` mark inline code, **stars** mark bold, and @mentions are bold. */
/** `code` "chip" is .prose code (tinted); "plain" is mono only, as in the agent op log. */
export function Rich({ text, size = 15.5, color, children, lh = 1.5, code = "chip", italic }: { text: string; size?: number; color?: string; children?: ReactNode; lh?: number; code?: "chip" | "plain"; italic?: boolean }) {
  const { c } = useTheme();
  return (
    <T size={size} lh={lh} color={color ?? c.ink2} style={italic ? sansItalic : undefined}>
      {text.split(/(`[^`]+`|\*\*[^*]+\*\*|@\w+)/g).filter(Boolean).map((part, i) =>
        part.startsWith("`") ? (
          code === "plain" ? (
            <T key={i} mono size={size - 1.5} color={color ?? c.fg}>
              {part.slice(1, -1)}
            </T>
          ) : (
            <C key={i} size={size - 2.5}>
              {part.slice(1, -1)}
            </C>
          )
        ) : part.startsWith("@") || part.startsWith("**") ? (
          <T key={i} size={size} w={600} color={color ?? c.fg}>
            {part.replace(/^\*\*|\*\*$/g, "")}
          </T>
        ) : (
          part
        ),
      )}
      {children}
    </T>
  );
}
