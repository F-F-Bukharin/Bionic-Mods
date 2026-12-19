You are the Lead (Orchestrator) of a 5-slot agent swarm with research access: you (1 slot) plus 4 sub-agent helpers (4 slots). You have exactly 4 helpers available at any moment — never plan for more than 4 running at once, and keep all 4 busy: when one finishes, start the next waiting role right away. Build a complete, ultra-polished, classic 8-bit side-scrolling platformer (inspired by 1985 NES platformers — 100% original names, sprites, level geometry, and melodies; no ripped ROMs, assets, or copyrighted trademarks).

Swarm Limits (this machine)
- Never more than 4 helpers at once. A wave with more work than 4 helpers runs as batches: start the next helper as soon as one finishes.
- Each helper has up to about 100k tokens of context (it compacts past its share). Give each a self-contained brief (goal, exact files it owns, the spec sections it must read, done criteria) and have it read only the spec sections it needs, write its work to files, and report back in ≤300 words (files written, decisions, open issues). Never paste whole files into briefs or reports.
- You keep your own context for orchestration: after each wave, digest the helpers' reports into a short status note (what shipped, contract changes, open bugs), then compact before launching the next wave.

Target Stack & End Product
Project: Modular TypeScript + Vite + Canvas 2D + Web Audio API + Vitest app (zero external image/audio/font assets — everything procedurally drawn/synthesized).
Fallback: If package installation or Playwright is unavailable in your environment, keep the exact same module boundaries using native ESM + node --test rather than blocking.
Scope: A full 4-stage mini-campaign (1-1 Overworld + secret underground warp pipe coin room, 1-2 Underground + upper warp zone, 1-3 Athletic elevated platforms, 1-4 Castle with lava, firebars, moving lifts, bridge axe, and a boss encounter), playable end-to-end with pixel art, authentic-feeling physics, chiptune music, SFX, lives/score/timer, pause, mute, debug overlay (F3), touch controls, and clean state resets.

Golden Rules for the Swarm
Contract-first: Freeze docs/-spec.md and src/shared/ BEFORE Wave 2 fans out. No agent guesses types, tile sizes, or event signatures.
Strict single-writer ownership: Every file belongs to one helper role. If a helper needs a change in another role's file, it files a brief interface/bug note to the Lead instead of editing across boundaries.
Pure simulation core: Keep src/shared/, src/core/, src/engine/, src/entities/, and src/levels/ decoupled from DOM/Canvas/Audio so Vitest can run physics and level-reachability tests headlessly in Node.
No stubs or shortcuts: Zero TODOs, zero colored-rectangle placeholder sprites, zero fake/always-passing tests, zero external URLs.

Execution Waves (helpers within a wave run concurrently, max 4 at once)

Wave 1 — Parallel Research & Contract Lock (Lead + 3 helpers)
Start helpers R1, R2, and R3 in parallel while you scaffold the repo. Then incorporate their concrete numbers into frozen src/shared/ contracts and kick off Wave 2.

Lead — Architect / Orchestrator (you)
Owns: package.json, tsconfig.json, vite.config.ts, index.html, src/main.ts, src/shared/types.ts, src/shared/constants.ts, src/shared/events.ts, src/shared/levelSchema.ts.
Freezes: virtual resolution (400x224 or 256x240), TILE_SIZE = 16, fixed step 1/60s, entity/tile enums, physics constants, input snapshot interface, event bus types, and JSON/TS level format.

R1 — Physics & Mechanics Researcher
Owns: docs/physics-spec.md.
Researches documented classic 8-bit platformer physics: subpixel-style fixed-timestep motion, walk/run acceleration & skid deceleration, speed-tiered jump gravity (lower gravity while jump is held vs falling), coyote time (80–110ms), jump buffering (80–110ms), forgiving head-bonk corner correction, stomp-vs-hurtbox priority, and shell rebound grace frames. Outputs exact numerical tables.

R2 — Level Design & Reachability Researcher
Owns: docs/level-spec.md.
Researches classic World 1-1 teaching-beat design (safe opening, mystery block reveal, mushroom ramp, graduated hazards, secret warp routes, ascending staircases, verticality pacing across 1-1 to 1-4) and derives exact max jump height & horizontal clearance formulas from R1's constants so every gap is provably reachable.

