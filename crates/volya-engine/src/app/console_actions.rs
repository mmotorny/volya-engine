// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The console's actions that are the game's (console-scope.md section 6,
//! the specifications its column *Spec* names): whoever executes a line (a
//! bound key, a typed line) leaves its action with the console
//! ([`Exec::Action`](crate::core::console::Exec::Action)), and the update
//! runs them in order once the frame's phase has run
//! ([`App::run_console_actions`]).

use std::io;

use crate::audio::AudioOut;
use crate::core::console::{ActionLine, DIFFICULTIES};
use crate::core::diagnostics;
use crate::core::input::Input;
use crate::custom_statics;
use crate::saved_games::{FORBIDDEN, quick_save_name, save_path};
use crate::scripts::SERVER_OPTIONS;
use crate::title_menu::TitleMenu;
use volya_engine_formats::cp1251;
use volya_engine_formats::sav;

use super::{App, NewGame, Phase, display_mode_request, supersample, video_mode};

/// The multiplayer actions (console-scope.md section 6, specs 9b and 9c).
const MULTIPLAYER: &[&str] = &[
    "beclient",
    "beserver",
    "chat",
    "cl_voteno",
    "cl_votestart",
    "cl_voteyes",
    "g_kill",
    "g_restart",
    "g_restart_fast",
    "g_swapteams",
    "get_server_address",
    "net_cl_clearstats",
    "net_cl_resync",
    "net_compressor_status",
    "net_sv_clearstats",
    "ra",
    "sv_addmap",
    "sv_banplayer",
    "sv_banplayer_ip",
    "sv_changegametype",
    "sv_changelevel",
    "sv_changelevelgametype",
    "sv_dump_online_statistics",
    "sv_listmaps",
    "sv_listplayers",
    "sv_listplayers_banned",
    "sv_kick",
    "sv_nextanomalyset",
    "sv_nextmap",
    "sv_prevmap",
    "sv_return_to_base",
    "sv_setenvtime",
    "sv_setweather",
    "sv_startteammoney",
    "sv_statistic_save",
    "sv_status",
    "sv_unbanplayer_ip",
    "sv_votestop",
];

/// sav.md 1.4 step 4: the original's writer copies save `name` into
/// 520-byte buffers, appending `.sav` and prefixing the saved-games
/// folder's full path `folder` with size-checked string functions, which
/// fail when the name's length `L` in bytes is 258 or more, or `L` + 4 >
/// 519 − 2·`P`, `P` the folder's length (with its final `\`). The name's
/// bytes are its characters' in the game's code page.
fn name_too_long(name: &str, folder: &str) -> bool {
    let bytes = |t: &str| cp1251::encode(t).map_or(t.len(), |b| b.len()) as i64;
    let (l, p) = (bytes(name), bytes(folder));
    l >= 258 || l + 4 > 519 - 2 * p
}

/// The fatal error of save `name` that the engine cannot build for
/// `reason` (a state no spec describes yet, or an engine bug): a Volya
/// Engine case the original lacks, made fatal as the original's failures
/// building a save's body are (sav.md 1.4 step 5), so it can't go
/// unnoticed.
pub(super) fn cannot_build(name: &str, reason: &io::Error) -> String {
    format!("Cannot build the saved game '{name}': {reason}")
}

/// What `start`'s argument asks for (steering-the-original.md 3.2).
#[derive(Debug, PartialEq, Eq)]
enum Start<'a> {
    /// `all/single/alife/new`: the New Game.
    NewGame,
    /// `<save>/single/alife/load`: the save's name (sav.md 11.2).
    Load(&'a str),
    /// No client options and no `single`: the line is logged.
    NoClient,
    /// Any other form (TODO(#657): unspecified; #658: multiplayer).
    Other,
}

/// The text between `<word>(` and the next `)`, empty without one.
fn options<'a>(argument: &'a str, word: &str) -> &'a str {
    let Some(at) = argument.find(&format!("{word}(")) else {
        return "";
    };
    let rest = &argument[at + word.len() + 1..];
    rest.find(')').map_or(rest, |end| &rest[..end])
}

