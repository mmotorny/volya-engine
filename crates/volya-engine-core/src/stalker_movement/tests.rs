// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::detail_path::{Build, build};
use super::*;
use crate::simulation::level_graph::{Accessibility, LevelGraph};
use volya_engine_formats::level_ai::{LevelAi, LevelAiHeader, LevelAiLinks, NO_LINK};
use volya_engine_formats::patrol_path::{PathLink, PathPoint as PatrolPoint};

const C: f32 = 0.7;

/// 1.1's values.
fn speeds() -> MovementSpeeds {
    let text = "[stalker_movement_speeds]\n\
        danger_crouch_walk_forward = 1.1\ndanger_crouch_walk_backward = 1.05\n\
        danger_crouch_walk_left = 1.05\ndanger_crouch_walk_right = 1.05\n\
        danger_crouch_run_forward = 2.5\ndanger_crouch_run_backward = 2.5\n\
        danger_crouch_run_left = 2.4\ndanger_crouch_run_right = 2.4\n\
        danger_stand_walk_forward = 1.8\ndanger_stand_walk_backward = 1.8\n\
        danger_stand_walk_left = 2.0\ndanger_stand_walk_right = 2.0\n\
        danger_stand_run_forward = 3.6\ndanger_stand_run_backward = 3.0\n\
        danger_stand_run_left = 2.0\ndanger_stand_run_right = 2.0\n\
        free_stand_walk_forward = 1.1\nfree_stand_run_forward = 3.0\n\
        panic_stand_run_forward = 7.0\n";
    let config = volya_engine_formats::ltx::parse(text.as_bytes()).unwrap();
    MovementSpeeds::read(&config, "stalker_movement_speeds").unwrap()
}

fn config() -> MovementConfig {
    MovementConfig::new(speeds(), Some(45.0), Some(30.0))
}

#[test]
fn a_missing_speed_is_the_report() {
    let config =
        volya_engine_formats::ltx::parse(b"[s]\ndanger_crouch_walk_forward = 1\n").unwrap();
    assert_eq!(
        MovementSpeeds::read(&config, "s"),
        Err("Can't find variable danger_crouch_walk_backward in [s]".into())
    );
    assert_eq!(
        MovementSpeeds::read(&config, "t"),
        Err("Can't open section 't'".into())
    );
}

#[test]
fn the_travel_table() {
    let table = config().table;
    let e = table.entries();
    assert_eq!(e.len(), 17);
    assert!(e.windows(2).all(|w| w[0].code < w[1].code));
    let walk = table.entry(0x8000_008a).unwrap();
    assert_eq!(
        (walk.speed, walk.path_turn_rate, walk.body_turn_rate),
        (1.1, PI / 8.0, PI / 4.0)
    );
    // The turning radius of 7 step 1: 2.80 m.
    assert!((walk.speed / walk.path_turn_rate - 2.80).abs() < 0.005);
    assert_eq!(table.entry(0x8000_0052).unwrap().body_turn_rate, PI);
    assert_eq!(table.entry(0x4000_004c).unwrap().speed, 3.6);
    assert_eq!(table.entry(0x89).unwrap().path_turn_rate, PI / 4.0);
    assert_eq!(table.entry(0x8000_010c).unwrap().speed, 7.0);
    assert!(
        table.entry(0x8000_0090).is_none(),
        "no free crouching entry"
    );
}

#[test]
fn masks_and_candidates() {
    // 7 step 1.
    let (m, shortest) = masks(STANDING, WALK, FREE);
    assert_eq!(mask(STANDING, WALK, FREE), 0x8000_008a);
    assert_eq!(
        (m.allowed, m.wanted, shortest),
        (0x8000_008b, 0x8000_008b, true)
    );
    let table = config().table;
    let (order, fastest) = table.candidates(m);
    let codes: Vec<u32> = order.iter().map(|e| e.code).collect();
    assert_eq!(codes, [0x8000_008a, 0x89]);
    assert_eq!(fastest.unwrap().code, 0x8000_008a);
    // 5.3: a danger standing walker.
    let (m, shortest) = masks(STANDING, WALK, DANGER);
    assert_eq!(
        (m.allowed, m.wanted, shortest),
        (0x8000_004a, 0x8000_004b, false)
    );
    let (order, fastest) = table.candidates(m);
    let codes: Vec<u32> = order.iter().map(|e| e.code).collect();
    assert_eq!(codes, [0x8000_004a, 0x49]);
    assert_eq!(fastest.unwrap().code, 0x8000_004a);
    // Stand: both top bits cleared, 0x01 set.
    assert_eq!(mask(CROUCH, STAND, PANIC), 0x111);
    // A free runner may also walk, but only the run is allowed.
    let (m, _) = masks(STANDING, RUN, FREE);
    let (order, fastest) = table.candidates(m);
    let codes: Vec<u32> = order.iter().map(|e| e.code).collect();
    assert_eq!(codes, [0x8000_008c, 0x89, 0x8000_008a]);
    assert_eq!(fastest.unwrap().code, 0x8000_008c);
}

#[test]
fn states_of_codes() {
    let s = CurrentStates::of(0x8000_008a);
    assert_eq!(
        (s.body_state, s.movement_type, s.mental_state),
        (STANDING, WALK, FREE)
    );
    let s = CurrentStates::of(0x8000_0054);
    assert_eq!(
        (s.body_state, s.movement_type, s.mental_state),
        (CROUCH, RUN, DANGER)
    );
    let s = CurrentStates::of(0x109);
    assert_eq!(
        (s.body_state, s.movement_type, s.mental_state),
        (STANDING, STAND, PANIC)
    );
}

/// A full grid of `columns` × `rows` vertices at height 0, vertex
/// column · rows + row.
fn grid(columns: u32, rows: u32) -> (LevelAi, LevelAiLinks) {
    let header = LevelAiHeader {
        vertex_count: columns * rows,
        cell_size: C,
        height_range: 10.0,
        box_min: [0.0; 3],
        box_max: [C * (columns - 1) as f32, 10.0, C * (rows - 1) as f32],
        identifier: [0; 16],
    };
    let vertices: Vec<(u32, u16)> = (0..columns * rows).map(|k| (k, 0)).collect();
    let links: Vec<([u32; 4], [u8; 4])> = (0..columns * rows)
        .map(|k| {
            let (c, r) = (k / rows, k % rows);
            let l = [
                if c > 0 { k - rows } else { NO_LINK },
                if r + 1 < rows { k + 1 } else { NO_LINK },
                if c + 1 < columns { k + rows } else { NO_LINK },
                if r > 0 { k - 1 } else { NO_LINK },
            ];
            (l, [0; 4])
        })
        .collect();
    (LevelAi::new(header, &vertices), LevelAiLinks::new(&links))
}

const COLUMNS: u32 = 30;
const ROWS: u32 = 30;

fn vertex(column: u32, row: u32) -> u32 {
    column * ROWS + row
}

