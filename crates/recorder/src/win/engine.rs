//! Сердце программы: собирает кадры и звук в память, по клавише пишет клип и следит,
//! чтобы запись не умерла молча.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use super::audio::{AudioCapture, AudioEvent, Track};
use super::clock;
use super::control::{self, Command};
use super::keys::{self, Key};
use super::nvenc::Encoded;
use super::scene::{Rules, Scene};
use super::sounds::{self, Sound};
use super::system;
use super::video::{Video, VideoEvent, VideoOptions};
use crate::alerts::{Alerts, Trouble};
use crate::clip::{self, AudioFormat};
use crate::history::{Clip, History, VideoFormat, VideoPacket, SECOND};
use crate::log;
use crate::nal;
use crate::settings::Settings;

const USUAL_KEY: &str = "Numpad5";
/// Столько даём на запись последних клипов и закрытие драйвера при остановке.
const LAST_CALL: Duration = Duration::from_secs(20);
/// Картинка вернулась, если кадры идут подряд столько. Один кадр между сбоями не считается.
const STEADY: Duration = Duration::from_secs(3);
const NO_FRAMES: Duration = Duration::from_secs(3);
/// Поток видео завис в драйвере: выходим, сторож поднимет запись заново.
const HUNG: Duration = Duration::from_secs(30);
/// Клавиша нажата, но последние кадры и звук ещё в пути.
const SETTLE: Duration = Duration::from_millis(400);
/// Цикл столько не крутился: комп спал, старые отсчёты времени не считаются.
const SLEPT: Duration = Duration::from_secs(5);
const REPORT_PLAYING: Duration = Duration::from_secs(60);
const REPORT_IDLE: Duration = Duration::from_secs(600);
/// Обрывок короче секунды рядом с настоящим клипом не нужен.
const SCRAP: i64 = SECOND;

enum Message {
    Video(VideoEvent),
    Audio(usize, AudioEvent),
    Command(Command),
    Written(Result<PathBuf, String>),
}

struct Job {
    clips: Vec<Clip>,
    game: String,
    time: String,
}

pub fn run(settings: Settings) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let commands = tx.clone();
    control::listen(move |command| commands.send(Message::Command(command)).is_ok()).map_err(|e| e.message())?;
    let presses = tx.clone();
    // Опечатка в клавише не повод остаться без записи.
    let key = Key::parse(&settings.save_key).or_else(|why| {
        log::write(&format!("{why}, беру {USUAL_KEY}"));
        Key::parse(USUAL_KEY)
    })?;
    keys::listen(key, move || drop(presses.send(Message::Command(Command::Save))))?;
    let mut engine = Engine::new(settings, tx);
    if let Err(why) = engine.run(&rx) {
        // Выходим сразу: поток, зависший в драйвере, не дождался бы никто, даже сторож.
        log::write(&why);
        system::die(1);
    }
    std::thread::spawn(|| {
        std::thread::sleep(LAST_CALL);
        system::die(0);
    });
    engine.finish_writing(&rx);
    Ok(())
}

struct Engine {
    settings: Settings,
    video: Video,
    _audio: Vec<AudioCapture>,
    scene: Scene,
    tracks: Vec<Track>,
    history: History,
    params: nal::ParamSets,
    size: (u32, u32),
    /// Опорный кадр этого отрезка уже был, можно складывать.
    begun: bool,
    last_frame: Instant,
    /// Поток видео подавал признаки жизни, пусть и жалобой.
    last_event: Instant,
    last_turn: Instant,
    alerts: Alerts,
    steady_since: Option<Instant>,
    pressed: Option<(Instant, i64)>,
    writer: Sender<Job>,
    /// Клипы, которые ещё пишутся на диск.
    writing: usize,
}