/// Steering-the-original.md 3.2: the server's options are `/`-separated
/// fields; without client options a single-player server's become
/// `localhost`.
fn start(argument: &str) -> Start<'_> {
    let server = options(argument, "server");
    let client = options(argument, "client");
    let fields: Vec<&str> = server.split('/').collect();
    let single = fields.contains(&"single");
    if client.is_empty() && !single {
        return Start::NoClient;
    }
    if single && fields.contains(&"alife") {
        if fields.contains(&"new") && fields[0] == "all" {
            return Start::NewGame;
        }
        if fields.contains(&"load") {
            return Start::Load(fields[0]);
        }
    }
    Start::Other
}

impl App {
    /// Runs the actions the console's lines left this frame
    /// ([`crate::core::console::Console::take_actions`]), in order. Lines
    /// typed in the console window, once there is one (#631), reach them
    /// the same way: entered with
    /// [`Console::enter`](crate::core::console::Console::enter), their
    /// actions run here.
    pub(super) fn run_console_actions(&mut self, input: &Input, audio: &mut dyn AudioOut) {
        let lines = self.services.console_mut().take_actions();
        for line in lines {
            // A fatal error or a quit ends what the frame still had to run.
            if self.failed.is_some() || self.quit {
                return;
            }
            self.run_action(&line, input, audio);
        }
    }

    fn run_action(&mut self, line: &ActionLine, input: &Input, audio: &mut dyn AudioOut) {
        let argument = line.argument.as_str();
        match line.name {
            // Steering-the-original.md section 7: the game is left, then
            // the program ends, as the menu's quit does: a normal exit
            // (console-log.md 3.3, console-diagnostics.md 2.5,
            // options-screens.md 12.3).
            "quit" => {
                self.device_destroyed();
                self.services.console_mut().log_mut().save();
                self.save = Some(self.services.console().save());
                self.quit = true;
            }
            // Section 7: only the game is left.
            "disconnect" => self.disconnect(input, audio),
            // Save-load-screens.md section 2: alone it toggles, `on` or
            // `1` opens, `off` or `0` closes, anything else opens.
            "main_menu" => {
                let open = match argument {
                    "" => None,
                    "off" | "0" => Some(false),
                    _ => Some(true),
                };
                self.main_menu(open, input, audio);
            }
            "start" => match start(argument) {
                Start::NewGame => self.start_new_game(input, audio),
                Start::NoClient => self.services.console_mut().log_mut().message(&format!(
                    "! Can't start game without client. Arguments: '{argument}'."
                )),
                Start::Load(name) => {
                    let name = name.to_owned();
                    self.start_load(&name, input, audio);
                }
                // TODO(#657, #658): the other forms.
                Start::Other => {}
            },
            // Options-screens.md 12.3: no name, the user configuration file.
            // TODO(#655): the other names.
            "cfg_save" if config_name(argument) == "user.ltx" => {
                self.save = Some(self.services.console().save());
            }
            // TODO(#655): a named configuration file.
            "cfg_save" | "cfg_load" => {}
            "vid_restart" => self.video_restart(),
            // Sound-positional.md section 2: the next sound frame restarts
            // the sound system with `snd_targets`.
            "snd_restart" => self.sound_voices_set = false,
            "save" => self.save_game(argument),
            "load" => self.load_save(argument, input, audio),
            // Steering-the-original.md 3.2.1: a name is remembered (the
            // console said so otherwise); a game running loads it with
            // `load`, else the server starts from it.
            "load_last_save" => {
                let Some(name) = self.services.console().last_save().map(str::to_owned) else {
                    return;
                };
                if matches!(self.phase, Some(Phase::Level { .. })) {
                    self.load_save(&name, input, audio);
                } else {
                    self.start_load(&name, input, audio);
                }
            }
            // TODO(#660).
            "screenshot" => {}
            // TODO(#659).
            "demo_play" | "demo_record" | "demo_record_take_point" | "demo_record_clear_points" => {
            }
            // Console-misc-settings.md 8: the original's patch service is
            // not reachable from the web build, so the query is never sent.
            "check_for_updates" => self
                .services
                .console_mut()
                .log_mut()
                .message("! Unable to send query for patch!"),
            // TODO(#658).
            name if MULTIPLAYER.contains(&name) => {}
            name => tracing::warn!(name, "console action without a handler"),
        }
    }

