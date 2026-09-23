import { useLocalSearchParams } from "expo-router";
import { ProfileScreen } from "@/screens/Profile";

/** Someone else's profile, pushed on the stack (profile.html?u=anna in the design). */
export default function User() {
  const { u } = useLocalSearchParams<{ u?: string }>();
  return <ProfileScreen id={u ?? "hallelx2"} other />;
}
