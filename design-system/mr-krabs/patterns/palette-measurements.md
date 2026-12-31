# Pattern: Palette measurements

Part of [MASTER.md](../MASTER.md), §2 and §8.1. "§" numbers are MASTER's, and `pages/` files override this one. Read it to change a colour of a member or a chart, and measure again.

## Member colours

Measured 2026-12-24 (WCAG 2.x contrast; OKLab ΔE ×100, as §8.1):

| Check | Light (`card` / `background`) | Dark (`card` / `background`) |
|---|---|---|
| `member-a` contrast | 5.15 / 5.15 | 3.62 / 4.07 |
| `member-b` contrast | 9.42 / 9.42 | 6.24 / 7.01 |
| ΔE `member-a` ↔ `member-b` | 22.2 | 19.3 |
| ΔE to nearest status or brand colour | 15.7 (`member-a`↔`brand`) | 16.7 (`member-b`↔`brand`) |
| ΔE to nearest scope, primary or chart colour | 8.5 (`member-b`↔`chart-2`) | 13.2 (`member-b`↔`scope-personal`) |

Every mark is ≥ 3:1 on `card`, `background` and `popover` (WCAG 1.4.11), also on `muted`
(lowest 3.20:1). On a hovered row (`accent`) dark `member-a` drops to 2.35:1, which is accepted
because its name is always beside it. Two-member colours are hard to keep clear of the twelve colours already taken;
the closeness to `chart-1`/`chart-2`, the scope colours and `primary` — kept at ΔE ≥ 8, a floor
the test enforces — is accepted because a
member dot always carries the name, a scope badge always carries its icon and label (§2), and no
M3 chart has a series per member. Colour-blind separation of `member-a` from `member-b` is not
relied on for the same reason.

**What guards it.** `apps/desktop/src/chart-palette.test.ts` ("member tokens", "member colours")
fails when either token is missing in a mode, is not `#rrggbb`, is below 3:1 on
`card`/`background`/`popover`, equals any status, brand, primary, scope or chart colour, is within
ΔE 15 of a status or brand colour or of the other member, within ΔE 8 of a scope, primary or
chart colour, below 3:1 on `muted`, is declared anywhere but the two `:root` rules, or is not mapped in `@theme`
(`bg-member-a`, `bg-member-b`). Re-measure this table when a value changes.

## Chart palette

Measured 2026-12-24 (WCAG 2.x contrast; OKLab ΔE ×100,
CVD simulated with Machado 2009):

| Check | Light (`card` / `background`) | Dark (`card` / `background`) |
|---|---|---|
| `chart-1` contrast | 4.10 / 4.10 | 6.16 / 6.92 |
| `chart-2` contrast | 7.91 / 7.91 | 3.30 / 3.71 |
| `chart-3` contrast | 3.12 / 3.12 | 7.03 / 7.90 |
| Flujo libre line (`foreground`) | 16.18 / 16.18 | 14.38 / 16.16 |
| Normal-vision ΔE, worst pair (all pairs) | 21.4 (1↔2) | 23.1 (2↔3) |
| Protan/deutan ΔE, worst pair (all pairs) | 8.4 (1↔3) | 8.7 (1↔3) |
| ΔE to nearest reserved color | 17.3 (`chart-1`↔`success`, `chart-3`↔`brand`) | 15.7 (`chart-3`↔`destructive`) |

**What guards it.** `apps/desktop/src/chart-palette.test.ts` fails when a chart token is
missing in either mode, is not `#rrggbb`, is below 3:1 on `card`/`background`/`popover`, equals
any status, brand, primary or scope color, is within OKLab ΔE 15 of a status or brand color or
of another series, or is not mapped in `@theme`. It reads `index.css` with a CSS parser and
also fails when the file's shape lets anything else supply these colors: not exactly one
top-level light `:root`, one unconditional `@media (prefers-color-scheme: dark)` holding only a
`:root` rule, and one top-level `@theme inline`; a chart or surface token (`--chart…`, `--card`,
`--background`, `--popover`, any case) declared anywhere else; a `--color-chart…` or surface
`--color-*` declared outside `@theme` or mapped to anything but its `var(--…)`; an extra chart
token; an escaped custom-property name. It guards the tokens, not which utility a component
paints with: that `body` and `Card` use `bg-background` and `bg-card` is the component's job
(§7). The colorblind (protan/deutan) figures above
were measured once with a script (Machado 2009 matrices, severity 1); re-measure and update this table when a
value changes.

## Decisions

The decision behind each rule above, by section. Rules with no row came with M1.

| Section | Rule | Decision |
|---|---|---|
| Member colours | Every mark is ≥ 3:1 on `card`, `background`… | Design/DEC-1001, M3/DEC-219 |