    /// `disconnect` (steering-the-original.md 7): the game ends; with no
    /// level the title screen's menu opens. Without a game it does nothing
    /// (our reading).
    fn disconnect(&mut self, input: &Input, audio: &mut dyn AudioOut) {
        let title = self.opening(false);
        let Some(Phase::Level {
            menu,
            intro,
            overlay,
            ..
        }) = &mut self.phase
        else {
            return;
        };
        diagnostics::end("quit", "quit to the title menu");
        if let Some(m) = menu {
            m.stop(audio);
        }
        intro.stop(audio);
        if let Some(o) = overlay.take() {
            o.end(audio);
        }
        self.phase = Some(Phase::Menu(TitleMenu::open(
            &self.data, self.clock, input, audio, title,
        )));
        self.screens.menu_opened();
    }

    /// `save N` (save-load-screens.md 8.1, 8.2; sav.md 1.1, 1.3, 1.4):
    /// refused with only its log line outside a single-player game
    /// (without a level, our reading: no game is running), when the player
    /// character's health is not above 0, or for a name holding one of
    /// [`FORBIDDEN`]; nothing written, the last save unchanged (1.4 step
    /// 1). Otherwise the writer runs with `N`, an empty `N` being the
    /// quick-save name: `N` is remembered as the last save first (step 3),
    /// a name too long for the original's path buffers ends the game
    /// ([`name_too_long`], step 4), and the running game's save is handed
    /// to the platform to write as `<N>.sav` in the saved-games folder
    /// ([`App::write_game`]); then its picture is requested
    /// ([`App::request_picture`]).
    ///
    /// The original's fatal failures building the body (step 5: a script
    /// writer's error, #1425 and #1087; an empty object state, which every
    /// state writer here rules out; memory exhaustion) have no path here
    /// yet.
    fn save_game(&mut self, argument: &str) {
        let Some(Phase::Level { level, .. }) = &mut self.phase else {
            self.services
                .console_mut()
                .log_mut()
                .message("for single-mode only");
            return;
        };
        if !(level.character()).is_some_and(|c| c.conditions.health > 0.0) {
            (self.services.console_mut().log_mut())
                .message("cannot make saved game because actor is dead :(");
            return;
        }
        if argument.contains(FORBIDDEN) {
            self.services
                .console_mut()
                .log_mut()
                .message("invalid file name");
            return;
        }
        // TODO(#931): whether a save can be made while a talk is open.
        let name = match argument {
            "" => quick_save_name(),
            n => n.to_owned(),
        };
        // The HUD message `game_saved` (save-load-screens.md 8.3), then the
        // picture `<N>.dds` (save-picture.md 1), follow the save request
        // whatever the writer did (sav.md 1.4).
        self.write_game(name.clone());
        self.game_saved_message(&name);
        self.request_picture(&name);
    }

    /// save-load-screens.md 8.3: the HUD shows `<translation of
    /// st_game_saved>: <N>`, `N` as the command received it (8.1), in the static `game_saved` until
    /// 3 s of the world clock from now, a new save message replacing the
    /// previous one and restarting the 3 s.
    pub(super) fn game_saved_message(&mut self, name: &str) {
        let translation = self.data.strings.get(custom_statics::GAME_SAVED_TEXT);
        let text = format!("{translation}: {name}");
        let seconds = self.global_clock.now() as f32 / 1000.0;
        let end = seconds + custom_statics::SAVE_MESSAGE_SECONDS;
        let hud = &mut self.hud.borrow_mut();
        custom_statics::add(hud, custom_statics::GAME_SAVED, true, text, end);
    }

