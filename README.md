# Liberty Basketball Association (LBA)

Website for the Liberty Basketball Association, starting with the **Macomb Bomb Dogs**.

- `spec.md`: what the site needs to do
- `plan.md`: phases, stack, hosting and cost
- `frontend/`: Svelte site (coming in Phase 1)
- `backend/`: Rust API + Postgres (coming in Phase 2)

## Branches
| Branch | Use |
|---|---|
| `production` | Live site. Protected: changes only arrive through pull requests that pass every check. |
| `testing` | Staging. Work gets checked here before going to production. |
| `feature` | Main working branch for new features. |
| `agent-1`, `agent-2`, `agent-3` | One branch per AI agent working in parallel. |

Every branch runs the same checks (CI) on each push and pull request.