fn position(column: u32, row: u32) -> [f32; 3] {
    [column as f32 * C, 0.0, row as f32 * C]
}

/// The staircase level path from (c0, r0) to (c1, r1): rows first.
fn staircase(from: (u32, u32), to: (u32, u32)) -> Vec<u32> {
    let mut path = vec![vertex(from.0, from.1)];
    let (mut c, mut r) = from;
    while r != to.1 {
        r = if r < to.1 { r + 1 } else { r - 1 };
        path.push(vertex(c, r));
    }
    while c != to.0 {
        c = if c < to.0 { c + 1 } else { c - 1 };
        path.push(vertex(c, r));
    }
    path
}

struct Level {
    ai: LevelAi,
    links: LevelAiLinks,
    accessibility: Accessibility,
    log: Vec<String>,
    /// The level's patrol paths.
    patrol_paths: Vec<PatrolPath>,
    /// Positions that are not accessible.
    inaccessible: Vec<[f32; 3]>,
    /// The shared generator's next draws.
    draws: Vec<u32>,
    /// The game graph's vertices and the game path its search gives.
    game_vertices: Vec<GameVertex>,
    game_path: Option<Vec<u16>>,
}

impl Level {
    fn new() -> Self {
        let (ai, links) = grid(COLUMNS, ROWS);
        Level {
            ai,
            links,
            accessibility: Accessibility::default(),
            log: Vec::new(),
            patrol_paths: Vec::new(),
            inaccessible: Vec::new(),
            draws: Vec::new(),
            game_vertices: Vec::new(),
            game_path: None,
        }
    }

    fn ground(&self) -> Ground<'_> {
        Ground {
            graph: LevelGraph {
                ai: &self.ai,
                links: &self.links,
                accessibility: &self.accessibility,
            },
            order: None,
        }
    }
}

impl Paths for Level {
    fn level_vertex_of(&mut self, p: [f32; 3]) -> Option<u32> {
        let packed = self.ai.packed_at(p)?;
        (0..self.ai.len() as u32).find(|&k| self.ai.packed(k) == Some(packed))
    }

    fn vertex_position(&mut self, vertex: u32) -> Option<[f32; 3]> {
        self.ai.position(vertex)
    }

    fn accessible_destination(&mut self, vertex: u32, end: [f32; 3]) -> Option<(u32, [f32; 3])> {
        Some((vertex, end))
    }

    fn level_path(&mut self, start: u32, goal: u32) -> Option<Vec<u32>> {
        let (s, g) = ((start / ROWS, start % ROWS), (goal / ROWS, goal % ROWS));
        Some(staircase(s, g))
    }

    fn detail_path(&mut self, b: &Build) -> Option<Vec<PathPoint>> {
        build(&self.ground(), b)
    }

    fn log(&mut self, message: String) {
        self.log.push(message);
    }

    fn accessible_position(&mut self, p: [f32; 3]) -> bool {
        !self.inaccessible.contains(&p)
    }

    fn vertex_count(&mut self) -> u32 {
        self.ai.len() as u32
    }

    fn draw(&mut self) -> u32 {
        self.draws.pop().unwrap_or(0)
    }

    fn patrol_path(&mut self, name: &[u8]) -> Option<PatrolPath> {
        (self.patrol_paths.iter())
            .find(|p| p.name.as_bytes() == name)
            .cloned()
    }

    fn game_path(&mut self, _goal: u16) -> Result<Option<Vec<u16>>, String> {
        Ok(self.game_path.clone())
    }

    fn game_vertex(&mut self, vertex: u16) -> Option<GameVertex> {
        self.game_vertices.get(usize::from(vertex)).copied()
    }

    fn report(&mut self) -> (String, [String; 4]) {
        ("walker".into(), Default::default())
    }
}

fn walker(m: &Movement, start: [f32; 3], end: [f32; 3], direction: Option<[f32; 2]>) -> Build {
    let config = config();
    let (masks, shortest) = masks(STANDING, WALK, FREE);
    let (candidates, fastest) = config.table.candidates(masks);
    let k = |p: [f32; 3]| ((p[0] / C).round() as u32, (p[2] / C).round() as u32);
    Build {
        start,
        start_direction: [m.body.heading.sin(), m.body.heading.cos()],
        end,
        end_direction: direction,
        level_path: staircase(k(start), k(end)),
        candidates,
        fastest,
        shortest,
    }
}

fn xz_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[test]
fn a_detail_path_over_open_ground() {
    let level = Level::new();
    let m = Movement::default();
    let (start, end) = (position(5, 5), position(12, 20));
    let b = walker(&m, start, end, Some([0.0, -1.0]));
    let points = build(&level.ground(), &b).expect("a detail path");
    // It starts at the stalker and ends at the end position.
    assert_eq!(points[0].position, start);
    let last = points.last().unwrap();
    assert!(xz_distance(last.position, end) < 1e-3, "{last:?}");
    assert_eq!(last.vertex, vertex(12, 20));
    // Every point lies in its vertex's cell, on its plane (height 0), and
    // no two follow each other at one place.
    for p in &points {
        // On a crossing the point lies on the cell's edge.
        let nudged = |d: f32| {
            let c = level.ai.position(p.vertex).unwrap();
            let q = p.position;
            [q[0] + (c[0] - q[0]) * d, 0.0, q[2] + (c[2] - q[2]) * d]
        };
        assert!(level.ai.in_cell(p.vertex, nudged(1e-4)), "{p:?}");
        assert_eq!(p.position[1], 0.0);
    }
    for w in points.windows(2) {
        assert!(xz_distance(w[0].position, w[1].position) > 1e-7);
    }
    // The open ground lets it go straight (5.2): far fewer points than the
    // staircase's 23 vertices would cross, and no corner on the way.
    let codes: Vec<u32> = points.iter().map(|p| p.entry.code).collect();
    assert!(
        codes.iter().all(|&c| c == 0x8000_008a || c == 0x89),
        "{codes:x?}"
    );
}

#[test]
fn a_detail_path_without_ground_fails() {
    let level = Level::new();
    let m = Movement::default();
    // An end off the level's grid.
    let mut b = walker(&m, position(5, 5), position(12, 20), None);
    b.end = [100.0, 0.0, 100.0];
    assert_eq!(build(&level.ground(), &b), None);
}

