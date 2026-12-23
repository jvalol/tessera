use blitzkit::geometry::Geometry;
use blitzkit::keyboard::*;
use blitzkit::renderer::render_text::TextRenderer;
use blitzkit::sound::SoundSystem;
use blitzkit::Game;

use crate::input::Input;
use crate::state::*;
use crate::system::*;

use std::io::Cursor;

const BLIP_BYTES: &[u8] = include_bytes!("../res/sounds/4362__noisecollector__pongblipa-4.wav");

/// Something worth a sound, raised by a system and drained each frame.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Event {
    ButtonPressed,
    PieceLocked,
    RowsCleared,
    GameOver,
}

pub struct SoundPack {
    blip: Cursor<&'static [u8]>,
}

impl SoundPack {
    pub fn new() -> Self {
        Self {
            blip: Cursor::new(BLIP_BYTES),
        }
    }

    /// The one sample this game has, played at `speed` so different events sound
    /// different: higher for a line clear, lower for topping out.
    pub fn blip(&self, speed: f32) -> impl rodio::Source + Send + 'static {
        use rodio::Source;
        rodio::Decoder::new(self.blip.clone())
            .expect("the blip is a wav that ships with the game")
            .speed(speed)
    }
}

impl Default for SoundPack {
    fn default() -> Self {
        Self::new()
    }
}

pub struct TesseraGame {
    pub input: Input,
    state: State,
    visibility_system: VisibilitySystem,
    play_system: PlaySystem,
    pause_system: PauseSystem,
    game_over_system: GameOverSystem,
    sound_pack: SoundPack,
    /// Whether this run is only here to be photographed, and how long it has
    /// been playing. See `refresh-screenshots` in the project above.
    ///
    /// A picture of the main menu says nothing about tessera, and a picture of
    /// an empty well says little more. This plays it: pieces fall and settle
    /// on their own with no hand on them, so the well fills by itself.
    staged: bool,
    played: f32,
}

impl TesseraGame {
    /// How long the posed game plays before it holds still.
    ///
    /// Long enough for a few pieces to have landed, so the well has a floor
    /// with the shape of a game in it, and short enough that none of it has
    /// been cleared away.
    ///
    /// Eighteen seconds lands one piece, because a piece at level one takes
    /// most of that to reach the bottom. Seventy five lands seven, and with no
    /// hand on them every one lands in the middle column, so the well holds a
    /// spire rather than a game. Nothing here moves a piece sideways, so one
    /// landed and one falling is as much of a game as this can honestly show.
    const PLAYS_FOR: f32 = 18.0;

    /// Plays the game for the camera. See `refresh-screenshots`.
    ///
    /// All of it on the first frame rather than over eighteen real seconds,
    /// because the shutter is on a timer and will not wait for the well to
    /// fill.
    fn pose(&mut self) {
        if self.played == 0.0 {
            // **And the bag, which is otherwise a fresh shuffle.** The
            // picture is of the board this run leaves behind, so a
            // shuffled bag means no two staged runs agree and every
            // regenerated screenshot is a different board.
            self.state.bag = crate::bag::Bag::in_order();
            self.play_system.start(&mut self.state);

            let step = 1.0 / 60.0;
            while self.played < Self::PLAYS_FOR && self.state.game_state == GameState::Playing {
                self.state.delta_time = step;
                self.play_system
                    .update_state(&mut self.input, &mut self.state);
                self.played += step;
            }
        }

        self.state.delta_time = 0.0;
    }

    /// `staged` rather than a call to `crate::staged()`, so that a picture
    /// test can ask for the photographed state without putting
    /// `--screenshot` in its own arguments. `main` passes what the
    /// arguments say.
    pub fn new(staged: bool) -> Self {
        Self {
            input: Input::new(),
            state: State::new(),
            visibility_system: VisibilitySystem,
            play_system: PlaySystem,
            pause_system: PauseSystem,
            game_over_system: GameOverSystem,
            staged,
            played: 0.0,
            sound_pack: SoundPack::new(),
        }
    }
}

impl Default for TesseraGame {
    fn default() -> Self {
        Self::new(false)
    }
}

impl Game for TesseraGame {
    /// The staged shot this game reads for itself.
    ///
    /// Declared because spec 0109 stops a run before the window on an option
    /// nothing declares. This one had been stopping since 2026-11-19 and
    /// nothing said so: `./refresh-screenshots` threw the status away and
    /// reported the picture as the one it already was.
    fn options(&self) -> blitzkit::Options {
        blitzkit::Options {
            says: "",
            each: &[blitzkit::Asked {
                name: "--screenshot",
                also: "",
                takes: "",
                says: "stage the shot this game's readme uses, and stop",
            }],
        }
    }

    fn initialize(
        &mut self,
        geometry: &mut Geometry,
        text_renderer: &mut TextRenderer,
        _sound_system: &SoundSystem,
        window_size: (f32, f32),
    ) {
        self.resized(window_size);
        self.play_system.start(&mut self.state);
        self.state.initialize(geometry, text_renderer);
    }

