import Link from "next/link";
import { route } from "../routes";
import { Icon } from "./Icon";

const SETS: ([string] | [string, string, string, string])[] = [
  ["Repository"],
  ["general", "General", "settings-general.html", "d-gear"],
  ["access", "Access", "settings-access.html", "i-users"],
  ["rules", "Branch and review rules", "settings-rules.html", "d-shield"],
  ["CI and automation"],
  ["secrets", "Secrets and variables", "settings-secrets.html", "d-key"],
  ["workflows", "Workflows", "workflows.html", "d-template"],
  ["runners", "Runners", "settings-runners.html", "i-runner"],
  ["hooks", "Webhooks", "settings-webhooks.html", "d-webhook"],
  ["Agents"],
  ["agents", "Agent access", "settings-access.html#agents", "d-bot"],
  ["sessions", "Agent sessions", "agents.html", "d-agent"],
];

/** Ported from the settings nav template in design-source/site/js/app.js. */
export function SettingsNav({ active }: { active: string }) {
  return (
    <nav className="snav sticky" aria-label="Settings">
      {SETS.map((s) =>
        s.length === 1 ? (
          <div className="grp" key={s[0]}>
            {s[0]}
          </div>
        ) : (
          <Link key={s[0]} href={route(s[2])} aria-current={active === s[0] ? "page" : undefined}>
            <Icon id={s[3]} />
            {s[1]}
          </Link>
        ),
      )}
    </nav>
  );
}