/// A stalker at `start` heading `h` told to walk free to `seat`, facing
/// the desired direction `d`, with the path-direction sight.
fn walk_to(
    level: &mut Level,
    start: (u32, u32),
    h: f32,
    seat: (u32, u32),
    d: [f32; 3],
) -> (Movement, Vec<[f32; 3]>) {
    let config = config();
    let mut m = Movement::default();
    m.spawn(-h);
    let mut request = Request {
        body_state: STANDING,
        movement_type: WALK,
        mental_state: FREE,
        path_type: LEVEL_PATH,
        desired_direction: Some(d),
        dest_level_vertex: Some(vertex(seat.0, seat.1)),
        ..Request::default()
    };
    let sight = Some(Sight {
        sight_type: SIGHT_PATH_DIRECTION,
        vector: None,
        a: false,
    });
    let mut at = Situation {
        position: position(start.0, start.1),
        level_vertex: vertex(start.0, start.1),
        enabled: true,
        outdated: false,
        extrapolate_length: DEFAULT_EXTRAPOLATE_LENGTH,
    };
    let mut trail = vec![at.position];
    // Updates every 100 ms, frames every 20 ms.
    for update in 0..400 {
        m.update(
            &config,
            &mut request,
            at,
            level,
            &mut PatrolState::default(),
        );
        at.outdated = false;
        if update == 0 {
            assert_eq!(m.state, STATE_TAKE, "the search stops at 5");
        }
        for _ in 0..5 {
            if let Some(p) = m
                .frame(&config, 0.02, at.position, true, true, sight)
                .position()
            {
                at.position = p;
                at.level_vertex = level.level_vertex_of(p).unwrap();
                trail.push(p);
            }
        }
        if m.path_completed() {
            break;
        }
    }
    (m, trail)
}

#[test]
fn a_free_walker_reaches_its_seat() {
    let mut level = Level::new();
    let seat = (12, 20);
    let (m, trail) = walk_to(&mut level, (5, 5), 0.0, seat, [0.0, 0.0, -2.1]);
    assert!(m.path_completed(), "state {}", m.state);
    assert!(level.log.is_empty(), "{:?}", level.log);
    let end = *trail.last().unwrap();
    assert!(xz_distance(end, position(seat.0, seat.1)) < 0.05, "{end:?}");
    // Standing still at the end; it walked at 1.1 m/s, never faster.
    assert_eq!((m.speed, m.current.movement_type), (0.0, STAND));
    for w in trail.windows(2) {
        assert!(xz_distance(w[0], w[1]) <= 1.1 * 0.02 + 1e-4, "{w:?}");
    }
    // 5.4: arriving on the moving entry, the second arc's points carry its
    // code; on the stand entry (radius 0) that arc adds no point, and the
    // path ends with the straight piece's, the fastest allowed entry's.
    let d = m.detail.as_ref().unwrap();
    assert_eq!(d.points.last().unwrap().entry.code, 0x8000_008a);
}

#[test]
fn a_walker_facing_away_turns_first() {
    // 3.4: a free walker whose body is far from the segment heading stops
    // to turn, at π per second.
    let mut level = Level::new();
    let config = config();
    let mut m = Movement::default();
    // Facing −z while the seat is toward +z.
    m.spawn(-PI);
    let mut request = Request {
        movement_type: WALK,
        mental_state: FREE,
        path_type: LEVEL_PATH,
        dest_level_vertex: Some(vertex(5, 25)),
        ..Request::default()
    };
    let at = Situation {
        position: position(5, 5),
        level_vertex: vertex(5, 5),
        enabled: true,
        outdated: false,
        extrapolate_length: DEFAULT_EXTRAPOLATE_LENGTH,
    };
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert_eq!(m.state, STATE_FOLLOW);
    let d = m.detail.as_ref().unwrap();
    let segment = d.segment_heading().unwrap();
    if d.points[0].entry.speed == 0.0 {
        // A stand point: it turns there at the stand entry's body rate.
        assert_eq!(m.speed, 0.0);
        assert_eq!(m.body.target_heading, segment);
    } else {
        assert_eq!((m.speed, m.body_turn_rate), (0.0, PI));
    }
    assert_eq!(m.current.mental_state, FREE);
}

#[test]
fn without_a_body_or_time_the_walk_ends_at_once() {
    let mut level = Level::new();
    let config = config();
    let mut m = Movement::default();
    let mut request = Request {
        movement_type: WALK,
        mental_state: FREE,
        path_type: LEVEL_PATH,
        dest_level_vertex: Some(vertex(5, 25)),
        ..Request::default()
    };
    let at = Situation {
        position: position(5, 5),
        level_vertex: vertex(5, 5),
        enabled: true,
        outdated: false,
        extrapolate_length: DEFAULT_EXTRAPOLATE_LENGTH,
    };
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert!(m.speed > 0.0 && m.state == STATE_FOLLOW);
    // character-bodies.md 3.2 item 1: nothing changes.
    let (detail, speed) = (m.detail.clone(), m.speed);
    assert_eq!(
        m.frame(&config, 0.1, at.position, true, false, None),
        Walk::Skip
    );
    assert_eq!(
        m.frame(&config, 1e-6, at.position, true, true, None),
        Walk::Skip
    );
    assert_eq!((&m.detail, m.speed), (&detail, speed));
    // With a body: the query centre is where it stands, before any path
    // point is passed.
    let Walk::Move { centre, .. } = m.frame(&config, 0.02, at.position, true, true, None) else {
        panic!("a walk");
    };
    let d = m.detail.as_ref().unwrap();
    let passed = d.current > detail.as_ref().unwrap().current;
    assert!(passed || centre == at.position, "{centre:?}");
    let n = d.points.len();
    // The drive's search sets the current point.
    m.set_current(0);
    assert_eq!(m.aim().unwrap().current, 0);
    assert_eq!(m.aim().unwrap().points.len(), n);
}

#[test]
fn told_to_stand_it_stops_at_once() {
    let mut level = Level::new();
    let config = config();
    let mut m = Movement::default();
    let mut request = Request {
        movement_type: WALK,
        mental_state: FREE,
        path_type: LEVEL_PATH,
        dest_level_vertex: Some(vertex(5, 25)),
        ..Request::default()
    };
    let at = Situation {
        position: position(5, 5),
        level_vertex: vertex(5, 5),
        enabled: true,
        outdated: false,
        extrapolate_length: DEFAULT_EXTRAPOLATE_LENGTH,
    };
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert!(m.speed > 0.0);
    request.movement_type = STAND;
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert_eq!((m.speed, m.current.movement_type), (0.0, STAND));
    assert_eq!(m.body_turn_rate, PI / 2.0, "free, without a path");
    assert_eq!(
        m.frame(&config, 0.1, at.position, true, true, None),
        Walk::Stand
    );
}

/// A free walker on its way from (5, 5) toward (5, 25), after two
/// updates, then its movement disabled.
fn disabled_walker(level: &mut Level) -> (Movement, Request, Situation) {
    let config = config();
    let mut m = Movement::default();
    let mut request = Request {
        movement_type: WALK,
        mental_state: FREE,
        path_type: LEVEL_PATH,
        dest_level_vertex: Some(vertex(5, 25)),
        ..Request::default()
    };
    let mut at = Situation {
        position: position(5, 5),
        level_vertex: vertex(5, 5),
        enabled: true,
        outdated: false,
        extrapolate_length: DEFAULT_EXTRAPOLATE_LENGTH,
    };
    for _ in 0..2 {
        let mut patrol = PatrolState::default();
        m.update(&config, &mut request, at, level, &mut patrol);
    }
    assert!(m.speed > 0.0 && m.torso_rule);
    at.enabled = false;
    (m, request, at)
}

