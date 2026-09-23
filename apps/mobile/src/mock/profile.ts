// TEMPORARY: profiles, copied from design-source/mobile/profile.html.
// Replaced by the lorx-server API (HAL-1455); delete this file with the swap.
import type { IconId } from "@/ui/Icon";
import type { Person } from "@/ui/people";

export type Profile = { name: string; img: Person; bio: string; where: string; site: string; fol: number; fng: number; stats: [number, string][]; seed: number; status: [IconId, string]; pins: [string, string, string, number, number][] };

export const USERS: Record<string, Profile> = {
  hallelx2: { name: "Halleluyah Oludele", img: "men-32", bio: "Building Lorx. Rust, runners and review engines.", where: "Lagos", site: "lorx.dev", fol: 212, fng: 48, stats: [[38, "change requests merged"], [71, "reviews given"], [54, "issues closed"]], seed: 7, status: ["d-cycle", "Cycle 14"],
    pins: [["lorx/lorx", "The forge: server, planner, runners and the review engine", "Rust", 1240, 86], ["lorx/bit", "The bit command line. Stacks, signed pushes, fast clone.", "Rust", 612, 31], ["hallelx2/dotfiles", "Shell, editor and bit config", "Shell", 24, 3]] },
  anna: { name: "Anna Okafor", img: "women-68", bio: "Maintainer. Planner, scheduler and anything with a graph in it.", where: "Berlin", site: "anna.dev", fol: 530, fng: 61, stats: [[64, "change requests merged"], [140, "reviews given"], [22, "issues closed"]], seed: 3, status: ["i-review", "Reviewing"],
    pins: [["lorx/lorx", "The forge: server, planner, runners and the review engine", "Rust", 1240, 86], ["anna/dagviz", "Draw job graphs in the terminal", "Rust", 188, 9]] },
  abrar: { name: "Abrar Hossain", img: "men-75", bio: "Runners, images and the warm pool.", where: "Dhaka", site: "abrar.io", fol: 190, fng: 77, stats: [[29, "change requests merged"], [48, "reviews given"], [61, "issues closed"]], seed: 11, status: ["i-runner", "On call"],
    pins: [["lorx/runner-images", "Warm pool images for Linux and macOS", "Nix", 95, 12]] },
};

/** The design's deterministic contribution graph: 26 weeks, weekdays heavier, recent weeks busier. */
export function contributions(seed: number) {
  let s = seed,
    total = 0;
  const rnd = () => (s = (s * 9301 + 49297) % 233280) / 233280;
  const cells = Array.from({ length: 26 * 7 }, (_, k) => {
    const wd = k % 7,
      w = Math.floor(k / 7);
    const r = rnd() * (wd === 0 || wd === 6 ? 0.55 : 1.15) * (w > 18 ? 1.25 : 1);
    const l = r < 0.3 ? 0 : r < 0.55 ? 1 : r < 0.8 ? 2 : r < 1 ? 3 : 4;
    total += [0, 2, 5, 9, 14][l];
    return l;
  });
  return { cells, total };
}
