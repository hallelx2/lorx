import type { TextStyle } from "react-native";
import { Geist_400Regular, Geist_400Regular_Italic, Geist_500Medium, Geist_600SemiBold, Geist_700Bold } from "@expo-google-fonts/geist";
import { GeistMono_400Regular, GeistMono_400Regular_Italic, GeistMono_500Medium, GeistMono_600SemiBold } from "@expo-google-fonts/geist-mono";

/** Every face useFonts must load. React Native resolves a face by family name and never synthesises weights. */
export const FONT_FILES = {
  Geist_400Regular,
  Geist_400Regular_Italic,
  Geist_500Medium,
  Geist_600SemiBold,
  Geist_700Bold,
  GeistMono_400Regular,
  GeistMono_400Regular_Italic,
  GeistMono_500Medium,
  GeistMono_600SemiBold,
};

/**
 * Weights the design asks for. The design uses Geist's variable font, so it also asks for
 * 450, 550 and 650; React Native loads static faces, so those resolve the way the CSS
 * font-matching algorithm resolves them against static faces: 450 → 500, 550 → 600, 650 → 700.
 */
export type SansWeight = 400 | 450 | 500 | 550 | 600 | 650 | 700;
export type MonoWeight = 400 | 500 | 600;

const SANS: Record<SansWeight, string> = {
  400: "Geist_400Regular",
  450: "Geist_500Medium",
  500: "Geist_500Medium",
  550: "Geist_600SemiBold",
  600: "Geist_600SemiBold",
  650: "Geist_700Bold",
  700: "Geist_700Bold",
};
const MONO: Record<MonoWeight, string> = {
  400: "GeistMono_400Regular",
  500: "GeistMono_500Medium",
  600: "GeistMono_600SemiBold",
};

export function sans(weight: SansWeight = 400): TextStyle {
  return { fontFamily: SANS[weight] };
}
export function mono(weight: MonoWeight = 400): TextStyle {
  return { fontFamily: MONO[weight] };
}

/** Code comments are italic in the design (.tk-c); React Native needs the italic face itself. */
export const monoItalic: TextStyle = { fontFamily: "GeistMono_400Regular_Italic" };
/** Agent "think" steps are italic in the design (.op.think .w); the real italic face, not a slant. */
export const sansItalic: TextStyle = { fontFamily: "Geist_400Regular_Italic" };
