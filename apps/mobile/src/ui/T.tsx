import { Text, type TextProps, type TextStyle } from "react-native";
import { mono as monoFace, sans, type MonoWeight, type SansWeight } from "@/theme/fonts";
import { useTheme } from "@/theme/theme";

type Props = TextProps & {
  size?: number;
  /** CSS line-height as a multiple, like the design's `16px/1.4`. */
  lh?: number;
  /** CSS letter-spacing in em, like the design's `-0.02em`. */
  ls?: number;
  w?: SansWeight;
  mono?: boolean | MonoWeight;
  color?: string;
  tnum?: boolean;
  muted?: boolean;
};

/** Text in the design's type: Geist 16px/1.4 at -0.01em unless told otherwise. */
export function T({ size = 16, lh = 1.4, ls = -0.01, w = 400, mono, color, tnum, muted, style, ...rest }: Props) {
  const { c } = useTheme();
  const face: TextStyle = mono ? monoFace(mono === true ? 400 : mono) : sans(w);
  return (
    <Text
      {...rest}
      style={[
        face,
        {
          fontSize: size,
          lineHeight: Math.round(size * lh),
          letterSpacing: mono ? 0 : size * ls,
          color: color ?? (muted ? c.muted : c.fg),
          fontVariant: tnum ? ["tabular-nums"] : undefined,
        },
        style,
      ]}
    />
  );
}