impl Engine {
    fn new(settings: Settings, tx: Sender<Message>) -> Self {
        // Первую дорожку плееры играют сами, поэтому впереди звук игры.
        let tracks = vec![Track::Rest(settings.voice_app.clone()), Track::Microphone, Track::Voice(settings.voice_app.clone())];
        let audio = tracks.iter().enumerate().map(|(i, track)| {
            let tx = tx.clone();
            AudioCapture::start(track.clone(), move |event| tx.send(Message::Audio(i, event)).is_ok())
        });
        let options = VideoOptions {
            screen: settings.screen,
            driver: settings.driver_capture,
            fps: settings.game_fps,
            quality: settings.quality,
        };
        let frames = tx.clone();
        let keep = settings.memory_seconds as i64 * SECOND;
        Self {
            _audio: audio.collect(),
            video: Video::start(options, move |event| frames.send(Message::Video(event)).is_ok()),
            scene: Scene::watch(Rules { games: settings.games.clone(), not_games: settings.not_games.clone() }),
            history: History::new(tracks.len(), keep, settings.max_memory_mb as usize * 1_000_000),
            writer: start_writer(&settings, &tracks, tx),
            tracks,
            settings,
            params: Default::default(),
            size: (0, 0),
            begun: false,
            last_frame: Instant::now(),
            last_event: Instant::now(),
            last_turn: Instant::now(),
            alerts: Alerts::default(),
            steady_since: None,
            pressed: None,
            writing: 0,
        }
    }

    fn run(&mut self, rx: &Receiver<Message>) -> Result<(), String> {
        let mut report = Report::new();
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Message::Command(Command::Stop)) => {
                    log::write("остановлен по просьбе");
                    return Ok(());
                }
                Ok(Message::Command(Command::Save)) => {
                    self.pressed.get_or_insert((Instant::now(), clock::now()));
                }
                Ok(Message::Video(event)) => self.on_video(event),
                Ok(Message::Audio(track, event)) => self.on_audio(track, event),
                Ok(Message::Written(result)) => self.on_written(result),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("потоки записи остановились".into()),
            }
            if self.pressed.is_some_and(|(at, _)| at.elapsed() >= SETTLE) {
                self.save();
            }
            let playing = self.scene.is_playing();
            let step = if playing { 1 } else { self.settings.game_fps / self.settings.desktop_fps };
            self.video.control.step.store(step.max(1), Ordering::Relaxed);
            self.check_health()?;
            report.tick(playing, self);
        }
    }

    /// Остановка не должна съесть клип, который только что попросили.
    fn finish_writing(&mut self, rx: &Receiver<Message>) {
        self.save();
        while self.writing > 0 {
            match rx.recv() {
                Ok(Message::Written(result)) => self.on_written(result),
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }

    fn on_written(&mut self, result: Result<PathBuf, String>) {
        self.writing -= 1;
        match result {
            Ok(path) => {
                log::write(&format!("клип сохранён: {}", path.display()));
                sounds::play(Sound::Saved);
            }
            Err(why) => {
                log::write(&format!("беда. клип не сохранился: {why}"));
                sounds::play(Sound::Alarm);
            }
        }
    }

    fn on_video(&mut self, event: VideoEvent) {
        self.last_event = Instant::now();
        match event {
            VideoEvent::Started { size, source } => {
                log::write(&format!("пишу {}x{}, источник: {source}", size.0, size.1));
                self.params = Default::default();
                self.size = size;
                self.begun = false;
            }
            VideoEvent::Frame(frame) => {
                if self.on_frame(frame) {
                    self.last_frame = Instant::now();
                    let since = *self.steady_since.get_or_insert(self.last_frame);
                    if since.elapsed() >= STEADY && self.alerts.clear(Trouble::Video) {
                        log::write("картинка вернулась");
                    }
                }
            }
            VideoEvent::Lost(why) => {
                self.steady_since = None;
                self.raise(Trouble::Video, &why);
            }
        }
    }

    /// `true` — кадр лёг в память.
    fn on_frame(&mut self, frame: Encoded) -> bool {
        let sample = nal::to_sample(nal::Codec::Hevc, &frame.data, &mut self.params);
        let key = frame.key || sample.keyframe;
        if !self.begun {
            let Some(config) = nal::hvcc(&self.params).filter(|_| key) else { return false };
            self.history.begin(VideoFormat { size: self.size, config });
            self.begun = true;
        }
        self.history.push_video(VideoPacket { pts: frame.pts, dts: frame.dts, key, data: sample.data.into() });
        true
    }

    fn on_audio(&mut self, track: usize, event: AudioEvent) {
        match event {
            AudioEvent::Packet(packet) => self.history.push_audio(track, packet),
            AudioEvent::Trouble(why) => {
                let text = format!("{}: {why}", self.tracks[track].title());
                self.raise(Trouble::Audio(track), &text);
            }
            AudioEvent::Fine => {
                if self.alerts.clear(Trouble::Audio(track)) {
                    log::write(&format!("{}: звук вернулся", self.tracks[track].title()));
                }
            }
        }
    }

    fn raise(&mut self, trouble: Trouble, text: &str) {
        if self.alerts.raise(trouble, text, Instant::now()) {
            log::write(&format!("беда. {text}"));
        }
    }

    fn check_health(&mut self) -> Result<(), String> {
        if self.last_turn.elapsed() > SLEPT {
            log::write("комп просыпается");
            (self.last_frame, self.last_event) = (Instant::now(), Instant::now());
        }
        self.last_turn = Instant::now();
        if self.last_event.elapsed() > HUNG {
            return Err("запись картинки зависла".into());
        }
        if self.last_frame.elapsed() > NO_FRAMES && !self.alerts.is_active(Trouble::Video) {
            self.raise(Trouble::Video, "кадры не идут");
        }
        if self.alerts.should_sound(Instant::now(), system::somebody_here()) {
            sounds::play(Sound::Alarm);
        }
        Ok(())
    }

    fn save(&mut self) {
        let Some((_, to)) = self.pressed.take() else { return };
        let from = to - self.settings.clip_seconds as i64 * SECOND;
        let mut clips = self.history.cut(from, to);
        let longest = clips.iter().map(Clip::duration).max().unwrap_or(0);
        clips.retain(|c| c.duration() >= SCRAP.min(longest));
        if clips.is_empty() {
            log::write("сохранять пока нечего");
            sounds::play(Sound::Alarm);
            return;
        }
        let game = self.scene.game_since(from).unwrap_or_else(|| "Desktop".into());
        let time = clock::local_time(".", " - ", ".");
        let count = clips.len();
        if self.writer.send(Job { clips, game, time }).is_ok() {
            self.writing += count;
        } else {
            sounds::play(Sound::Alarm);
        }
    }
}

/// Пишет клипы в стороне, чтобы медленный диск не задержал запись.
fn start_writer(settings: &Settings, tracks: &[Track], done: Sender<Message>) -> Sender<Job> {
    // Нет диска или места в основной папке — кладём в обычные «Видео», но не теряем.
    let folders = [settings.folder.clone(), Settings::default().folder];
    let formats: Vec<_> = tracks
        .iter()
        .map(|t| AudioFormat { title: t.title(), channels: t.channels(), bytes_per_second: t.bytes_per_second() })
        .collect();
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        for job in rx {
            let many = job.clips.len() > 1;
            for (i, clip) in job.clips.iter().enumerate() {
                let result = write_anywhere(&folders, &job, many.then_some(i + 1), clip, &formats);
                if done.send(Message::Written(result)).is_err() {
                    return;
                }
            }
        }
    });
    tx
}