/// 6.6: with movement disabled the update does nothing; a request made
/// meanwhile takes effect at the first update with movement enabled.
#[test]
fn with_movement_disabled_the_update_does_nothing() {
    let mut level = Level::new();
    let config = config();
    let (mut m, mut request, mut at) = disabled_walker(&mut level);
    let before = m.clone();
    request.movement_type = STAND;
    let pending = m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert_eq!(pending, None);
    assert_eq!(m, before);
    at.enabled = true;
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert_eq!((m.speed, m.current.movement_type), (0.0, STAND));
}

/// 6.6, 6.1, 6.3: with movement disabled the stalker stays where it is
/// and reports speed 0 in every frame, so the torso rule turns its body
/// toward its head's heading once the head is past the side's limit, at
/// the body turn rate of its last update; the speed of 3.4 is kept.
#[test]
fn a_disabled_stalker_turns_its_body_toward_its_sight() {
    let mut level = Level::new();
    let config = config();
    let (mut m, _, at) = disabled_walker(&mut level);
    let (speed, rate) = (m.speed, m.body_turn_rate);
    // Looking toward −x, heading −π/2.
    let sight = Some(Sight {
        sight_type: SIGHT_DIRECTION,
        vector: Some([-1.0, 0.0, 0.0]),
        a: true,
    });
    let mut turned = false;
    for _ in 0..200 {
        let body = m.body.heading;
        let walk = m.frame(&config, 0.02, at.position, false, true, sight);
        assert_eq!(walk, Walk::Stand);
        assert_eq!((m.reported_speed, m.speed), (0.0, speed));
        assert!(normalised(m.body.heading - body).abs() <= rate * 0.02 + 1e-6);
        turned |= m.body.heading != body;
    }
    assert!(
        (m.head.target_heading + FRAC_PI_2).abs() < 1e-6,
        "toward −x"
    );
    assert!(turned, "the body turned");
    assert!(
        (m.body.heading + FRAC_PI_2).abs() <= 1e-3,
        "the body faces the sight: {}",
        m.body.heading
    );
    assert!(!m.turning, "turning stopped at the head target");
}

/// 6.6: with the torso rule off (the last update stopped the stalker to
/// turn) neither the rule nor the sight's targets run while movement is
/// disabled.
#[test]
fn with_the_torso_rule_off_the_sight_does_not_run() {
    let mut level = Level::new();
    let config = config();
    let (mut m, _, at) = disabled_walker(&mut level);
    m.torso_rule = false;
    let targets = (m.head.target_heading, m.body.target_heading);
    let sight = Some(Sight {
        sight_type: SIGHT_DIRECTION,
        vector: Some([-1.0, 0.0, 0.0]),
        a: false,
    });
    m.frame(&config, 0.02, at.position, false, true, sight);
    assert_eq!((m.head.target_heading, m.body.target_heading), targets);
    assert_eq!(m.sight_a, Some(false), "the running sight's flag A");
}

#[test]
fn without_a_path_it_takes_the_working_states() {
    let mut level = Level::new();
    let config = config();
    let mut m = Movement::default();
    let mut request = Request {
        body_state: CROUCH,
        mental_state: PANIC,
        ..Request::default()
    };
    let at = Situation {
        position: position(5, 5),
        level_vertex: vertex(5, 5),
        enabled: true,
        outdated: false,
        extrapolate_length: DEFAULT_EXTRAPOLATE_LENGTH,
    };
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert_eq!(
        m.current,
        CurrentStates {
            body_state: CROUCH,
            movement_type: STAND,
            mental_state: PANIC,
        }
    );
    assert_eq!(
        (m.body_turn_rate, m.head_turn_rate),
        (PI / 2.0, 3.0 * PI / 2.0)
    );
    request.mental_state = DANGER;
    m.update(
        &config,
        &mut request,
        at,
        &mut level,
        &mut PatrolState::default(),
    );
    assert_eq!(m.body_turn_rate, TAU);
}

#[test]
fn turning_steps_at_the_rates() {
    let mut m = Movement {
        body_turn_rate: PI,
        head_turn_rate: PI / 2.0,
        ..Movement::default()
    };
    m.body.target_heading = 1.0;
    m.head.target_heading = -1.0;
    m.turn(0.1);
    assert!((m.body.heading - 0.1 * PI).abs() < 1e-6);
    assert!((m.head.heading + 0.05 * PI).abs() < 1e-6);
    // Within a step it snaps to the target.
    m.turn(1.0);
    assert_eq!(m.body.heading, 1.0);
    // The shorter way across ±π.
    m.body = Orientation {
        heading: 3.0,
        target_heading: -3.0,
        ..Orientation::default()
    };
    m.head = Orientation {
        heading: 3.0,
        target_heading: 3.0,
        ..Orientation::default()
    };
    m.turn(0.01);
    assert!(m.body.heading > 3.0, "{}", m.body.heading);
}

#[test]
fn the_body_turns_the_way_the_head_looks() {
    // 6.4: target and head on opposite sides, more than 3.14059 apart.
    let mut m = Movement {
        body_turn_rate: 0.0,
        ..Movement::default()
    };
    m.body.target_heading = 1.6;
    m.head.heading = -1.6;
    m.head.target_heading = -1.6;
    m.turn(0.1);
    assert_eq!(m.body.target_heading, -1.6);
}

#[test]
fn the_standing_torso_rule() {
    let config = config();
    let mut m = Movement::default();
    // The head 40° to one side: within the 45° limit of that side?
    m.head.heading = 40f32.to_radians();
    m.torso(config.max_left_torso_angle, config.max_right_torso_angle);
    let side_right = (m.body.heading - m.head.heading).sin() > 0.0;
    assert!(!side_right);
    assert!(!m.turning);
    assert_eq!(m.body.target_heading, 0.0);
    // Past it: the body turns toward the head.
    m.head.heading = 50f32.to_radians();
    m.head.target_heading = 50f32.to_radians();
    m.torso(config.max_left_torso_angle, config.max_right_torso_angle);
    assert!(m.turning);
    assert_eq!(m.body.target_heading, m.head.heading);
    // The other side's limit is 30°.
    let mut m = Movement::default();
    m.head.heading = -35f32.to_radians();
    m.torso(config.max_left_torso_angle, config.max_right_torso_angle);
    assert!(m.turning);
    // Turning stops once the body reaches the head target.
    m.body.heading = m.head.target_heading;
    m.torso(config.max_left_torso_angle, config.max_right_torso_angle);
    assert!(!m.turning);
    // Moving stops turning.
    m.turning = true;
    m.reported_speed = 1.0;
    m.torso(config.max_left_torso_angle, config.max_right_torso_angle);
    assert!(!m.turning);
}

