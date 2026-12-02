// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// A New Game's level, from the kept import's title menu: the loading screen,
// the start view, its objects, lights and intro, the placed effect, the
// collision world's rays, the zones' idle effects, frame and GPU times at a
// few video modes (`level_stats`), transcoding costs where textures are
// transcoded; a talk with the trader started and ended; the trader's locked
// door stopping the player, its hint shown; the console's save written to
// the saved-games folder with its HUD message; the Rookie Village campfire;
// the binoculars put away in the trader's box and taken out again outside it.

import { assert, assertEqual, skip } from "./harness.js";
import {
  ORIGINAL,
  byCaption,
  client,
  captionMs,
  coarse,
  doorSound,
  glCalls,
  gpu,
  heapMaps,
  levelFrames,
  heapRecord,
  jsMemory,
  keptSetup,
  keptTeardown,
  key,
  loadMs,
  mib,
  needsGame,
  noteHeap,
  againstOriginal,
  hNow,
  rNow,
  pointAt,
  pointer,
  sleep,
  state,
  until,
} from "./game.js";

export const tests = {
  ...keptSetup(),

  "a difficulty starts a new game: the level's start view is drawn": async () => {
    needsGame();
    await pointAt(0);
    key("Enter");
    await until((s) => s.menu.list === "menu_new_game", "the difficulty page");
    await noteHeap("before the New Game");
    const menuH = await hNow();
    await volya.call("heap_log", { on: true });
    await heapRecord(true);
    key("Enter");
    // The loading screen (docs/behavior/loading-screen.md): a caption per
    // stage over the background and the progress strip. Whichever loading
    // image is current when the scene is read (a stage's, or after the last
    // stage the overlay's over the level's first 30 frames) is checked.
    const loading = await until((s) => s.phase === "loading" && s.loading, "the loading screen", 10000);
    assertEqual(loading.loading.expected, 14, "expected captions");
    let frame;
    for (const deadline = performance.now() + 10000; performance.now() < deadline; await sleep(30)) {
      frame = await volya.call("menu_scene", { width: 1024, height: 768 });
      if (frame.sprites.some((s) => s.layer.startsWith("loading"))) break;
    }
    assertEqual(frame.sprites.filter((s) => s.layer === "loading strip").length, 40, "strip cells");
    assert(frame.sprites.some((s) => s.layer === "loading background"), "background");
    assert(frame.sprites.some((s) => s.layer === "loading caption"), "caption");
    // After the last stage the image covers the level's first 30 frames;
    // the intro starts under the last two (loading-screen.md section 7).
    // Transcoding the level's textures (WebGL 2 without BC, #113) takes
    // longer, on every load.
    const s = await until((s) => s.phase === "level" && s.overlay_frames === 0, "the level", loadMs());
    const log = await volya.call("heap_log", { on: false });
    const stages = byCaption(log);
    const record = await heapRecord(false);
    assertEqual([s.level.name, s.level.draws], ["l01_escape", 7782], "level");
    // The level's objects (docs/behavior/offline-simulation.md 9.1,
    // docs/behavior/object-visual-and-transform.md 5.1); esc_shustryi's job
    // brings him online with the four items he holds (smart-terrains.md
    // 10.3).
    assertEqual([s.level.objects.online, s.level.objects.with_model], [676, 357], "objects");
    // Its lamps on, with their seven records; chunk 6's 40 records and the
    // sun's two besides; 22 glows of its own and the lamps' 5
    // (hanging-lamps.md 9.3, dynamic-lights.md 3.3, glows.md 7); the
    // player's torch's two records and glow, off (torch.md 12); the record
    // of the one artefact online, esc_af_medusa (artefact-idle-effects.md).
    const lights = s.level.lights;
    assertEqual([lights.lamps, lights.lamps_on, lights.records, lights.glows], [5, 5, 52, 28], "lights");
    assert(s.level.torch?.attached && !s.level.torch.on, "the torch attached and off");
    assertEqual([s.intro?.items, s.intro?.kind], [1, "video"], "the intro plays");
    // The intro's 120 MB video streams from the file (#53): playing it
    // keeps the wasm heap near its size before.
    const before = await volya.call("level_stats");
    await until((s) => s.intro?.elapsed_ms > 1500, "the intro to play a while", 10000);
    const playing = await volya.call("level_stats");
    const grown = (playing.wasm_heap_bytes - before.wasm_heap_bytes) / 2 ** 20;
    assert(grown < 40, `wasm heap grew ${grown.toFixed(0)} MiB during the intro`);
    // The whole level's heap, with the level's geometry streamed from its
    // file to the GPU (#79): under its cap.
    // A key bound to quit skips it (startup.md section 6.5), before the
    // heap is judged, so a failure leaves the game where later tests expect.
    key("Escape");
    const shown = await until((s) => s.phase === "level" && !s.intro, "the intro skipped");
    assertEqual(shown.phase, "level", "still in the level");
    const original = await againstOriginal();
    let note = `${original}; h in the title menu before ${menuH} K, the original's ${ORIGINAL.titleMenuH} K; ${heapMaps.join("; ")}; wasm heap by caption (MiB, heap/live): ${stages}; ${record}; "${loading.loading.caption}" seen; first caption to first level frame in ${s.load_ms.toFixed(0)} ms; time by caption (ms): ${captionMs(log)}; ${levelFrames(log)}; intro skipped, wasm heap ${mib(before.wasm_heap_bytes)} before it, ${mib(playing.wasm_heap_bytes)} while it played, the audio worker's ${mib(playing.audio_heap_bytes)}; at the start ${lights.passes} light passes, ${lights.sprites} glows drawn`;
    if (gpu.state === "ready") {
      const { rgba } = await volya.call("debug_capture", { width: 256, height: 192 });
      const colours = new Set();
      for (let i = 0; i < rgba.length; i += 4) colours.add((rgba[i] << 16) | (rgba[i + 1] << 8) | rgba[i + 2]);
      assert(colours.size > 200, `${colours.size} colours`);
      note += `, ${colours.size} colours`;
    }
    const stats = await volya.call("level_stats");
    if (gpu.textures === "etc2") assertEqual(stats.textures.textures > 300, true, `textures prepared: ${JSON.stringify(stats.textures)}`);
    return `textures ${gpu.textures}; ${note}; ${await jsMemory(stats)}; ${JSON.stringify(stats)}`;
  },

  "the level's placed effect runs on the world clock; its update cost in wasm": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.intro, "the level");
    // docs/behavior/level-placed-effects.md 8: l01_escape places tests\muhi.
    let fx = await volya.call("particles_state");
    assertEqual(fx.records.map((r) => [r.name, r.group, r.playing]), [["tests\\muhi", false, true]], "records");
    const clock = fx.clock;
    await sleep(500);
    fx = await volya.call("particles_state");
    assert(fx.clock > clock, "the world clock runs in the level");
    assert(fx.particles > 0 && fx.particles <= 7, `${fx.particles} particles`);
    const bench = await volya.call("debug_particles_bench", { frames: 20000 });
    return `${fx.particles} particles, period ${fx.records[0].period} ms; a frame's update in wasm: mean ${bench.mean_us.toFixed(2)} µs over ${bench.frames} frames, the slowest under ${bench.max_us.toFixed(0)} µs (the timer's resolution)`;
  },

  "standing still at the start, in the trader's box, the binoculars are put away: no active slot, no first-person model": async () => {
    needsGame();
    // hud-first-person-model.md 7.2: the start lies in trader_zone, whose
    // sr_no_weapon makes the player's binder call hide_weapon() within its
    // first updates; the binoculars are put away and the active slot
    // becomes none (active-slot.md 6), so nothing is drawn in the hands.
    let s = await until((s) => s.phase === "level" && !s.intro && s.level.character, "the level");
    for (const deadline = performance.now() + 10000; s.level.character.active_slot !== null && performance.now() < deadline; await sleep(250)) {
      s = await state();
    }
    // TODO(#1120, #1077): the player's binder is a fake without its update,
    // and the space restrictors' binders do not run, so trader_zone's
    // sr_no_weapon never calls hide_weapon().
    if (s.level.character.active_slot === 4) skip(`TODO(#1120, #1077): the binoculars stay in the hands (${s.level.first_person_model} drawn)`);
    assertEqual([s.level.character.active_slot, s.level.first_person_model], [null, null], "the active slot and the model drawn");
    const p = s.level.player.position;
    const inside = p[0] > -258.62 && p[0] < -243.76 && p[2] > -136.75 && p[2] < -132.15;
    assert(inside, `the player in trader_zone's box: ${JSON.stringify(p)}`);
    return `at ${p.map((v) => v.toFixed(2)).join(", ")}: no active slot, no first-person model`;
  },

  "the collision world's rays at the player's start; their cost in wasm": async () => {
    needsGame();
    const b = await volya.call("debug_rays_bench", { count: 2000 });
    assert(b.short.nearest_hits > 0 && b.long.any_hits > 0, JSON.stringify(b));
    const f = (r) => `ray_nearest ${r.nearest_us.toFixed(2)} µs (${r.nearest_hits} hit), ray_any ${r.any_us.toFixed(2)} µs (${r.any_hits} hit)`;
    return `${b.rays} rays each: short (1 mm – 0.5 m) ${f(b.short)}; long (5 – 100 m) ${f(b.long)}; collision world ${(b.index_bytes / 1e6).toFixed(1)} MB`;
  },

  "the zones' idle effects play, the campfires among them": async () => {
    needsGame();
    // docs/behavior/zone-idle-effects.md 8: 178 zone records online, 160
    // with an idle effect; only the galantines switch off.
    const { zones } = await volya.call("zones_state");
    assertEqual(zones.length, 178, "zones");
    const withEffect = zones.filter((z) => z.effect);
    assertEqual(withEffect.length, 160, "zones with an idle effect");
    const off = withEffect.filter((z) => !z.playing);
    assert(off.every((z) => z.section === "zone_witches_galantine" && z.state === "disabled"), `off: ${JSON.stringify(off)}`);
    const fires = zones.filter((z) => z.effect === "explosions\\campfire_05");
    assertEqual(fires.map((z) => z.playing && z.sound_on), Array(11).fill(true), "campfires");
    const stats = await volya.call("level_stats");
    return `${withEffect.length - off.length} idle effects playing, ${off.length} galantines off; frame CPU ${stats.frame_cpu_ms.toFixed(2)} ms average, ${stats.frame_cpu_max_ms.toFixed(2)} ms worst; wasm heap ${mib(stats.wasm_heap_bytes)}`;
  },

  "the level's frame and GPU times at a few video modes": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.intro, "the level");
    // #355: the phone's own size (landscape), the original's default target
    // (1024×768 with r__supersample 2: √2 per axis, made even), common
    // sizes. The diagnostic log is on, so the GPU's done times are kept.
    const sizes = [[2868, 1320], [1448, 1086], [1280, 720], [1024, 768]];
    const before = await volya.call("level_stats");
    const rows = [];
    try {
      for (const [width, height] of sizes) {
        await volya.call("debug_video_mode", { width, height });
        // A second to settle, then the latest 60 frames' averages.
        await sleep(1000 + 60 * 34);
        const s = await volya.call("level_stats");
        const ms = (v) => (v == null ? "–" : v.toFixed(1));
        // The video mode's targets (`gpu_owners`).
        const t = s.gpu_owners?.targets;
        const targets = t ? `, targets ${t.textures} textures ${mib(t.texture_bytes)}` : "";
        rows.push(`${width}×${height}: interval ${ms(s.frame_interval_ms)}, CPU ${ms(s.frame_cpu_ms)}, done ${ms(s.gpu_done_ms)}${targets}`);
        assert(s.gpu_done_ms > 0, `no GPU done time at ${width}×${height}`);
      }
      rows.push(`1024×768: ${await glCalls()}`);
      // At 1024×768: r__supersample 1 instead of 2, and the grass left
      // undrawn (#415).
      for (const [what, change] of [["r__supersample 1", { supersample: 1 }], ["no grass", { supersample: 2, details: false }]]) {
        await volya.call("debug_render", change);
        await sleep(1000 + 60 * 34);
        const s = await volya.call("level_stats");
        const ms = (v) => (v == null ? "–" : v.toFixed(1));
        rows.push(`1024×768, ${what}: interval ${ms(s.frame_interval_ms)}, CPU ${ms(s.frame_cpu_ms)}, done ${ms(s.gpu_done_ms)}`);
      }
    } finally {
      await volya.call("debug_render", { supersample: 2, details: true });
      await volya.call("debug_video_mode", { width: 1024, height: 768 });
    }
    // #387: what a frame asks of the GPU, in all and by part.
    const c = before.frame_commands;
    const parts = Object.entries(c?.parts ?? {})
      .filter(([, p]) => p.draws > 0)
      .map(([name, p]) => `${name} ${p.draws}`)
      .join(", ");
    const commands = c ? `; ${c.total.draws} draws (${parts}), ${c.total.pipelines} pipelines, ${c.total.bind_groups} bind groups, ${c.total.buffers} buffers set` : "";
    return `ms per frame: ${rows.join("; ")} (before: done ${before.gpu_done_ms?.toFixed(1)})${commands}; ${await rNow()}`;
  },

  "the diagnostic log's cost per frame: off and on in turn, its GPU fence and its writes": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.intro, "the level");
    // #669: the latest 60 frames' averages after a second to settle, with
    // the log off and on in turn (each turn off deletes it; back on, a new
    // one starts).
    const rounds = 4;
    const sums = { off: { cpu: 0, interval: 0 }, on: { cpu: 0, interval: 0 } };
    try {
      for (let i = 0; i < rounds; i++) {
        for (const on of [false, true]) {
          await volya.diagnostics.setEnabled(on, volya.call);
          await sleep(1000 + 60 * 34);
          const s = await volya.call("level_stats");
          const side = sums[on ? "on" : "off"];
          side.cpu += s.frame_cpu_ms / rounds;
          side.interval += s.frame_interval_ms / rounds;
        }
      }
    } finally {
      await volya.diagnostics.setEnabled(true, volya.call);
    }
    // The last turn on: its per-second counters, the fence's poll and the
    // write to OPFS among them.
    const { text } = await volya.call("diagnostic_log");
    const events = JSON.parse(text).traceEvents;
    const pid = events.findLast((e) => e.name === "session").pid;
    const mean = (key) => {
      const values = events.filter((e) => e.pid === pid && e.ph === "C" && key in e.args).map((e) => e.args[key]);
      return values.length ? (values.reduce((a, b) => a + b, 0) / values.length).toFixed(3) : "none";
    };
    const ms = (v) => v.toFixed(2);
    const { off, on } = sums;
    return (
      `ms per frame, off: CPU ${ms(off.cpu)}, interval ${ms(off.interval)}; on: CPU ${ms(on.cpu)}, interval ${ms(on.interval)} ` +
      `(CPU +${ms(on.cpu - off.cpu)}); on, per second: render.poll mean ${mean("render.poll mean")} ms, ` +
      `gpu.done_ms mean ${mean("gpu.done_ms mean")}, diagnostics.write_ms mean ${mean("diagnostics.write_ms mean")} max ${mean("diagnostics.write_ms max")}`
    );
  },

  "transcoding to ETC2 costs: the level's textures and a few large ones": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.intro, "the level");
    // Only where the level's textures are transcoded: elsewhere (Chrome
    // uploads BC) the op would block the page for half a minute
    // in the middle of the level's tests.
    if (gpu?.textures !== "etc2") skip(`textures ${gpu?.textures ?? "none"}: nothing is transcoded`);
    const large = [
      "gamedata\\textures\\detail\\detail_grnd_grass.dds",
      "gamedata\\levels\\l01_escape\\terrain\\terrain_escape.dds",
      "gamedata\\levels\\l01_escape\\lmap#1_1.dds",
      "gamedata\\textures\\sky\\sky_2_cube.dds",
      "gamedata\\textures\\crete\\crete_walls16.dds",
    ];
    const each = await volya.call("debug_transcode", { paths: large });
    const level = await volya.call("debug_transcode", {});
    assert(level.textures > 300, `${level.textures} textures`);
    const per = each.per.map((p) => `${p.path.split("\\").pop()} ${p.size.join("×")} ${p.format} ${p.ms.toFixed(0)} ms (${p.ms_per_mpx.toFixed(0)} ms/Mpx)`);
    return `level: ${level.textures} textures, ${level.mpx.toFixed(1)} Mpx in ${(level.ms / 1000).toFixed(1)} s (${level.ms_per_mpx.toFixed(0)} ms/Mpx), wasm heap ${mib(level.heap_before)} → at most ${mib(level.heap_max)}; ${per.join("; ")}`;
  },

  "the trader's door: turned to it from the start, running forward stops at it and the HUD shows the door-locked hint; Use plays the servomotor at it and leaves it locked": async () => {
    needsGame();
    let s = await until((s) => s.phase === "level" && !s.intro && !s.menu, "the level's controls");
    // The locked door (its scheme `ph_door@locked` holds its hinge with
    // the motor 10000 / 1, script API Y 11), 1.7 m from the start,
    // is behind the start view: turned half round with the right arrow (π
    // rad/s), the run meets it within a metre and a half.
    const door = s.level.doors.find((d) => d.name === "trader_door");
    assertEqual([door?.motor, door?.tip], [[10000, 1], "tip_door_locked"], "the door's scheme");
    const down = (code) => document.body.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));
    const up = (code) => document.body.dispatchEvent(new KeyboardEvent("keyup", { code, bubbles: true, cancelable: true }));
    const yaw = s.level.yaw;
    down("ArrowRight");
    await until((s) => s.level.yaw > yaw + Math.PI - 0.08, "the right arrow to turn round", 3000);
    up("ArrowRight");
    const start = (await until((s) => !s.level.player.moving, "the turn to end")).level.player.position;
    const flat = (a, b) => Math.hypot(a[0] - b[0], a[2] - b[2]);
    down("KeyW");
    let p;
    try {
      await until((s) => s.level.player.moving, "W to run");
      // Run until a second's run moves the player less than 5 cm.
      let last = start;
      for (let i = 0; i < 8; i++) {
        await sleep(1000);
        p = (await state()).level.player.position;
        if (flat(p, last) < 0.05) break;
        last = p;
      }
      s = await state();
    } finally {
      up("KeyW");
    }
    const ran = flat(p, start);
    assert(ran > 0.5 && ran < 1.5, `stopped ${ran.toFixed(2)} m from where the run started (the door's face is about 1.1 m away)`);
    assertEqual(s.level.player.hint, "tip_door_locked", "the player's hint");
    // The HUD's hint line draws it (hud-pickup-hint.md 2, 4.2).
    assertEqual(s.hint_line, "Дверь заперта", "the hint line");
    const frame = await volya.call("menu_scene", { width: 1024, height: 768 });
    const glyphs = frame.sprites.filter((g) => g.layer === "hud quick info");
    assert(glyphs.length >= 10, `${glyphs.length} glyphs of the hint`);
    // Use (F, its default key) plays device\door_servomotor at the door
    // (use-action.md 11.1), leaves it locked, and the run still stops at it.
    await doorSound(false);
    key("KeyF");
    const servo = await doorSound();
    s = await state();
    const after = s.level.doors.find((d) => d.name === "trader_door");
    assertEqual([after.motor, after.tip, s.level.player.hint], [[10000, 1], "tip_door_locked", "tip_door_locked"], "the door after Use");
    const near = flat(servo.position, s.level.player.position);
    assert(!servo.two_d && !servo.looped && near < 3, `the sound 3D at the door: ${JSON.stringify(servo)}, ${near.toFixed(2)} m from the player`);
    down("KeyW");
    try {
      await sleep(1000);
      s = await state();
    } finally {
      up("KeyW");
    }
    const on = flat(s.level.player.position, start);
    assert(on < 1.5, `ran ${on.toFixed(2)} m on after Use: not through the door`);
    return `stopped ${ran.toFixed(2)} m on, the hint drawn in ${glyphs.length} glyphs; still locked after Use`;
  },

  "the trader: back from his door and facing him, Use starts a talk; the talk screen shows his name, takes the cursor and keeps the player still; his start dialog gives esc_trader_can_leave, which unlocks his door; Use and Escape end it, no menu opening": async () => {
    needsGame();
    let s = await until((s) => s.phase === "level" && !s.intro && !s.menu, "the level's controls");
    const doorTip = (s) => s.level.doors.find((d) => d.name === "trader_door")?.tip;
    assertEqual(doorTip(s), "tip_door_locked", "the door locked before the talk");
    // After the door's check, facing it: turned half round to the start
    // view, then forward to his desk, which stops the walk within 2 m of
    // him (docs/behavior/talk.md 2.2, use-action.md 6.2).
    const down = (code) => document.body.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));
    const up = (code) => document.body.dispatchEvent(new KeyboardEvent("keyup", { code, bubbles: true, cancelable: true }));
    const picked = (s) => s.level.talk.picked !== null;
    const searched = [];
    if (!picked(s)) {
      const yaw = s.level.yaw;
      down("ArrowLeft");
      try {
        await until((s) => s.level.yaw < yaw - Math.PI + 0.08, "the left arrow to turn back", 3000);
      } finally {
        up("ArrowLeft");
      }
      down("KeyW");
      try {
        await until((s) => s.level.player.moving, "W to walk");
        s = await until((s) => picked(s) || !s.level.player.moving, "walking to his desk", 6000);
      } finally {
        up("KeyW");
      }
      s = await until((s) => picked(s) || !s.level.player.moving, "the walk to end");
    }
    // He sits behind the desk, below the view's level and, after the walk
    // along it, off to one side (use-action.md 2.1: the crosshair meets his
    // bones' shapes): the arrows sweep the view down and across from the
    // walk's end until it is on him. His idle motions move those shapes
    // (trader-and-crows-scope.md 1.1), so each talk below sweeps again
    // when he has left the crosshair.
    const nudge = async (code) => {
      down(code);
      await sleep(15);
      up(code);
      await sleep(60);
      return state();
    };
    const view = { yaw: s.level.yaw, pitch: s.level.pitch };
    // Nudged one way until at or past `want`.
    const toward = async (want, read, less, more) => {
      const sign = Math.sign(want - read(s));
      for (let i = 0; i < 200 && !picked(s) && sign * (want - read(s)) > 0.01; i++) s = await nudge(sign > 0 ? more : less);
    };
    let sweeps = 0;
    const aim = async () => {
      if (picked(s)) return;
      sweeps++;
      for (const dp of [0.15, 0.25, 0.32, 0.39, 0.46]) {
        await toward(view.pitch + dp, (s) => s.level.pitch, "ArrowUp", "ArrowDown");
        for (const dy of [0.5, -0.5]) {
          await toward(view.yaw + dy, (s) => s.level.yaw, "ArrowLeft", "ArrowRight");
          if (picked(s)) break;
        }
        searched.push([+s.level.yaw.toFixed(3), +s.level.pitch.toFixed(3)]);
        if (picked(s)) break;
      }
    };
    s = await state();
    await aim();
    const trader = s.level.talk.picked;
    assert(trader !== null && trader !== undefined, `the trader under the crosshair: ${JSON.stringify(s.level.talk)} at ${JSON.stringify(s.level.player.position)}, searched ${JSON.stringify(searched)}`);
    const at = s.level.player.position;
    // Use, aimed again while he is off the crosshair, until the talk
    // screen opens by `deadline`.
    const talk = async (what, deadline) => {
      for (;;) {
        s = await state();
        await aim();
        key("KeyF");
        try {
          return await until((s) => s.talk, what, 1500);
        } catch (e) {
          if (performance.now() > deadline) throw new Error(`${e.message}: ${JSON.stringify(s.level.talk)}, ${sweeps} sweeps`);
        }
      }
    };
    // His talk is off until his scheme reaches mob_trader@new_start_intro3
    // (esc_trader.ltx, trader-and-crows-scope.md 1.1), about 30 s after his
    // logic starts: Use until it opens.
    s = await talk("the talk screen", performance.now() + 45000);
    // 3: both sides talking; his start dialog in progress; the window
    // titled with his name; talk-window-input.md 1.2: the cursor shown.
    assertEqual(s.level.talk.partner, trader, "the partner");
    assert(s.level.talk.talking.includes(trader), `both talking: ${s.level.talk.talking}`);
    assertEqual(s.level.talk.dialog, "escape_trader_start_dialog", "the opening dialog");
    assert(s.talk.window.shown && s.talk.window.button_shown, "the talk window and its trade button");
    const name = s.talk.window.titles[0];
    assert(name.length > 0, "frame line 0 titled with the trader's name");
    const frame = await volya.call("menu_scene", { width: 1024, height: 768 });
    assert(frame.sprites.some((g) => g.layer.startsWith("talk ")), "the talk window drawn");
    // 2: nothing reaches the character: W does not move it.
    document.body.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyW", bubbles: true, cancelable: true }));
    try {
      await sleep(500);
      s = await state();
    } finally {
      document.body.dispatchEvent(new KeyboardEvent("keyup", { code: "KeyW", bubbles: true, cancelable: true }));
    }
    const moved = Math.hypot(s.level.player.position[0] - at[0], s.level.player.position[2] - at[2]);
    assert(s.talk && moved < 0.05, `still talking, moved ${moved.toFixed(3)} m`);
    // dialog-flow.md: the first question clicked each time the list shows,
    // until the dialog gives `esc_trader_can_leave` (trader-and-crows-scope
    // 1.1: along answer 32) or ends; the clicks are the cursor's.
    const click = async ([x, y]) => {
      const at = client(x, y);
      pointer("pointermove", at);
      pointer("pointerdown", at, { button: 0, buttons: 1 });
      await sleep(50);
      pointer("pointerup", at, { button: 0, buttons: 0 });
    };
    const said = [];
    for (let i = 0; i < 20 && s.talk && !s.level.portions.includes("esc_trader_can_leave"); i++) {
      const qs = s.talk.window.questions;
      if (qs.length === 0) break;
      // talk.md 8: along answer 32, phrases 32111 then 321111; the
      // questions stand for the phrase ids the report lists.
      const ids = s.level.talk.choices;
      const k = ids.findIndex((id) => "321111".startsWith(id));
      const q = qs[k >= 0 ? k : 0];
      said.push(q.text);
      const before = s.talk.window.answers.length;
      await click([q.at[0] + 20, q.at[1] + q.height / 2]);
      s = await until((s) => !s.talk || s.talk.window.answers.length > before || s.level.portions.includes("esc_trader_can_leave"), `the answer to "${q.text}"`);
    }
    assert(s.level.portions.includes("esc_trader_can_leave"), `esc_trader_can_leave given after ${said.length} choices: ${said.join(" / ")}`);
    // trader-door.md: the door's scheme reads the portion and unlocks.
    s = await until((s) => doorTip(s) === "tip_door_open", "the door to unlock");
    if (s.talk) {
      // 3.1: Use closes it.
      key("KeyF");
      await until((s) => !s.talk, "Use to end the talk");
    }
    s = await until((s) => s.level.talk.talking.length === 0, "both sides to end");
    // A new talk to check Use and Escape.
    await talk("the talk screen again", performance.now() + 15000);
    // 3.1: Use closes it; 5.2: the player character's side stops, then his.
    key("KeyF");
    s = await until((s) => !s.talk && s.level.talk.talking.length === 0, "Use to end the talk");
    assert(!s.menu, "no menu");
    // 3.2: Escape closes it, and the menu does not open on that press.
    await talk("the talk screen again", performance.now() + 15000);
    key("Escape");
    s = await until((s) => !s.talk, "Escape to end the talk");
    await sleep(200);
    s = await state();
    assert(!s.menu, "Escape opened no menu");
    return `talked with ${name} (object ${trader}), ${sweeps} sweeps to aim`;
  },

  "the console's save writes <name>.sav to the saved-games folder: listed at once, written to OPFS, read back as a save; the name remembered as the last save; the HUD's game_saved message for 3 s of play": async () => {
    needsGame();
    if (coarse()) skip("typed on the desktop keyboard: the touch screen's console has its own test");
    await until((s) => s.phase === "level" && !s.intro && !s.menu && !s.talk, "the level's controls");
    // docs/behavior/save-load-screens.md 8.1, 8.2; sav.md 1.1, 1.3.
    key("Backquote");
    await until((s) => s.console.open, "the console");
    let f;
    // save-load-screens.md 8.3: the HUD's message in the static `game_saved`.
    const saved = (s) => s.custom_statics?.includes("game_saved");
    let shown;
    try {
      for (const code of ["KeyS", "KeyA", "KeyV", "KeyE", "Space", "KeyP", "KeyR", "KeyO", "KeyB", "KeyE"]) key(code);
      await until((s) => s.console.line === "save probe", "the typed line");
      key("Enter");
      await until(saved, "the game_saved message");
      shown = performance.now();
      // save-picture.md 3: the save's picture request hides the console and
      // its capture, two frames on, shows it again; the menu (the Escape
      // below with the console hidden) cannot open or close in between
      // (save-load-screens.md 8.4).
      await until((s) => s.console.open, "the console again after the picture");
      for (const deadline = performance.now() + 10000; performance.now() < deadline; await sleep(100)) {
        f = await volya.call("debug_saved_file", { path: "probe.sav" });
        if (f.stored) break;
      }
    } finally {
      key("Escape");
      await until((s) => !s.console.open, "Escape to close the console");
      // The kept profile as it was.
      if (f?.stored) await volya.call("debug_delete_saved_file", { path: "probe.sav" });
    }
    // Gone 3 s of the world clock later; the console's pause, if any, adds
    // to the real time.
    await until((s) => !saved(s), "the message gone", 15000);
    const lasted = performance.now() - shown;
    assert(lasted > 2500, `shown ${Math.round(lasted)} ms`);
    assert(f.rows.includes("probe") && f.valid, `listed as a valid save: ${JSON.stringify(f)}`);
    assertEqual(f.last_save, "probe", "the last save");
    assert(f.stored > 0 && f.same, `in OPFS as the game reads it: ${f.stored} bytes, same ${f.same}`);
    assertEqual(f.save.spawn, "all", "the spawn file");
    assert(f.save.records > 1, `${f.save.records} records`);
    return `probe.sav: ${f.stored} bytes, ${f.save.records} records, game time ${f.save.game_time_ms} ms; message ${Math.round(lasted)} ms`;
  },

  "the physics world: made with the level, stepped 100 times a second of play": async () => {
    needsGame();
    // docs/behavior/physics-world.md 1.1, 2.2: made under
    // st_client_spawning, whole steps of h = 0.01 s from the display frame
    // time (smoothed, at most 0.1 s a frame), on the engine clock.
    const first = await until((s) => s.phase === "level" && !s.intro && !s.menu, "the level");
    assertEqual(Math.fround(first.level.physics.step), Math.fround(0.01), "the step");
    await sleep(1000);
    const s = await state();
    const ms = s.clock - first.clock;
    const steps = s.level.physics.steps - first.level.physics.steps;
    // Within a frame's smoothing of the clock's 100 a second.
    assert(steps > 0 && Math.abs(steps - ms / 10) <= 10, `${steps} steps in ${ms} ms of the engine clock`);
    const p = s.level.physics;
    return `${steps} steps in ${ms} ms of the engine clock; ${p.iterations} iterations; the floor at y ${p.floor.toFixed(2)} m`;
  },

  "the Rookie Village campfire: its three stalkers sit at the fire, the guitar plays and jokes are told and laughed at": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.intro && !s.menu && !s.talk, "the level's controls");
    // The camp's stalkers run their binders (#1220, TODO(#1077)): three of
    // esc_lager's take its campfire job, kamp1@esc_lager
    // (smart-terrain-jobs.md 6, smart-terrains.md 10.2).
    const camp = "kamp1@esc_lager";
    let stalkers;
    for (const deadline = performance.now() + 60000; ; await sleep(500)) {
      stalkers = (await volya.call("stalkers_state")).stalkers;
      if (stalkers.filter((st) => st.section === camp).length === 3 || performance.now() > deadline) break;
    }
    const campers = stalkers.filter((st) => st.section === camp).map((st) => st.name).sort();
    assertEqual(campers, ["esc_lager5", "esc_lager6", "esc_lager7"], `the campfire job's stalkers: ${JSON.stringify(stalkers.map((st) => [st.name, st.section]))}`);
    // Seated: a sitting pose's motions queued (stalker-motions.md 11.2,
    // 12 steps 3, 4: `idle_0_to_sit_1`, then the pose's idle
    // `sit_1_idle_0`). The guitar (creature-sounds.md 7.1:
    // `<prefix>music\guitar_<n>`) and the jokes (`talk\intros\intro_joke_`,
    // `talk\jokes\joke_`, answered by `reactions\joke\reaction_joke_` or
    // `reactions\story\laughter_`), each heard while it plays.
    const kinds = {
      guitar: /\\music\\guitar_\d+$/,
      intro_joke: /\\talk\\intros\\intro_joke_\d+$/,
      joke: /\\talk\\jokes\\joke_\d+$/,
      reaction: /\\reactions\\(joke\\reaction_joke_|story\\laughter_)\d+$/,
    };
    const seated = new Set();
    const heard = {};
    const sat = (st) => st.queue.some((m) => m.startsWith("sit_") || m.startsWith("idle_0_to_sit_"));
    const all = () => seated.size === 3 && Object.keys(kinds).every((k) => heard[k]);
    const start = performance.now();
    for (let at = start; !all() && at - start < 240000; await sleep(250), at = performance.now()) {
      for (const st of (await volya.call("stalkers_state")).stalkers) {
        if (st.section === camp && sat(st)) seated.add(st.name);
      }
      for (const e of (await volya.call("sound_state")).emitters) {
        for (const [k, re] of Object.entries(kinds)) if (re.test(e.name)) heard[k] ??= `${e.name} at ${((at - start) / 1000).toFixed(0)} s`;
      }
      // TODO(#1132): the stalker's object handler does not strap a weapon
      // (set_item, weapon_strapped), and the campfire's stalkers, asked to
      // strap theirs, never walk to the fire (stalker-movement.md 7).
      if (seated.size === 0 && at - start > 60000) skip(`TODO(#1132): no campfire stalker sat within 60 s: ${JSON.stringify(stalkers.filter((st) => st.section === camp))}`);
    }
    assertEqual([...seated].sort(), campers, `seated; heard ${JSON.stringify(heard)}`);
    for (const k of Object.keys(kinds)) assert(heard[k], `no ${k} heard in ${((performance.now() - start) / 1000).toFixed(0)} s: ${JSON.stringify(heard)}`);
    return `seated ${[...seated].join(", ")}; heard ${Object.values(heard).join("; ")}`;
  },

  "out of the trader's box, the binoculars are taken out again and drawn in the hands": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.intro && !s.menu && !s.talk, "the level's controls");
    // hud-first-person-model.md 6, 7.2: once the player's centre is outside
    // trader_zone (and it is not talking), restore_weapon() takes the
    // binoculars out of slot 4 again; their model is drawn.
    await volya.call("debug_place_player", { position: [-180.0, 3.47, -120.0] });
    const s = await until(
      (s) => s.level.character?.active_slot === 4 && s.level.first_person_model === "wpn_binoc_hud",
      "the binoculars back in the hands",
      10000,
    );
    return `at ${s.level.player.position.map((v) => v.toFixed(2)).join(", ")}: slot ${s.level.character.active_slot}, ${s.level.first_person_model} drawn`;
  },

  ...keptTeardown(),
};
