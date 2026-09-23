// The iOS Live Activity for ci #319: the design's island (mobile.css .island) on the real
// Lock Screen and Dynamic Island. Runs in the widget extension's isolated runtime, so every
// constant lives inside the function and all data arrives through props.
import { Capsule, HStack, Image, ProgressView, Spacer, Text, VStack, ZStack } from "@expo/ui/swift-ui";
import { backgroundOverlay, clipShape, font, foregroundStyle, frame, lineLimit, monospacedDigit, padding, progressViewStyle, tint } from "@expo/ui/swift-ui/modifiers";
import { createLiveActivity, type LiveActivityEnvironment } from "expo-widgets";
import type { RunActivity } from "./types";

const CiRunActivity = (props: RunActivity, environment: LiveActivityEnvironment) => {
  "widget";
  // .island colours: ring and passed jobs oklch(0.78 0.15 158), the % oklch(0.8 0.13 158)
  const GREEN = environment.isLuminanceReduced ? "#f2f2f2" : "#50d492";
  const PCT = "#6cd79d";
  const INK = "#f2f2f2";
  const DIM = "#999999";
  const TRACK = "#2e2e2e";
  const DURATION = 84000;
  const start = new Date(props.startedAt);
  const end = new Date(props.startedAt + DURATION);
  // a ring that fills on its own between updates (the design's .ring)
  const ring = (size: number) =>
    props.done ? (
      <Image systemName="checkmark.circle.fill" color={GREEN} modifiers={[frame({ width: size, height: size })]} />
    ) : (
      <ProgressView timerInterval={{ lower: start, upper: end }} countsDown={false} modifiers={[progressViewStyle("circular"), tint(GREEN), frame({ width: size, height: size })]}>
        <Text> </Text>
      </ProgressView>
    );
  const jobs = (
    <HStack spacing={4}>
      {props.jobs.map((j, i) => (
        <Capsule key={i} modifiers={[foregroundStyle(j === 2 ? GREEN : j === 1 ? "#3f8f67" : TRACK), frame({ height: 6, maxWidth: 9999 })]} />
      ))}
    </HStack>
  );
  const top = (
    <HStack spacing={10}>
      <ZStack modifiers={[frame({ width: 30, height: 30 }), backgroundOverlay({ color: "#262626" }), clipShape("roundedRectangle", 9)]}>
        <Image systemName="point.3.connected.trianglepath.dotted" color={GREEN} modifiers={[font({ size: 15, weight: "semibold" })]} />
      </ZStack>
      <VStack alignment="leading" spacing={1}>
        <Text modifiers={[font({ size: 15, weight: "semibold" }), foregroundStyle(INK), lineLimit(1)]}>{props.headline}</Text>
        <Text modifiers={[font({ size: 12.5 }), foregroundStyle(DIM), lineLimit(1)]}>{`${props.where} · “${props.commit}”`}</Text>
      </VStack>
      <Spacer />
      <Text modifiers={[font({ size: 22, weight: "semibold", design: "monospaced" }), monospacedDigit(), foregroundStyle(INK)]}>{`${props.pct}%`}</Text>
    </HStack>
  );
  const foot = (
    <HStack>
      <Text modifiers={[font({ size: 12.5 }), foregroundStyle(DIM), lineLimit(1)]}>{props.label}</Text>
      <Spacer />
      <Text modifiers={[font({ size: 12.5, weight: "semibold" }), foregroundStyle(INK)]}>Open run</Text>
    </HStack>
  );

  return {
    // the Lock Screen: the expanded island as a card
    banner: (
      <VStack spacing={12} modifiers={[padding({ top: 16, bottom: 14, horizontal: 18 }), backgroundOverlay({ color: "#020202" })]}>
        {top}
        {jobs}
        {foot}
      </VStack>
    ),
    // .compact: ring + "ci #319" on the left, the % (or "passed") on the right
    compactLeading: (
      <HStack spacing={6}>
        {ring(18)}
        <Text modifiers={[font({ size: 12.5, weight: "semibold" }), foregroundStyle(INK)]}>ci #319</Text>
      </HStack>
    ),
    compactTrailing: <Text modifiers={[font({ size: 12, weight: "semibold", design: "monospaced" }), monospacedDigit(), foregroundStyle(PCT)]}>{props.chip}</Text>,
    minimal: ring(18),
    // .expanded: mark, headline and % on top, the jobs row, then the label and "Open run"
    expandedLeading: (
      <ZStack modifiers={[frame({ width: 30, height: 30 }), backgroundOverlay({ color: "#262626" }), clipShape("roundedRectangle", 9), padding({ leading: 6, top: 6 })]}>
        <Image systemName="point.3.connected.trianglepath.dotted" color={GREEN} modifiers={[font({ size: 15, weight: "semibold" })]} />
      </ZStack>
    ),
    expandedCenter: (
      <VStack alignment="leading" spacing={1}>
        <Text modifiers={[font({ size: 15, weight: "semibold" }), foregroundStyle(INK), lineLimit(1)]}>{props.headline}</Text>
        <Text modifiers={[font({ size: 12.5 }), foregroundStyle(DIM), lineLimit(1)]}>{props.where}</Text>
      </VStack>
    ),
    expandedTrailing: <Text modifiers={[font({ size: 22, weight: "semibold", design: "monospaced" }), monospacedDigit(), foregroundStyle(INK), padding({ trailing: 6, top: 4 })]}>{`${props.pct}%`}</Text>,
    expandedBottom: (
      <VStack spacing={10} modifiers={[padding({ horizontal: 8, bottom: 6 })]}>
        {jobs}
        {foot}
      </VStack>
    ),
  };
};

export default createLiveActivity("CiRunActivity", CiRunActivity);