#[test]
fn sight_targets() {
    let mut m = Movement::default();
    m.head.heading = 0.3;
    m.head.pitch = 0.1;
    let direction = |v| {
        Some(Sight {
            sight_type: SIGHT_DIRECTION,
            vector: Some(v),
            a: true,
        })
    };
    m.sight_targets(direction([0.0, -1.0, -1.0]));
    assert!((m.head.target_heading - PI).abs() < 1e-6);
    assert!(
        (m.head.target_pitch - FRAC_PI_4).abs() < 1e-6,
        "looking down"
    );
    let current = Some(Sight {
        sight_type: SIGHT_CURRENT_DIRECTION,
        vector: None,
        a: false,
    });
    m.sight_targets(current);
    assert_eq!((m.head.target_heading, m.head.target_pitch), (0.3, 0.1));
    // Path direction without a path or a move: the current head.
    let path = Some(Sight {
        sight_type: SIGHT_PATH_DIRECTION,
        vector: None,
        a: false,
    });
    m.sight_targets(path);
    assert_eq!(m.head.target_heading, 0.3);
    assert_eq!(
        m.body.target_heading, 0.3,
        "the body follows the head target"
    );
}

#[test]
fn the_run_test() {
    let mut m = Movement::default();
    let entry = config().table.entry(0x8000_004c).unwrap();
    let point = |x: f32, z: f32| PathPoint {
        position: [x, 0.0, z],
        vertex: 0,
        entry,
    };
    // A sharp turn 1.5 m ahead.
    m.detail = Some(DetailPath {
        points: vec![
            point(0.0, 0.0),
            point(0.0, 1.0),
            point(0.0, 1.5),
            point(1.0, 1.5),
        ],
        current: 0,
        extension: 0,
    });
    m.current = CurrentStates::of(entry.code);
    m.run_test([0.0, 0.0, 0.0]);
    assert_eq!(m.current.movement_type, WALK);
    // The same turn 2.5 m ahead.
    m.detail = Some(DetailPath {
        points: vec![
            point(0.0, 0.0),
            point(0.0, 1.0),
            point(0.0, 2.5),
            point(1.0, 2.5),
        ],
        current: 0,
        extension: 0,
    });
    m.current = CurrentStates::of(entry.code);
    m.run_test([0.0, 0.0, 0.0]);
    assert_eq!(m.current.movement_type, RUN);
}

#[test]
fn location_on_path() {
    let entry = config().table.entry(0x89).unwrap();
    let point = |z: f32, vertex| PathPoint {
        position: [0.0, 0.0, z],
        vertex,
        entry,
    };
    let d = DetailPath {
        points: vec![point(0.0, 1), point(1.0, 2), point(5.0, 3), point(6.0, 4)],
        current: 0,
        extension: 0,
    };
    assert_eq!(d.location(2.0), Some(([0.0, 0.0, 5.0], 3)));
    assert_eq!(d.location(10.0), Some(([0.0, 0.0, 6.0], 4)));
    let d = DetailPath { current: 3, ..d };
    assert_eq!(d.location(2.0), None);
}

#[test]
fn bone_angles() {
    // 6.5: u = −Δ·sₕ, v = −p·sₚ, p the recorded pitch.
    let mut m = Movement::default();
    m.head.heading = 0.4;
    m.head.pitch = 0.9;
    m.recorded_pitch = 0.2;
    m.sight_a = Some(false);
    assert_eq!(m.bone_angles((0.0, 0.0)), [(-0.2, -0.2), (-0.1, 0.0)]);
    m.sight_a = Some(true);
    assert_eq!(m.bone_angles((0.0, 0.0)), [(0.0, 0.0), (-0.2, -0.1)]);
    m.sight_a = None;
    assert_eq!(m.bone_angles((0.0, 0.0)), [(0.0, 0.0), (-0.2, -0.1)]);
    // Δ normalised.
    m.body.heading = -3.0;
    m.head.heading = 3.0;
    let delta = 6.0 - TAU;
    assert!((m.bone_angles((0.0, 0.0))[1].0 + 0.5 * delta).abs() < 1e-5);
}

/// 6.5: the extra heading and pitch from the stalker's aiming add to the
/// head's heading and the recorded pitch before the shares are taken.
#[test]
fn bone_angles_add_the_aiming_extra() {
    let mut m = Movement::default();
    m.head.heading = 0.5;
    m.recorded_pitch = 0.25;
    m.sight_a = Some(false);
    let angles = m.bone_angles((0.25, 0.125));
    assert_eq!(angles, [(-0.375, -0.375), (-0.1875, 0.0)]);
}

/// The model's +z axis through the spine's, the shoulder's and the head's
/// turns, each multiplying on the right (6.5, along the chain, the bones'
/// animated rotations the identity): its heading and pitch in the
/// conventions' terms.
fn through_the_chain(m: &Movement) -> (f32, f32) {
    let [(hu, hv), (u, v)] = m.bone_angles((0.0, 0.0));
    let mut t = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    turn_bone(&mut t, u, v);
    turn_bone(&mut t, u, v);
    turn_bone(&mut t, hu, hv);
    let z = [t[2][0], t[2][1], t[2][2]];
    (heading(z[0], z[2]), pitch(z))
}

#[test]
fn the_bone_turns_worked_example() {
    // 6.5: Δ = 0.6, p = 0.3.
    let mut m = Movement::default();
    m.head.heading = 0.6;
    m.recorded_pitch = 0.3;
    m.sight_a = Some(false);
    let (h, p) = through_the_chain(&m);
    assert!(
        (h - 0.6131).abs() < 1e-4 && (p - 0.2862).abs() < 1e-4,
        "{h} {p}"
    );
    m.sight_a = Some(true);
    let (h, p) = through_the_chain(&m);
    assert!(
        (h - 0.6102).abs() < 1e-4 && (p - 0.2931).abs() < 1e-4,
        "{h} {p}"
    );
}

