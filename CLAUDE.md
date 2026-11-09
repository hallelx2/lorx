# Lorx

Git-compatible code forge. Design record: `docs/ARCHITECTURE.md`.

## Linear

- Initiative: Lorx (I-17) https://linear.app/hallelx2/initiative/lorx-aaaba72415c6
- Team: Hallelx2
- Projects (all in this repo):
  - Lorx Server (P-HAL-89): `crates/lorx-server`, `crates/lorx-core`
  - Lorx CLI (P-HAL-90): `crates/bit`
  - Lorx Web (P-HAL-91): `apps/site` (Next.js: marketing site and the app)
  - Lorx Actions (P-HAL-92): `crates/lorx-actions`, `crates/lorx-runner`
  - Lorx Review (P-HAL-93): `crates/lorx-review`
  - Lorx Projects (P-HAL-94)
  - Lorx Integrations (P-HAL-95)

## Build order

First priority (owner, 2026-11-09): run code at the speed agents write it. The agent loop and the compute track (Lorx Actions, Steps 5e and 5d) come before agents as members, prompt requests and Projects. Design: `docs/ARCHITECTURE.md`, "Speed first".

1. Git hosting, `bit` combined commands, dashboard
2. Actions engine and review engine
3. Actions and reviews as checks on pushes and change requests
4. Lorx Projects
5. Deploy integrations (Vercel, Railway, ...)