    /// The save of the running game as `save` builds it (sav.md 11.3), or
    /// `None` without a level: the level's network step first
    /// ([`crate::scripts::network_step`]), then the scripts' server objects write
    /// their spawn packets ([`crate::scripts::writing_save`]), then the
    /// level's save is built ([`crate::level::LevelScreen::save`]). A
    /// script error ends the game and builds none (an error); a state no
    /// record layout describes builds none either (an error), a save the
    /// engine cannot build, which its writer makes fatal. Without scripts,
    /// the records stand as they are.
    pub fn running_save(&mut self) -> Option<io::Result<sav::Save>> {
        if !matches!(self.phase, Some(Phase::Level { .. })) {
            return None;
        }
        // Weapon-state.md 3.3: the save request runs the network step
        // first, under its bandwidth test.
        if let (Some(Phase::Level { level, .. }), Some(scripts)) = (&mut self.phase, &self.scripts)
            && let Err(e) = crate::scripts::network_step(scripts, level, self.clock as u32)
        {
            self.failed.get_or_insert(e.message.clone());
            return Some(Err(io::Error::other(e.message)));
        }
        if let Some(scripts) = self.scripts.as_mut()
            && let Err(e) = crate::scripts::writing_save(scripts)
        {
            if e.kind != crate::script::ErrorKind::Api {
                self.failed.get_or_insert(e.message.clone());
            }
            return Some(Err(io::Error::other(e.message)));
        }
        let Some(Phase::Level { level, .. }) = &mut self.phase else {
            return None;
        };
        Some(level.save())
    }