#[test]
fn a_bone_turn_keeps_its_position() {
    // 6.5: rows 0 – 2 times X(v) · Y(u); row 3 kept, column 3 (0, 0, 0, 1).
    let mut t = [
        [0.0, 1.0, 0.0, 0.5],
        [-1.0, 0.0, 0.0, 0.5],
        [0.0, 0.0, 1.0, 0.5],
        [1.0, 2.0, 3.0, 1.0],
    ];
    turn_bone(&mut t, 0.0, FRAC_PI_2);
    let want = [
        [0.0, 0.0, -1.0, 0.0],
        [-1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [1.0, 2.0, 3.0, 1.0],
    ];
    for r in 0..4 {
        for c in 0..4 {
            assert!((t[r][c] - want[r][c]).abs() < 1e-6, "{t:?}");
        }
    }
    // A positive u turns +z to heading −u, toward −x.
    let mut t = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    turn_bone(&mut t, 0.5, 0.0);
    assert!((heading(t[2][0], t[2][2]) + 0.5).abs() < 1e-6);
}

#[test]
fn the_recorded_pitch() {
    // 6.5: taken at the server time less 50 ms.
    let mut m = Movement::default();
    // No record: as it was.
    m.take_recorded_pitch(1000);
    assert_eq!(m.recorded_pitch, 0.0);
    // One record: its pitch, whatever its time.
    m.head.pitch = 0.4;
    m.record(1000);
    m.take_recorded_pitch(1000);
    assert_eq!(m.recorded_pitch, 0.4);
    // Between two records: interpolated.
    m.head.pitch = 0.8;
    m.record(1100);
    m.take_recorded_pitch(1100);
    assert!(
        (m.recorded_pitch - 0.6).abs() < 1e-6,
        "{}",
        m.recorded_pitch
    );
    // The newest older than now less 50 ms: its pitch.
    m.take_recorded_pitch(1200);
    assert_eq!(m.recorded_pitch, 0.8);
    // All records newer than the time taken: as it was.
    let mut m = Movement {
        recorded_pitch: 0.1,
        ..Movement::default()
    };
    m.record(1000);
    m.record(1100);
    m.take_recorded_pitch(1020);
    assert_eq!(m.recorded_pitch, 0.1);
    // Across ±π: the difference by one 2π step.
    let mut m = Movement::default();
    m.head.pitch = 3.0;
    m.record(1000);
    m.head.pitch = -3.0;
    m.record(1100);
    m.take_recorded_pitch(1100);
    let d = -6.0 + TAU;
    assert!(
        (m.recorded_pitch - (3.0 + 0.5 * d)).abs() < 1e-5,
        "{}",
        m.recorded_pitch
    );
    // Equal times: fraction 1; the last enclosing pair counts.
    let mut m = Movement::default();
    m.head.pitch = 0.2;
    m.record(1000);
    m.head.pitch = 0.5;
    m.record(1000);
    m.take_recorded_pitch(1050);
    assert_eq!(m.recorded_pitch, 0.5);
}

/// A free walker on a path whose first point is a stand point (a newly
/// set path, current from point 0), its body at heading `h` (the
/// segment's heading is 0): its speed.
fn at_stand_point(m: &mut Movement, h: f32) -> f32 {
    let table = config().table;
    let point = |z: f32, code| PathPoint {
        position: [0.0, 0.0, z],
        vertex: 0,
        entry: table.entry(code).unwrap(),
    };
    m.working.movement_type = WALK;
    m.state = STATE_FOLLOW;
    m.detail = Some(DetailPath {
        points: vec![
            point(0.0, 0x89),
            point(1.0, 0x8000_008a),
            point(2.0, 0x8000_008a),
        ],
        current: 0,
        extension: 0,
    });
    m.body.heading = h;
    m.current_states(&config());
    m.speed
}

#[test]
fn a_stand_point_is_new_until_left() {
    // 3.4: in free, a new stand point is kept while the body turns.
    let mut m = Movement::default();
    m.working.mental_state = FREE;
    assert_eq!(at_stand_point(&mut m, 1.0), 0.0);
    assert_eq!(m.remembered_point, None);
    // Aligned, it walks on, and the index is remembered.
    assert_eq!(at_stand_point(&mut m, 0.0), 1.1);
    assert_eq!(m.remembered_point, Some(0));
    // Turned away again on a newly set path whose current point has that
    // index, the point is not new.
    assert_eq!(at_stand_point(&mut m, 1.0), 1.1);
    // Another current point clears the memory.
    m.detail.as_mut().unwrap().current = 1;
    m.current_states(&config());
    assert_eq!(m.remembered_point, None);
    assert_eq!(at_stand_point(&mut m, 1.0), 0.0);
    // In danger the next entry is used at once, and the index remembered.
    m.working.mental_state = DANGER;
    assert_eq!(at_stand_point(&mut m, 1.0), 1.1);
    assert_eq!(m.remembered_point, Some(0));
    m.working.mental_state = FREE;
    assert_eq!(at_stand_point(&mut m, 1.0), 1.1);
    // The memory is tested before the movement type: told to stand on the
    // same current point it stays, without a path it is cleared.
    m.working.movement_type = STAND;
    m.current_states(&config());
    assert_eq!(m.remembered_point, Some(0));
    m.detail = None;
    m.current_states(&config());
    assert_eq!(m.remembered_point, None);
}

#[test]
fn an_end_without_a_direction_adds_no_stand_point() {
    // 5.1, 5.4: the end's speed-0 arrival entry has code 0xffffffff and a
    // turning circle of radius 0, so its arc adds no point: the path ends
    // at the straight piece's end, with the fastest allowed entry's code.
    let level = Level::new();
    let m = Movement::default();
    let (start, end) = (position(5, 5), position(12, 20));
    let points = build(&level.ground(), &walker(&m, start, end, None)).expect("a detail path");
    assert!(points.iter().all(|p| p.entry.code != 0xffff_ffff));
    let last = points.last().unwrap();
    assert_eq!(last.entry.code, 0x8000_008a);
    assert_eq!((last.position[0], last.position[2]), (end[0], end[2]));
}

#[test]
fn arcs_start_and_end_at_their_states() {
    // 5.4: the first arc's samples start at the departure position, the
    // second arc's (added in reverse) end at the arrival position, with
    // the arrival entry's code.
    let level = Level::new();
    let mut m = Movement::default();
    m.spawn(PI / 2.0);
    let (start, end) = (position(5, 5), position(12, 20));
    let b = walker(&m, start, end, Some([-1.0, 0.0]));
    let points = build(&level.ground(), &b).expect("a detail path");
    assert_eq!(points[0].position, start);
    let last = points.last().unwrap();
    assert_eq!((last.position[0], last.position[2]), (end[0], end[2]));
    assert!(b.candidates.iter().any(|e| e.code == last.entry.code));
}

/// A patrol path `name` through grid cells `cells` (their positions and
/// vertices; flags `flags`), linked by `links` of weight 1.
fn patrol_path(
    name: &str,
    cells: &[(u32, u32)],
    flags: &[u32],
    links: &[(u32, u32)],
) -> PatrolPath {
    PatrolPath {
        name: name.into(),
        points: (cells.iter().zip(flags))
            .enumerate()
            .map(|(i, (&(c, r), &flags))| PatrolPoint {
                name: format!("{name}_{i}"),
                position: position(c, r),
                flags,
                level_vertex: vertex(c, r),
                game_vertex: 0,
            })
            .collect(),
        links: (links.iter())
            .map(|&(from, to)| PathLink {
                from,
                to,
                weight: 1.0,
            })
            .collect(),
    }
}

/// What a run of updates met: the callbacks and the fatal error.
#[derive(Debug, Default)]
struct Met {
    in_point: Vec<(u32, [f32; 3])>,
    extrapolate: Vec<u32>,
    fatal: Option<String>,
}

/// `updates` updates of a walker from `start` (every 100 ms, frames every
/// 20 ms), each stopping callback answered as the stalker binder does
/// (character-paths.md 7: extrapolate on a point without flags); it ends
/// early when `done` holds. What it met and where it ended.
fn patrol_run(
    level: &mut Level,
    m: &mut Movement,
    request: &mut Request,
    patrol: &mut PatrolState,
    start: (u32, u32),
    updates: usize,
    done: impl Fn(&Movement, &Met) -> bool,
) -> (Met, [f32; 3]) {
    let config = config();
    let mut met = Met::default();
    let mut at = Situation {
        position: position(start.0, start.1),
        level_vertex: vertex(start.0, start.1),
        enabled: true,
        outdated: false,
        extrapolate_length: DEFAULT_EXTRAPOLATE_LENGTH,
    };
    for _ in 0..updates {
        let mut pending = m.update(&config, request, at, level, patrol);
        while let Some(p) = pending {
            match p {
                Pending::InPoint(i) => met.in_point.push((i, at.position)),
                Pending::Extrapolate(i) => {
                    met.extrapolate.push(i);
                    let name = patrol.name.clone().unwrap();
                    let path = level.patrol_path(&name).unwrap();
                    m.answer_extrapolate(path.points[i as usize].flags == 0);
                }
                Pending::Fatal(message) => {
                    met.fatal = Some(message);
                    return (met, at.position);
                }
            }
            pending = m.resume(&config, at, level, patrol);
        }
        for _ in 0..5 {
            if let Some(p) = m
                .frame(&config, 0.02, at.position, true, true, None)
                .position()
            {
                at.position = p;
                at.level_vertex = level.level_vertex_of(p).unwrap();
            }
        }
        if done(m, &met) {
            break;
        }
    }
    (met, at.position)
}

fn walking_free(path_type: i32) -> Request {
    Request {
        body_state: STANDING,
        movement_type: WALK,
        mental_state: FREE,
        path_type,
        ..Request::default()
    }
}

fn indices(met: &Met) -> Vec<u32> {
    met.in_point.iter().map(|p| p.0).collect()
}

#[test]
fn a_walker_walks_its_patrol_path_round() {
    // character-paths.md 6.4, 6.5, 8: `move_mgr`'s setting (nearest start,
    // continue route, random), a loop of three points; the middle one has
    // flags, so its path is not extrapolated.
    let mut level = Level::new();
    level.patrol_paths.push(patrol_path(
        "walk",
        &[(5, 10), (15, 10), (15, 20)],
        &[0, 1, 0],
        &[(0, 1), (1, 2), (2, 0)],
    ));
    let mut m = Movement::default();
    let mut request = walking_free(PATROL_PATH);
    let mut patrol = PatrolState {
        name: Some(b"walk".to_vec()),
        start_type: patrol::NEAREST,
        route_type: 1,
        random: true,
        ..PatrolState::default()
    };
    let (met, _) = patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (6, 5),
        3000,
        |_, met| met.in_point.len() >= 5,
    );
    assert_eq!(met.fatal, None);
    assert!(level.log.is_empty(), "{:?}", level.log);
    // The nearest point first, then round the loop by the links.
    let order = indices(&met);
    assert!(order.len() >= 5, "{order:?}");
    assert_eq!(order[..5], [0, 1, 2, 0, 1]);
    // Each point reached where it lies (the walk ends on the last point
    // before the extension).
    for (i, at) in &met.in_point {
        let p = level.patrol_paths[0].points[*i as usize].position;
        assert!(xz_distance(*at, p) < 0.05, "point {i}: {at:?}");
    }
    // One extrapolate question per detail path built, for the current
    // point.
    assert_eq!(met.extrapolate[..3], [0, 1, 2]);
    assert!(!m.path_completed(), "a continuing route never finishes");
}

