# Rust-HUB

Our own TV shell for the living-room Raspberry Pi 3: a fast, modern, controller-first home screen
that replaces Kodi for daily use. Watch (Stremio add-on ecosystem, YouTube, anything sent from the
phone), play (Moonlight), mirror (AirPlay).

Status: **in daily use** on the living-room Pi since 2026-11-27 (started 2026-11-26).
The Pi's base system (services, scripts, setup log) lives in the companion `raspi-hub` project.

## Docs (read in order)

| File | What's in it |
|---|---|
| [docs/01-overview.md](docs/01-overview.md) | Vision, goals, principles, scope and non-goals |
| [docs/02-current-state.md](docs/02-current-state.md) | What exists today (Pi, server, Kodi setup) and what Rust-HUB reuses |
| [docs/03-architecture.md](docs/03-architecture.md) | Components, process model, data flow, APIs, tech stack |
| [docs/04-features.md](docs/04-features.md) | Full feature catalog with priorities |
| [docs/05-phases.md](docs/05-phases.md) | Phases / milestones with deliverables and TV test checklists |
| [docs/06-design.md](docs/06-design.md) | UI/UX: look, layout, controller mapping, motion, languages |
| [docs/07-decisions.md](docs/07-decisions.md) | Decision log (what we chose and why) |
| [docs/08-risks.md](docs/08-risks.md) | Risks and how we test / mitigate each |
| [docs/09-open-questions.md](docs/09-open-questions.md) | Things still to decide |
| [docs/10-dev-workflow.md](docs/10-dev-workflow.md) | Build, deploy, test, conventions |

## Keeping the docs alive

- A decision made in chat goes into `07-decisions.md` (and the question leaves `09-open-questions.md`).
- Finishing a phase updates `05-phases.md` (status + date) and `02-current-state.md`.
- Day-to-day changes on the Pi/server are logged in raspi-hub's `SETUP_LOG.md`.