    /// The writer (sav.md 1.4) for save `name` of the running game: `name`
    /// is remembered as the last save first (step 3), a name too long for
    /// the original's path buffers ends the game ([`name_too_long`], step
    /// 4), and the running game's save is handed to the platform to write
    /// as `<name>.sav` in the saved-games folder; how the write went
    /// ([`App::save_written`], steps 6 and 7) is logged when the platform
    /// reports it. Without a level, nothing.
    ///
    /// A save the engine cannot build (a state no spec describes yet, e.g.
    /// an item kind without a described record, or an engine bug) writes
    /// nothing and ends the game with the reason ([`cannot_build`]), as the
    /// original's own failures building the body do (step 5).
    pub(super) fn write_game(&mut self, name: String) {
        self.services.console_mut().set_last_save(&name);
        if name_too_long(&name, self.screens.saves().folder()) {
            // TODO(#1012): reported as a failed check of this condition
            // with an empty message (console-log.md 3.8).
            self.failed
                .get_or_insert("error handler is invoked!".to_owned());
            return;
        }
        let Some(save) = self.running_save() else {
            return;
        };
        let bytes = match save.and_then(|s| s.write()) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.failed.get_or_insert(cannot_build(&name, &e));
                return;
            }
        };
        let path = save_path(&name);
        self.screens.write_save(&path, bytes);
        self.saving.push((path, name));
    }

    /// `main_menu` (title-menu.md 2, save-load-screens.md 2): `open`, or
    /// with `None` the other way round. Over a level the in-game menu opens
    /// or closes; asked to open under the loading image or the intro, it
    /// opens once the controls are live, as the quit key's (#96).
    fn main_menu(&mut self, open: Option<bool>, input: &Input, audio: &mut dyn AudioOut) {
        // Opening or closing the menu is not possible while a save's picture
        // is pending (save-load-screens.md 8.4).
        if self.picture.is_some() {
            return;
        }
        let in_game = self.opening(true);
        match &mut self.phase {
            Some(Phase::Level {
                menu,
                overlay,
                intro,
                ..
            }) => match (menu.is_some(), open.unwrap_or(menu.is_none())) {
                (false, true) if overlay.is_some() || intro.player.is_some() => {
                    self.menu_asked = true;
                }
                (false, true) => {
                    *menu = Some(Box::new(TitleMenu::open(
                        &self.data, self.clock, input, audio, in_game,
                    )));
                    self.screens.menu_opened();
                    self.unlock_opened = None;
                }
                // `main_menu off`: the menu screen is discarded, which stops
                // its music; the pause is released.
                (true, false) => {
                    if let Some(m) = menu {
                        m.stop(audio);
                    }
                    *menu = None;
                }
                _ => {}
            },
            // TODO(#656): closing the title menu with no level.
            Some(Phase::Menu(_)) => {}
            // No menu opens over the logos or the loading (our reading:
            // no line runs there).
            _ => {}
        }
    }

    /// `start server(all/single/alife/new) client(localhost)`
    /// (steering-the-original.md 3.2, level-loading.md 2.1): the New Game
    /// at the difficulty `g_game_difficulty` holds, its menu closed. A game
    /// running is left first (TODO(#657): unspecified; the menu's New Game
    /// runs `disconnect` first).
    fn start_new_game(&mut self, input: &Input, audio: &mut dyn AudioOut) {
        self.disconnect(input, audio);
        let status = self.services.console().status("g_game_difficulty");
        let Some(&(difficulty, _)) = DIFFICULTIES
            .iter()
            .find(|(name, _)| Some(*name) == status.as_deref())
        else {
            return;
        };
        self.begin_loading(difficulty, SERVER_OPTIONS.to_owned(), None, audio);
    }

    /// `start server(<name>/single/alife/load) …` (sav.md 11.2): the save
    /// `<name>.sav` of the saved-games folder loads, a game running left
    /// first, as for the New Game, and `<name>` is remembered as the last
    /// save (1.3). Without the file the game ends ("Cannot find the
    /// specified saved game"), as it does when the file cannot be read
    /// (sav.md 2: "Saved game version mismatch or saved game is
    /// corrupted"); the save itself is read under the loading screen.
    fn start_load(&mut self, name: &str, input: &Input, audio: &mut dyn AudioOut) {
        let saves = self.screens.saves();
        let file = match saves.save_path(name).and_then(|p| saves.read(p)) {
            None => Err("Cannot find the specified saved game".to_owned()),
            Some(Err(e)) => Err(e.to_string()),
            Some(Ok(file)) if !sav::is_valid(&file) => {
                Err("Saved game version mismatch or saved game is corrupted".to_owned())
            }
            Some(Ok(file)) => Ok(file),
        };
        let file = match file {
            Ok(file) => file,
            Err(why) => {
                self.failed.get_or_insert(why);
                return;
            }
        };
        self.services.console_mut().set_last_save(name);
        self.disconnect(input, audio);
        // A save holds no difficulty (sav.md): the one set stays.
        let status = self.services.console().status("g_game_difficulty");
        let difficulty = DIFFICULTIES
            .iter()
            .find(|(n, _)| Some(*n) == status.as_deref())
            .map_or("", |&(d, _)| d);
        let options = format!("{name}/single/alife/load");
        self.begin_loading(difficulty, options, Some(file), audio);
    }

    /// `load <name>` (save-load-screens.md 9.3): in a running single-player
    /// game, with a non-empty name whose `<name>.sav` exists and is valid
    /// (sav.md 2), the game is left, its menu closed and its pause
    /// released with it, and the save loads as the server's start does
    /// ([`App::start_load`]): the server options' game name becomes
    /// `<name>` (sav.md 11.2). A save of the current level loads so too
    /// (TODO(#1503): the original reloads the simulation in place, keeping
    /// the level and its automatic-save schedule). Otherwise nothing happens (TODO(#1435): the line the
    /// original logs is not given).
    fn load_save(&mut self, name: &str, input: &Input, audio: &mut dyn AudioOut) {
        let saves = self.screens.saves();
        let valid = saves.save_path(name).is_some_and(|p| saves.is_valid(p));
        if !matches!(self.phase, Some(Phase::Level { .. })) || name.is_empty() || !valid {
            return;
        }
        self.start_load(name, input, audio);
    }

    /// The loading of a game with server options `options` (the New
    /// Game's, or a save's with its `.sav` file `save`) begins from the
    /// title menu, which closes (level-loading.md 2.1); without one shown
    /// nothing happens. The scripts learn of the game as the menu's New
    /// Game tells them ([`crate::scripts::new_game`]).
    fn begin_loading(
        &mut self,
        difficulty: &'static str,
        options: String,
        save: Option<Vec<u8>>,
        audio: &mut dyn AudioOut,
    ) {
        let Some(Phase::Menu(menu)) = &mut self.phase else {
            return;
        };
        menu.stop(audio);
        let Some(Phase::Menu(menu)) = self.phase.take() else {
            unreachable!()
        };
        self.phase = Some(Phase::Loading {
            difficulty,
            stages: NewGame::Closing(Box::new(menu)),
            save,
        });
        // The device is reset as the menu goes (texture-quality-filtering.md
        // 8.1).
        self.samplers.reset(&self.services.console());
        self.services.device_reset(self.video);
        self.loads += 1;
        self.server_options = options;
        if let Some(scripts) = &mut self.scripts
            && let Err(e) = crate::scripts::level_ended(scripts)
        {
            self.failed.get_or_insert(e.message);
            return;
        }
        crate::scripts::new_game(&self.services, &self.server_options);
    }

    /// `vid_restart` (options-screens.md 5.4, display-mode.md A.9): the
    /// video mode, supersampling and full screen applied, the device reset
    /// (texture-quality-filtering.md 7.3).
    fn video_restart(&mut self) {
        self.video = video_mode(&self.services.console());
        self.supersample = supersample(&self.services.console());
        if self.xr_video_mode().is_none() {
            self.full_screen_request =
                display_mode_request(&self.services.console(), self.page_full_screen);
        }
        self.samplers.reset(&self.services.console());
        self.services.device_reset(self.video);
        let ui_video = self.ui_video();
        match &mut self.phase {
            Some(Phase::Menu(menu)) => menu.resized(&self.data, ui_video),
            Some(Phase::Level { menu: Some(m), .. }) => m.resized(&self.data, ui_video),
            _ => {}
        }
    }
}