#[test]
fn an_extrapolated_path_ends_before_its_extension() {
    // stalker-movement.md 5.4: the extension past the last point; the path
    // counts as finished at the last point before it.
    let mut level = Level::new();
    level
        .patrol_paths
        .push(patrol_path("walk", &[(5, 15), (5, 25)], &[0, 0], &[(0, 1)]));
    let mut m = Movement::default();
    let mut request = walking_free(PATROL_PATH);
    let mut patrol = PatrolState {
        name: Some(b"walk".to_vec()),
        ..PatrolState::default()
    };
    patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (5, 5),
        2,
        |_, _| false,
    );
    assert_eq!(m.state, STATE_FOLLOW);
    let d = m.detail.as_ref().unwrap();
    assert_eq!(d.extension, 1);
    assert_eq!(d.end(), d.points.len() - 2);
    let (end, extension) = (d.points[d.end()], *d.points.last().unwrap());
    assert!(xz_distance(end.position, position(5, 15)) < 1e-3);
    assert!((xz_distance(end.position, extension.position) - 8.0).abs() < 1e-3);
    // The body's drive sees the path up to its end.
    assert_eq!(m.aim().unwrap().points.len(), d.points.len() - 1);
}

#[test]
fn a_stop_route_finishes_at_its_last_point() {
    // 6.5 step 3: with no next point and `patrol.stop`, the path is
    // finished: `path_completed()`.
    let mut level = Level::new();
    level.patrol_paths.push(patrol_path(
        "walk",
        &[(5, 10), (10, 10)],
        &[0, 0],
        &[(0, 1)],
    ));
    let mut m = Movement::default();
    let mut request = walking_free(PATROL_PATH);
    let mut patrol = PatrolState {
        name: Some(b"walk".to_vec()),
        start_type: patrol::START,
        route_type: patrol::STOP,
        ..PatrolState::default()
    };
    let (met, end) = patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (5, 5),
        2000,
        |m, _| m.path_completed(),
    );
    assert!(m.path_completed());
    assert!(patrol.finished);
    assert_eq!(indices(&met), [0, 1]);
    assert!(xz_distance(end, position(10, 10)) < 0.05, "{end:?}");
    // A patrol path out of date starts again.
    patrol.outdated = true;
    patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (10, 10),
        1,
        |_, _| false,
    );
    assert!(!patrol.finished);
    assert_eq!(patrol.current, 0);
}

#[test]
fn a_walker_on_its_start_point_has_reached_it() {
    // 6.5: within 0.1 m of the start point on each axis it counts as
    // reached at once, and the next point is chosen.
    let mut level = Level::new();
    level.patrol_paths.push(patrol_path(
        "walk",
        &[(5, 5), (5, 10)],
        &[0, 0],
        &[(0, 1), (1, 0)],
    ));
    let mut m = Movement::default();
    let mut request = walking_free(PATROL_PATH);
    let mut patrol = PatrolState {
        name: Some(b"walk".to_vec()),
        route_type: 1,
        ..PatrolState::default()
    };
    let (met, _) = patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (5, 5),
        1,
        |_, _| false,
    );
    assert_eq!(indices(&met), [0]);
    assert_eq!((patrol.previous, patrol.current), (0, 1));
    assert_eq!(m.state, STATE_TAKE);
}

