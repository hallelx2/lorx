import { Platform, requireOptionalNativeModule } from "expo-modules-core";

export type LiveState = {
  key: string;
  title: string;
  text: string;
  sub?: string;
  chip?: string;
  progress: number;
  segments: number;
  done: boolean;
  startedAt?: number;
  url?: string;
  action?: string;
  accent?: string;
  timeoutMs?: number;
};
export type PermissionResponse = { status: "granted" | "denied" | "undetermined"; granted: boolean; canAskAgain: boolean };

type Native = {
  isSupported(): boolean;
  getPermissionAsync(): Promise<PermissionResponse>;
  requestPermissionAsync(): Promise<PermissionResponse>;
  canPostPromoted(): boolean;
  show(state: LiveState): boolean;
  dismiss(key: string): void;
};

/** The Android Live Update module; null on iOS and web, and in a build made before it was added. */
export const LorxLive: Native | null = Platform.OS === "android" ? requireOptionalNativeModule<Native>("LorxLive") : null;