/// The file `cfg_save <name>` writes, as options-screens.md 12.3 names it
/// in `$app_data_root$`: no name the user configuration file; else the
/// extension replaced by `.ltx`.
fn config_name(name: &str) -> String {
    if name.is_empty() {
        return "user.ltx".to_owned();
    }
    let stem = name.rfind('.').map_or(name, |at| &name[..at]);
    format!("{stem}.ltx")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::console::{COMMANDS, Console, ConsoleFiles, Exec, Kind};

    #[test]
    fn start_reads_the_server_and_client_options() {
        let new = "server(all/single/alife/new) client(localhost)";
        assert_eq!(start(new), Start::NewGame);
        assert_eq!(start("server(all/single/alife/new)"), Start::NewGame);
        assert_eq!(start("server(x/single/alife/load)"), Start::Load("x"));
        assert_eq!(start("server(all/alife/new)"), Start::NoClient);
        assert_eq!(start(""), Start::NoClient);
        assert_eq!(start("server(l01_escape/single)"), Start::Other);
    }

    #[test]
    fn config_names_take_the_ltx_extension() {
        assert_eq!(config_name(""), "user.ltx");
        assert_eq!(config_name("user"), "user.ltx");
        assert_eq!(config_name("user.cfg"), "user.ltx");
        assert_eq!(config_name("other"), "other.ltx");
    }

    /// Every action the console leaves to its caller has a handler.
    #[test]
    fn every_action_left_to_the_caller_is_known() {
        let known = [
            "quit",
            "disconnect",
            "main_menu",
            "start",
            "cfg_save",
            "cfg_load",
            "vid_restart",
            "snd_restart",
            "save",
            "load",
            "load_last_save",
            "screenshot",
            "demo_play",
            "demo_record",
            "check_for_updates",
        ];
        for def in COMMANDS {
            if !matches!(def.kind, Kind::Action(_)) || def.designer() {
                continue;
            }
            let mut console = Console::new(ConsoleFiles::default());
            console.exec("load_last_save x");
            let left = [format!("{} x", def.name), def.name.to_owned()]
                .iter()
                .any(|line| console.exec(line) == Exec::Action);
            assert!(
                !left || known.contains(&def.name) || MULTIPLAYER.contains(&def.name),
                "{}",
                def.name
            );
        }
    }
}