#[test]
fn start_points() {
    // 6.5's table.
    use patrol::Start::{Point, Unestablished};
    let mut level = Level::new();
    let path = patrol_path(
        "p",
        &[(0, 0), (9, 9), (3, 3), (6, 6)],
        &[0; 4],
        &[(3, 2), (3, 1)],
    );
    let start = |state: &PatrolState, level: &mut Level, at: (u32, u32)| {
        patrol::start_point(state, &path, position(at.0, at.1), level)
    };
    let mut state = PatrolState::default();
    assert_eq!(start(&state, &mut level, (9, 9)), Point(0));
    state.start_type = patrol::HIGHEST;
    assert_eq!(start(&state, &mut level, (0, 0)), Point(3));
    state.start_type = patrol::NEAREST;
    assert_eq!(start(&state, &mut level, (6, 5)), Point(3));
    // The nearest whose position is accessible.
    level.inaccessible.push(position(6, 6));
    assert_eq!(start(&state, &mut level, (6, 5)), Point(2));
    level.inaccessible.clear();
    state.start_type = patrol::CUSTOM;
    assert_eq!(start(&state, &mut level, (0, 0)), Unestablished);
    state.start = 2;
    assert_eq!(start(&state, &mut level, (0, 0)), Point(2));
    // Next: the point after the previous one; after the last, a link of
    // it; without a previous point, the nearest.
    state.start_type = patrol::NEXT;
    state.previous = 0;
    assert_eq!(start(&state, &mut level, (0, 0)), Point(1));
    state.previous = 3;
    assert_eq!(start(&state, &mut level, (0, 0)), Point(2));
    state.previous = -1;
    assert_eq!(start(&state, &mut level, (9, 8)), Point(1));
}

#[test]
fn the_next_point_by_weights() {
    // 6.5 step 2: with the random flag, r = draw · (sum of weights) /
    // 32,767 and the first candidate whose running sum reaches r; the
    // previous point is no candidate.
    let mut level = Level::new();
    let mut path = patrol_path(
        "p",
        &[(0, 0), (1, 1), (2, 2), (3, 3)],
        &[0; 4],
        &[(0, 1), (0, 2), (0, 3)],
    );
    path.links[1].weight = 2.0;
    let fresh = PatrolState {
        random: true,
        route_type: patrol::STOP,
        current: 0,
        previous: 1,
        ..PatrolState::default()
    };
    // Candidates 2 (weight 2) and 3 (weight 1): r = draw · 3 / 32,767.
    let mut state = fresh.clone();
    level.draws = vec![30_000];
    patrol::advance(&mut state, &path, 0, &mut level);
    assert_eq!((state.previous, state.current), (0, 3));
    let mut state = fresh.clone();
    level.draws = vec![20_000];
    patrol::advance(&mut state, &path, 0, &mut level);
    assert_eq!(state.current, 2);
    // Without the flag, the first candidate.
    let mut state = PatrolState {
        random: false,
        ..fresh
    };
    patrol::advance(&mut state, &path, 0, &mut level);
    assert_eq!(state.current, 2);
    // Only the previous point linked: `patrol.continue` goes back, stop
    // finishes.
    let back = patrol_path("b", &[(0, 0), (1, 1)], &[0; 2], &[(1, 0)]);
    let mut state = PatrolState {
        current: 1,
        previous: 0,
        route_type: 1,
        ..PatrolState::default()
    };
    patrol::advance(&mut state, &back, 1, &mut level);
    assert_eq!(
        (state.previous, state.current, state.finished),
        (1, 0, false)
    );
    let mut state = PatrolState {
        current: 1,
        previous: 0,
        route_type: patrol::STOP,
        ..PatrolState::default()
    };
    patrol::advance(&mut state, &back, 1, &mut level);
    assert_eq!((state.current, state.finished), (1, true));
}

#[test]
fn no_accessible_patrol_point_is_fatal() {
    // 6.5: the restriction lines, then the fatal error.
    let mut level = Level::new();
    level
        .patrol_paths
        .push(patrol_path("walk", &[(5, 10)], &[0], &[]));
    level.inaccessible.push(position(5, 10));
    let mut m = Movement::default();
    let mut request = walking_free(PATROL_PATH);
    let mut patrol = PatrolState {
        name: Some(b"walk".to_vec()),
        start_type: patrol::NEAREST,
        ..PatrolState::default()
    };
    let (met, _) = patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (5, 5),
        1,
        |_, _| false,
    );
    assert_eq!(
        met.fatal.as_deref(),
        Some("any vertex in patrol path [walk] in inaccessible for object [walker]")
    );
    assert_eq!(level.log.len(), 4);
    assert_eq!(level.log[0], "DEFAULT OUT RESTRICTIONS :");
}

#[test]
fn a_walker_follows_its_game_path() {
    // character-paths.md 6.2: the game path's vertices one by one, each a
    // level stretch toward its level vertex, extrapolated; done, state 8.
    let mut level = Level::new();
    let on = |c: u32, r: u32| GameVertex {
        level_vertex: vertex(c, r),
        on_level: true,
    };
    level.game_vertices = vec![on(5, 5), on(5, 15), on(12, 15)];
    level.game_path = Some(vec![0, 1, 2]);
    let mut patrol = PatrolState::default();
    let mut m = Movement::default();
    let mut request = Request {
        dest_game_vertex: Some(2),
        ..walking_free(GAME_PATH)
    };
    let (met, end) = patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (5, 5),
        2000,
        |m, _| m.path_completed(),
    );
    assert!(met.in_point.is_empty() && met.extrapolate.is_empty());
    assert!(m.path_completed(), "state {}", m.state);
    assert!(xz_distance(end, position(12, 15)) < 0.05, "{end:?}");
    assert_eq!(m.game_path.as_ref().unwrap().1, 2);
    assert_eq!(m.detail.as_ref().unwrap().extension, 1);
    // Without a destination nothing is built.
    let mut m = Movement::default();
    let mut request = walking_free(GAME_PATH);
    patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (5, 5),
        2,
        |_, _| false,
    );
    assert_eq!(
        (m.state, m.detail.is_none()),
        (STATE_GAME_DESTINATION, true)
    );
    // A vertex on another level ends the building: state 9.
    level.game_vertices[1].on_level = false;
    let mut m = Movement::default();
    let mut request = Request {
        dest_game_vertex: Some(2),
        ..walking_free(GAME_PATH)
    };
    patrol_run(
        &mut level,
        &mut m,
        &mut request,
        &mut patrol,
        (5, 5),
        2,
        |_, _| false,
    );
    assert_eq!(m.state, STATE_OTHER_LEVEL);
}
