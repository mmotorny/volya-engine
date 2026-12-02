// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! U 7 on lists of our own: two cycles, a five-section effect like the
//! spec's worked example and a one-section effect.

use super::*;

const SECTION: &str = "ambient = 0\nhemi_color = 0\nsun_color = 0\nsun_dir = 0\nfog_color = 0\n\
    fog_distance = 0\nfog_density = 0\nfar_plane = 100\nsky_texture = s\nsky_color = 0\n\
    clouds_texture = c\nclouds_color = 0\nflares =\nthunderbolt =\n";

fn source() -> String {
    let mut text = String::from(
        "[weathers]\nday = sect_day\nrain = sect_rain\n\
         [weather_effects]\nsurge = sect_surge\none = sect_one\n\
         [sect_day]\n06:00:00 = w6\n00:00:00 = w0\n12:00:00 = w12\n18:00:00 = w18\n\
         [sect_rain]\n00:00:00 = r0\n12:00:00 = r12\n\
         [sect_surge]\n00:01:00 = v1\n00:02:00 = v2\n00:03:00 = v3\n00:04:00 = v2\n\
         00:05:00 = v1\n\
         [sect_one]\n00:01:00 = v1\n",
    );
    for (name, rain) in [
        ("w0", 0.0),
        ("w6", 0.1),
        ("w12", 0.2),
        ("w18", 0.3),
        ("r0", 0.4),
        ("r12", 0.5),
        ("v1", 0.6),
        ("v2", 0.7),
        ("v3", 0.8),
    ] {
        text.push_str(&format!("[{name}]\n{SECTION}rain_density = {rain}\n"));
    }
    text
}

fn config(text: &str) -> Config {
    volya_engine_formats::ltx::parse(text.as_bytes()).unwrap()
}

const H: f32 = 3600.0;

fn names(w: &Weathers) -> (&str, &str, f32) {
    let (a, b, t) = w.bracket();
    (a.name.as_str(), b.name.as_str(), t)
}

#[test]
fn reads_every_list_once_and_brackets_the_start() {
    let w = Weathers::new(&config(&source()), "day", 5.5 * H, 10.0).unwrap();
    // v1 and v2 appear twice in the effect, read once.
    assert_eq!(w.sections.len(), 9);
    assert_eq!(names(&w), ("w0", "w6", 5.5 / 6.0));
    assert_eq!((w.name(), w.playing()), ("day", false));
    // Ordered by their times.
    let times: Vec<f32> = w.current().sections.iter().map(|k| k.time).collect();
    assert_eq!(times, [0.0, 6.0 * H, 12.0 * H, 18.0 * H]);
    // Not a cycle: fatal at the start (ours); a time key past 23:59:59 is a
    // failed assertion.
    assert!(Weathers::new(&config(&source()), "surge", 0.0, 10.0).is_err());
    let late = config(&source().replace("18:00:00", "24:00:00"));
    let err = Weathers::new(&late, "day", 0.0, 10.0).unwrap_err();
    assert!(err.to_string().contains("Incorrect weather time"), "{err}");
}

#[test]
fn each_frame_moves_the_pair_past_b() {
    let mut w = Weathers::new(&config(&source()), "day", 5.5 * H, 10.0).unwrap();
    w.frame(6.0 * H, 10.0);
    assert_eq!(names(&w), ("w6", "w12", 0.0));
    w.frame(23.0 * H, 10.0);
    // One change a frame: A the old B, B the first after τ (the first of
    // the list when none is).
    assert_eq!(names(&w).0, "w12");
    assert_eq!(names(&w).1, "w0");
    w.frame(1.0 * H, 10.0);
    assert_eq!(names(&w), ("w0", "w6", 1.0 / 6.0));
}

#[test]
fn set_weather_takes_over_now_or_at_the_next_change() {
    let mut w = Weathers::new(&config(&source()), "day", 5.5 * H, 10.0).unwrap();
    assert!(!w.set_weather("snow", true), "not a cycle: nothing changes");
    assert_eq!(names(&w).0, "w0");
    assert!(w.set_weather("rain", false));
    assert_eq!(w.name(), "rain");
    assert_eq!(names(&w).0, "w0", "the pair stays");
    w.frame(6.5 * H, 10.0);
    // The old B blends to the new cycle's next section.
    assert_eq!(names(&w), ("w6", "r12", 0.5 / 6.0));
    assert!(w.set_weather("day", true));
    assert_eq!(names(&w), ("w6", "w12", 0.5 / 6.0));
    assert_eq!(w.set_weather_name(), "day");
}

/// The spec's worked example (U 7.2): `surge_day` at factor 10.
#[test]
fn an_effect_blends_in_plays_and_returns() {
    let mut w = Weathers::new(&config(&source()), "day", 5.5 * H, 10.0).unwrap();
    let tau = 5.5 * H;
    let before = names(&w).2;
    w.set_weather_fx("surge").unwrap();
    assert_eq!((w.name(), w.playing()), ("surge", true));
    let at: Vec<(f32, &str)> = (w.current().sections.iter())
        .map(|k| (k.time, w.sections[k.section].name.as_str()))
        .collect();
    // d = 50 s; section 0 at τ − (d · 6 h / 0.5 h − d) = τ − 550.
    assert_eq!(
        at,
        [
            (tau - 550.0, "w0"),
            (tau + 50.0, "w6"),
            (tau + 230.0, "v3"),
            (tau + 290.0, "v2"),
            (tau + 340.0, "w6"),
        ]
    );
    assert_eq!(w.remaining(), 340.0);
    let (a, b, t) = names(&w);
    assert_eq!((a, b), ("w0", "w6"));
    assert!((t - before).abs() < 1e-6, "the present mix: {t} {before}");
    assert_eq!(w.set_weather_fx("surge"), Err(EffectRefused::Playing));
    // Without `now`, only the set weather changes while it plays.
    assert!(w.set_weather("rain", false));
    assert_eq!(w.name(), "surge");
    assert!(w.set_weather("day", false));

    w.frame(tau + 50.0, 10.0);
    assert_eq!(names(&w), ("w6", "v3", 0.0));
    assert_eq!(w.remaining(), 290.0);
    w.frame(tau + 260.0, 10.0);
    w.frame(tau + 300.0, 10.0);
    assert_eq!((names(&w).0, names(&w).1), ("v2", "w6"));
    // The remaining time runs out: back to the set weather, A, B = X₀, X₁.
    w.frame(tau + 340.0, 10.0);
    assert_eq!((w.name(), w.playing()), ("day", false));
    assert_eq!(names(&w).1, "w6");
}

#[test]
fn now_stops_an_effect_and_unknown_effects_are_refused() {
    let mut w = Weathers::new(&config(&source()), "day", 5.5 * H, 10.0).unwrap();
    assert_eq!(w.set_weather_fx("none"), Err(EffectRefused::Unknown));
    assert_eq!(w.set_weather_fx("one"), Err(EffectRefused::TooFew));
    w.set_weather_fx("surge").unwrap();
    assert!(w.set_weather("rain", true));
    assert_eq!((w.name(), w.playing()), ("rain", false));
    assert_eq!(names(&w), ("r0", "r12", 5.5 / 12.0));
    // A second start reads the effect's own times again.
    w.set_weather_fx("surge").unwrap();
    let times: Vec<f32> = w.current().sections.iter().map(|k| k.time).collect();
    assert_eq!(times[2], 5.5 * H + 230.0);
}