    fn update(
        &mut self,
        dt: f32,
        geometry: &mut Geometry,
        text_renderer: &mut TextRenderer,
        sound_system: &SoundSystem,
    ) {
        self.state.delta_time = dt;

        if self.staged {
            self.pose();
        }

        self.visibility_system
            .update_state(&mut self.input, &mut self.state);

        match self.state.game_state {
            GameState::Playing => {
                self.play_system
                    .update_state(&mut self.input, &mut self.state);
                if self.state.game_state == GameState::GameOver {
                    self.game_over_system.start(&mut self.state);
                }
            }
            GameState::Paused => {
                self.pause_system
                    .update_state(&mut self.input, &mut self.state);
            }
            GameState::GameOver => {
                self.game_over_system
                    .update_state(&mut self.input, &mut self.state);
                if self.state.game_state == GameState::Playing {
                    self.play_system.start(&mut self.state);
                }
            }
            GameState::Quitting => {}
        }

        for event in self.state.events.drain(..) {
            let speed = match event {
                Event::RowsCleared => 1.6,
                Event::PieceLocked => 0.8,
                Event::GameOver => 0.5,
                Event::ButtonPressed => 1.0,
            };
            sound_system.queue(self.sound_pack.blip(speed));
        }

        self.input.clear_presses();

        geometry.reset();
        text_renderer.reset();
        self.state.update(geometry, text_renderer);
    }

    fn process_keyboard(&mut self, input: KeyboardInput) {
        self.input.update(input);
    }

    fn is_quitting(&self) -> bool {
        self.state.game_state == GameState::Quitting
    }

    fn focus_changed(&mut self, focus: bool) {
        // a staged run is photographed from behind the terminal, so it never
        // has focus and pausing on losing it would photograph the pause screen
        if self.staged {
            return;
        }

        // only a game in progress can be paused; losing focus on the menu or the
        // game over screen leaves the screen alone
        if !focus && self.state.game_state == GameState::Playing {
            self.pause_system.start(&mut self.state);
            self.state.game_state = GameState::Paused;
        }
    }

    fn resized(&mut self, window_size: (f32, f32)) {
        self.state.layout(window_size.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How big the picture is: the engine's own size, said once there and
    /// read here, per its spec 0062.
    const WIDE: u32 = blitzkit::picture::SIZE.0;
    const TALL: u32 = blitzkit::picture::SIZE.1;

    /// The board the staged run leaves, held against a picture of it.
    /// Spec 0009.
    ///
    /// **Through the overlay call, because tessera is all overlay.** Every
    /// quad it has goes into `Geometry` and it never touches `Scene`, so
    /// the 3D-only harness photographs a blank frame of it. The engine's
    /// spec 0078 is that call and the tighter share that goes with a flat
    /// game.
    ///
    /// One `update` and no more. The pose plays the whole staged run on
    /// its own fixed step inside the first one and then holds, so a second
    /// call would find `played` set and move nothing.
    #[test]
    fn the_board_after_a_staged_run_looks_right() {
        let reference =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures/after-a-run.png");

        blitzkit::picture::drawn_with_overlay_looks_right(
            &reference,
            (WIDE, TALL),
            |renderer, geometry, text| {
                let mut game = TesseraGame::new(true);
                let sound = SoundSystem::silent();
                let mut scene = blitzkit::renderer::scene::Scene::new();
                let mut camera = blitzkit::camera::Camera::new();

                game.load(renderer);
                game.initialize(geometry, text, &sound, (WIDE as f32, TALL as f32));
                game.update(0.0, geometry, text, &sound);
                game.draw(&mut scene, &mut camera);

                (scene, camera)
            },
        );
    }
    use blitzkit::geometry::Geometry;

    fn game_in(game_state: GameState) -> TesseraGame {
        let mut game = TesseraGame::new(false);
        game.resized((800.0, 600.0));
        game.state.game_state = game_state;
        game
    }

    #[test]
    fn losing_focus_while_playing_pauses() {
        let mut game = game_in(GameState::Playing);
        game.focus_changed(false);

        assert_eq!(game.state.game_state, GameState::Paused);
        assert_eq!(
            game.state.pause_text.render_text.text,
            crate::system::PAUSED
        );
    }

    #[test]
    fn losing_focus_while_already_over_does_nothing() {
        let mut game = game_in(GameState::GameOver);
        game.focus_changed(false);

        assert_eq!(game.state.game_state, GameState::GameOver);
    }

    #[test]
    fn escaping_out_of_a_pause_quits() {
        let mut game = game_in(GameState::Playing);
        game.play_system.start(&mut game.state);
        game.focus_changed(false);
        assert_eq!(game.state.game_state, GameState::Paused);

        game.input.esc_pressed = true;
        let mut geometry = Geometry::new();
        let mut text_renderer = TextRenderer::new();
        let sound_system = SoundSystem::silent();
        game.update(0.016, &mut geometry, &mut text_renderer, &sound_system);

        assert_eq!(game.state.game_state, GameState::Quitting);
    }

    #[test]
    fn nothing_falls_while_paused() {
        let mut game = game_in(GameState::Playing);
        game.play_system.start(&mut game.state);
        let before = game.state.piece.expect("a piece is falling").position;

        game.focus_changed(false);

        let mut geometry = Geometry::new();
        let mut text_renderer = TextRenderer::new();
        let sound_system = SoundSystem::silent();
        for _ in 0..10 {
            game.update(1.0, &mut geometry, &mut text_renderer, &sound_system);
        }

        assert_eq!(game.state.game_state, GameState::Paused);
        assert_eq!(game.state.piece.expect("still there").position, before);
    }
}