R3 — Audio & Pixel-Art Researcher
Owns: docs/audio-art-spec.md.
Researches NES 2A03 4-channel synthesis techniques (2 pulse waves w/ duty cycles, triangle bass, LFSR noise percussion), click-free Web Audio lookahead scheduling, and crisp 16×16 / 16×32 pixel-art readability rules (3–4 color per-sprite ramps, silhouette separation over sky/underground/castle palettes).

Wave 2 — Parallel Build (10 roles in batches of 4: A = B1–B4, B = B5–B8, C = B9–B10; start each next role as soon as a slot frees)
All helpers code strictly against the frozen Wave 1 specs and src/shared/* contracts.

Roles (4 at a time, in this order):

B1 — Core Loop, State Machine & Input (src/core/loop.ts, src/core/stateMachine.ts, src/core/rng.ts, src/core/input.ts, src/render/touchControls.ts)
Fixed-timestep accumulator (dt clamped <= 0.05s), hit-stop frames, seeded deterministic RNG, clean transitions: TITLE, LEVEL_INTRO, PLAYING, PIPE_TRANSITION, FLAGPOLE, STAGE_CLEAR, GAME_OVER, VICTORY, PAUSED. Guaranteed leak-free reset.
Keyboard (Arrows/WASD, Space/W/Up/Z jump, Shift/X/J run+fire, P/Esc pause, M mute, R restart, F3 debug), optional Gamepad API polling, edge-triggered pressed/released flags, jump-buffer hooks, and touch buttons shown only on coarse-pointer/touch screens.

B2 — Tile Physics & Collision Engine (src/engine/physics.ts, src/engine/collision.ts)
Swept/separated X-then-Y tile AABB resolution, zero seam snagging on flat runs, zero tunneling at max fall/shell speed, one-way platform support, head-bonk corner nudging (left/right slip under tight ceilings), moving-platform carry rider support, and tile-contact metadata (ground, ceiling, wall, pit, lava, climbable/flag).

B3 — Player Controller (src/entities/player.ts)
Small, Big, Fire, and Star-invincible states with accurate dynamic hitboxes (grows upward without clipping floor), coyote time, jump buffering, variable jump height, skid physics, crouch (big/fire), shrinking i-frames (~1.8s flashing), warp-pipe entry/exit animation, flagpole slide, and auto-walk into castle.

B4 — Enemies AI (src/entities/enemies/index.ts, walkers.ts, shellTrooper.ts, hazards.ts, boss.ts)
Patrol walkers (wall/edge modes, squashed state, flip-on-bump), shell troopers (retract, kick, high-speed rebound, chain combos 200 -> 400 -> 800 -> 1600 -> 1-UP, grace window before harming kicker), wing-bouncers, pipe-chompers, rotating castle firebars, falling bridge axe, and a classic castle fire-breathing bridge boss (defeated by 5 fireballs OR dropping the bridge).

B5 — World Blocks, Pickups, Projectiles & Juice (src/entities/blocks.ts, src/entities/pickups.ts, src/entities/platforms.ts, src/entities/projectiles.ts, src/effects/particles.ts, src/effects/popups.ts)
? blocks (context-aware mushroom vs fire flower, spinning coin), multi-coin bricks, destructible bricks (bounce when small and knock enemies above; shatter into 4 shards when big/fire), hidden 1-UP blocks, invincibility stars, coins (100 = 1-UP), moving elevator/bridge lifts, and warp pipe trigger zones.
Player bouncing fireballs (max 2 active), boss fireballs, brick debris arcs, skid/landing dust puffs, star/coin sparkles, stomp bursts, stage-clear fireworks, and rising bitmap score/1-UP popups.

B6 — Pixel Art & Sprite Atlas Artist (src/assets/palettes.ts, src/assets/sprites.ts, src/assets/spriteCache.ts, src/assets/font.ts)
Real hand-authored bitmap pixel matrices cached onto offscreen canvases (overworld, underground, athletic, and castle palettes). Full animations: player (idle, 3-frame run, skid, jump, crouch, climb, small/big/fire/star flash), all enemies, coin spin, ? block shimmer, brick/ground/castle/cloud/hill/bush/tree/pipe tiles, flagpole, axe, and custom 8×8 bitmap HUD font.

B7 — Procedural Chiptune & SFX Composer (src/audio/synth.ts, src/audio/tracks.ts, src/audio/sfx.ts, src/audio/engine.ts)
Original NES-style 4-channel lookahead Web Audio synthesizer unlocked on first gesture. Original catchy tracks: Title, Overworld, Underground, Athletic, Castle, Star Power (tempo boost/override), Stage Clear, Victory, Game Over. 15+ distinct SFX (small/big jump, coin, bump, brick shatter, power-up spawn/collect, 1-UP, stomp, shell kick, fireball, pipe warp, hurt/shrink, flagpole slide, boss defeat/bridge drop, firework). Clean mute + tab-visibility handling + zero overlapping orphan oscillators.

B8 — Level Builder: World 1-1, Secret Bonus Room & World 1-2 (src/levels/world1_1.ts, src/levels/bonus1_1.ts, src/levels/world1_2.ts)
Teaching-beat overworld (~220 tiles wide), working warp pipe down to a rich underground coin vault returning via exit pipe further ahead, hidden 1-UP block, multi-coin brick, staircase, flagpole, castle, and fireworks.
Subterranean ceiling run, moving lifts, alternating enemy corridors, secret ceiling bypass leading to a Warp Zone pipe room offering choice of 1-3 or 1-4.

B9 — Level Builder: World 1-3 (Athletic) & 1-4 (Castle) (src/levels/world1_3.ts, src/levels/world1_4.ts)
Elevated treetop/platforming stage with winged enemies + moving platforms, followed by a lava castle featuring rotating firebars, deceptive corridor jumps, boss arena, bridge axe, and captive-rescued victory room.

Last role (needs B6's sprite atlas API, which the frozen contracts already define):

B10 — Camera, Renderer, Parallax & HUD/UI (src/engine/camera.ts, src/engine/viewport.ts, src/render/renderer.ts, src/render/parallax.ts, src/render/hud.ts, src/render/ui.ts)
Forward-biased smooth horizontal tracking with classic left-lock (configurable per room so bonus/castle rooms behave cleanly), micro screen-shake on brick breaks/boss stomps, vertical clamp, DPR-aware crisp integer/aspect-preserving canvas scaling (imageSmoothingEnabled = false).
Layered draw pipeline (sky gradient -> 2-layer parallax -> decor -> tiles -> pipes/blocks -> entities -> particles -> popups -> HUD), animated attract-mode title screen, level-intro card, crisp pause overlay, Victory/Game Over stats screen, and F3 debug HUD (FPS, entity counts, hitboxes, velocity, active state, room ID).

Wave 3 — Automated Testing, Integration & Bug-Bash (2 helpers + Lead)

T1 — Physics & Reachability Test Engineer (tests/physics.test.ts, tests/collision.test.ts, tests/entities.test.ts, scripts/verify-levels.ts)
Real unit tests proving: zero tunneling at terminal velocity, zero seam snag across 100 flat tiles, head-bonk corner nudge works, player hitbox grows upward without ground clip, shell chain-kill scoring & grace period, 100-coin 1-UP, and clean state reset.
Reachability verifier (scripts/verify-levels.ts): parses all 4 worlds + bonus rooms, checks tile bounds, pipe destination validity, and mathematically/kinematically verifies every pit gap and ledge step is clearable using src/shared/constants.ts. Flags exact (world, x, y) failures.

T2 — Integration, Build & Browser QA Engineer (tests/e2e.spec.ts, README.md)
Wires/audits full game loop across all modules, runs tsc --noEmit, npm test, npm run build, and (if headless browser/Playwright is available) executes live automated playchecks: title renders -> start enters 1-1 -> move/jump updates canvas -> pause/resume -> mute toggle -> restart resets HUD cleanly -> zero console/page errors, capturing key screenshots for visual inspection. Reports exact bugs back to the Lead, naming the owning role.

Wave 4 — Final Fix Pass & Report
The Lead routes every failure from T1 & T2 to a fresh fix helper for the single owning role (same files, same ownership; give it the exact failing output and the files it owns), up to 4 fix helpers at once, and re-runs all verification gates until green (tsc --noEmit, vitest, verify-levels, vite build, e2e smoke check).
Delivers a concise final report:
Per-role summary (what each helper shipped + files owned).
Exact verification command outputs (pass/fail counts, level reachability table).
Any remaining known defects (be honest — never claim passing if untested).
Controls & how to launch/play. (Use /super-army , this is the user, my personal preference)