fn write_anywhere(
    folders: &[PathBuf],
    job: &Job,
    part: Option<usize>,
    clip: &Clip,
    formats: &[AudioFormat],
) -> Result<PathBuf, String> {
    let mut errors = Vec::new();
    for folder in folders {
        let path = clip::free_path(folder, &job.game, &job.time, part);
        match clip::write(&path, clip, formats) {
            Ok(_) => return Ok(path),
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    Err(errors.join("; "))
}

/// Изредка пишет в журнал, как идут дела: по нему видно потери кадров в игре.
struct Report {
    at: Instant,
    playing: bool,
    encoded: u64,
    dropped: u64,
}

impl Report {
    fn new() -> Self {
        Self { at: Instant::now(), playing: false, encoded: 0, dropped: 0 }
    }

    fn tick(&mut self, playing: bool, engine: &Engine) {
        let wait = if self.playing { REPORT_PLAYING } else { REPORT_IDLE };
        if playing == self.playing && self.at.elapsed() < wait {
            return;
        }
        let control = &engine.video.control;
        let (encoded, dropped) = (control.encoded.load(Ordering::Relaxed), control.dropped.load(Ordering::Relaxed));
        log::write(&format!(
            "{}: {:.1} кадров в секунду, потеряно {}, в памяти {} с и {} МБ",
            if self.playing { "игра" } else { "рабочий стол" },
            (encoded - self.encoded) as f64 / self.at.elapsed().as_secs_f64().max(0.001),
            dropped - self.dropped,
            engine.history.held() / SECOND,
            engine.history.bytes() / 1_000_000
        ));
        *self = Self { at: Instant::now(), playing, encoded, dropped };
    }
}
