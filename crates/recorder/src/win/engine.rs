//! Сердце программы: собирает кадры и звук в память, по клавише пишет клип и следит,
//! чтобы запись не умерла молча.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::audio::{AudioCapture, AudioEvent, Track};
use super::clock;
use super::control::{self, Command};
use super::drafts::{self, Shelf};
use super::gsi;
use super::keys::{self, Action, Key};
use super::nvenc::Encoded;
use super::scene::{Rules, Scene};
use super::sounds::{self, Sound};
use super::status::{Board, Status};
use super::system;
use super::toast::{self, Notice, Tone};
use super::video::{Video, VideoEvent, VideoOptions};
use crate::alerts::{Alerts, Trouble};
use crate::clip::{self, AudioFormat, Moment, Naming};
use crate::cs2::Kill;
use crate::history::{Clip, History, Limits, VideoFormat, VideoPacket, SECOND};
use crate::log;
use crate::loud::{self, Loudness, Voice, Zeal};
use crate::marks::{self, Marks, Streak};
use crate::nal;
use crate::settings::Settings;
use crate::settings_path;

/// После последнего убийства серия ещё немного идёт в черновик, и столько ждём клавишу.
const AFTERMATH: i64 = 8 * SECOND;
const DRAFT_WAIT: Duration = Duration::from_secs(60);
pub const RESTART_CODE: u32 = 10;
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
/// CS2 шлёт сообщения не реже раза в полминуты.
const CS2_TALKS: i64 = 60 * SECOND;
const REMEMBER_LOUDNESS: Duration = Duration::from_secs(300);
const REPORT_PLAYING: Duration = Duration::from_secs(60);
const REPORT_IDLE: Duration = Duration::from_secs(600);
/// Нажал второй раз сразу после первого: новый клип был бы пустышкой.
const FRESH: i64 = SECOND;
/// Обрывок короче секунды рядом с настоящим клипом не нужен.
const SCRAP: i64 = SECOND;

enum Message {
    Video(VideoEvent),
    Audio(usize, AudioEvent),
    Command(Command),
    Kill(i64, Kill),
    Written(Written),
}

/// Чем кончилась запись одного файла.
struct Written {
    result: Result<Saved, String>,
    draft: bool,
    from: i64,
    to: i64,
}

struct Saved {
    path: PathBuf,
    game: String,
    seconds: i64,
    bytes: u64,
}

struct Job {
    clips: Vec<Clip>,
    game: String,
    at: Moment,
    draft: bool,
    from: i64,
    to: i64,
    /// По порядку: основная папка и запасная.
    naming: [Naming; 2],
}

/// Почему запись закончилась по-хорошему.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Stopped,
    /// Новые настройки требуют начать заново.
    Restart,
}

pub fn run(settings: Settings, home: &Path) -> Result<Finish, String> {
    let (tx, rx) = mpsc::channel();
    let commands = tx.clone();
    control::listen(&control::RECORD, move |command| commands.send(Message::Command(command)).is_ok())
        .map_err(|e| e.message())?;
    keys::set(buttons(&settings, &tx));
    keys::listen()?;
    sounds::configure(&settings, home);
    let cs2_heard = Arc::new(AtomicI64::new(i64::MIN));
    if settings.cs2_kills {
        let kills = tx.clone();
        if let Err(e) = gsi::listen(home, cs2_heard.clone(), move |kill| drop(kills.send(Message::Kill(clock::now(), kill)))) {
            log::write(&format!("убийства из CS2 не слышу: {e}"));
        }
    } else if let Err(why) = gsi::remove_config() {
        log::write(&format!("файл в CS2 не убрался: {why}"));
    }
    let mut engine = Engine::new(home.into(), settings, cs2_heard, tx);
    let finish = engine.run(&rx).unwrap_or_else(|why| {
        // Выходим сразу: поток, зависший в драйвере, не дождался бы никто, даже сторож.
        log::write(&why);
        system::die(1)
    });
    std::thread::spawn(move || {
        std::thread::sleep(LAST_CALL);
        system::die(exit_code(finish));
    });
    engine.finish_writing(&rx);
    Ok(finish)
}

/// Код, по которому сторож отличает остановку от перезапуска.
pub fn exit_code(finish: Finish) -> u32 {
    match finish {
        Finish::Stopped => 0,
        Finish::Restart => RESTART_CODE,
    }
}

fn buttons(settings: &Settings, tx: &Sender<Message>) -> Vec<(Key, Action)> {
    let usual = Settings::default();
    let keys = [(&settings.save_key, &usual.save_key, Command::Save), (&settings.mark_key, &usual.mark_key, Command::Mark)];
    keys.into_iter().filter_map(|(key, usual, command)| Some((key_or(key, usual)?, on_press(tx, command)))).collect()
}

/// Нет диска или места в основной папке — кладём в обычные «Видео», но не теряем.
fn clip_folders(settings: &Settings) -> [PathBuf; 2] {
    [settings.folder.clone(), Settings::default().folder]
}

fn draft_folders(settings: &Settings) -> Vec<PathBuf> {
    clip_folders(settings).iter().map(|folder| drafts::folder(folder)).collect()
}

/// Опечатка в клавише не повод остаться без записи.
fn key_or(wanted: &str, usual: &str) -> Option<Key> {
    let key = Key::parse(wanted).or_else(|why| {
        log::write(&format!("{why}, беру {usual}"));
        Key::parse(usual)
    });
    key.ok()
}

fn on_press(tx: &Sender<Message>, command: Command) -> Action {
    let tx = tx.clone();
    Box::new(move || drop(tx.send(Message::Command(command))))
}

struct Engine {
    home: PathBuf,
    settings: Settings,
    tx: Sender<Message>,
    board: Option<Board>,
    shelf: Shelf,
    video: Video,
    _audio: Vec<AudioCapture>,
    scene: Scene,
    tracks: Vec<Track>,
    history: History,
    params: nal::ParamSets,
    size: (u32, u32),
    source: &'static str,
    /// Опорный кадр этого отрезка уже был, можно складывать.
    begun: bool,
    last_frame: Instant,
    /// Поток видео подавал признаки жизни, пусть и жалобой.
    last_event: Instant,
    last_turn: Instant,
    alerts: Alerts,
    steady_since: Option<Instant>,
    pressed: Option<(Instant, i64)>,
    /// Докуда дошёл прошлый клип.
    saved_until: i64,
    marks: Marks,
    rules: marks::Rules,
    loudness: Loudness,
    loudness_saved: Instant,
    /// Когда CS2 последний раз говорила с нами.
    cs2_heard: Arc<AtomicI64>,
    streak: Option<Streak>,
    /// Когда серия уйдёт в черновики, если она того стоит.
    streak_due: Option<Instant>,
    writer: Sender<Job>,
    /// Клипы, которые ещё пишутся на диск.
    writing: usize,
}

impl Engine {
    fn new(home: PathBuf, settings: Settings, cs2_heard: Arc<AtomicI64>, tx: Sender<Message>) -> Self {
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
        let limits = Limits {
            keep: settings.memory_seconds as i64 * SECOND,
            max_bytes: settings.max_memory_mb as usize * 1_000_000,
            spool: settings.folder.clone(),
        };
        Self {
            _audio: audio.collect(),
            video: Video::start(options, move |event| frames.send(Message::Video(event)).is_ok()),
            scene: Scene::watch(Rules { games: settings.games.clone(), not_games: settings.not_games.clone() }),
            history: History::new(tracks.len(), limits),
            writer: start_writer(&tracks, tx.clone()),
            params: Default::default(),
            size: (0, 0),
            source: "",
            begun: false,
            last_frame: Instant::now(),
            last_event: Instant::now(),
            last_turn: Instant::now(),
            alerts: Alerts::default(),
            steady_since: None,
            pressed: None,
            saved_until: i64::MIN,
            marks: Marks::default(),
            rules: rules(&settings),
            loudness: Loudness::new(
                tracks.iter().map(|t| (t.title(), t.voice())),
                std::fs::read(loud::memory_path(&home)).ok().as_deref(),
            ),
            loudness_saved: Instant::now(),
            tracks,
            cs2_heard,
            streak: None,
            streak_due: None,
            writing: 0,
            home,
            shelf: Shelf::keep_tidy(draft_folders(&settings), settings.draft_days),
            settings,
            tx,
            board: Board::create(),
        }
    }

    fn run(&mut self, rx: &Receiver<Message>) -> Result<Finish, String> {
        let mut report = Report::new();
        let mut pulse = Pulse::new();
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Message::Command(Command::Stop)) => {
                    log::write("остановлен по просьбе");
                    return Ok(Finish::Stopped);
                }
                Ok(Message::Command(Command::Reload)) => {
                    if self.reload() {
                        return Ok(Finish::Restart);
                    }
                }
                Ok(Message::Command(Command::Save)) => {
                    self.pressed.get_or_insert((Instant::now(), clock::now()));
                }
                Ok(Message::Command(Command::Mark)) => self.on_mark(),
                Ok(Message::Kill(at, kill)) => self.on_kill(at, kill),
                Ok(Message::Video(event)) => self.on_video(event),
                Ok(Message::Audio(track, event)) => self.on_audio(track, event),
                Ok(Message::Written(written)) => self.on_written(written),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("потоки записи остановились".into()),
            }
            if self.pressed.is_some_and(|(at, _)| at.elapsed() >= SETTLE) {
                self.save();
            }
            self.keep_forgotten();
            if self.loudness_saved.elapsed() > REMEMBER_LOUDNESS {
                self.save_loudness();
            }
            let playing = self.scene.is_playing();
            let step = if playing { 1 } else { self.settings.game_fps / self.settings.desktop_fps };
            self.video.control.step.store(step.max(1), Ordering::Relaxed);
            self.check_health()?;
            report.tick(playing, self);
            pulse.tick(self);
        }
    }

    /// Применяет настройки на ходу. `true` — без перезапуска не обойтись.
    fn reload(&mut self) -> bool {
        let new = Settings::load(&settings_path(&self.home), || self.settings.clone());
        if self.settings.needs_restart(&new) {
            log::write("новые настройки, начинаю запись заново");
            return true;
        }
        log::write("новые настройки");
        keys::set(buttons(&new, &self.tx));
        sounds::configure(&new, &self.home);
        self.rules = rules(&new);
        self.history.set_spool(new.folder.clone());
        self.shelf.change(draft_folders(&new), new.draft_days);
        self.settings = new;
        false
    }

    /// Остановка не должна съесть клип, который только что попросили.
    fn finish_writing(&mut self, rx: &Receiver<Message>) {
        // Нажатие и последние кадры могли прийти сразу за просьбой остановиться.
        for message in rx.try_iter() {
            match message {
                Message::Command(Command::Save) => drop(self.pressed.get_or_insert((Instant::now(), clock::now()))),
                Message::Video(event) => self.on_video(event),
                Message::Audio(track, event) => self.on_audio(track, event),
                Message::Written(written) => self.on_written(written),
                Message::Command(_) | Message::Kill(..) => {}
            }
        }
        self.save_loudness();
        self.save();
        self.draft_marked("останавливаюсь");
        self.draft_streak();
        while self.writing > 0 {
            match rx.recv() {
                Ok(Message::Written(written)) => self.on_written(written),
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }

    fn on_mark(&mut self) {
        self.marks.add_manual(clock::now());
        self.history.pin(self.marks.pin(&self.rules));
        log::write("метка");
        let detail = match self.marks.count_manual() {
            1 => "Клип начнётся отсюда".to_string(),
            count => format!("Уже {count}, все войдут в клип"),
        };
        self.notify(Tone::Marked, "Метка", &detail);
        sounds::play(Sound::Marked);
    }

    fn on_kill(&mut self, at: i64, kill: Kill) {
        self.marks.add_auto(at, &self.rules);
        // Ноль за раунд: граната добила кого-то уже после смерти, момент прошёл.
        if kill.in_round == 0 {
            return;
        }
        if self.streak.is_some_and(|s| kill.in_round <= s.kills) {
            self.draft_streak();
        }
        self.streak = Some(Streak::grow(self.streak, at, kill.in_round, &self.rules));
        if kill.counts && kill.in_round >= self.settings.draft_kills {
            self.streak_due = Some(Instant::now() + DRAFT_WAIT);
        }
    }

    /// Забытое не пропадает: через время уходит в черновики само.
    fn keep_forgotten(&mut self) {
        if let Some(e) = self.history.take_trouble() {
            log::write(&format!("беда. метку не удержать, диск не принимает: {e}"));
            self.fail("Метку не удержать", "Диск не принимает запись");
            self.draft_marked("спасаю то, что держала метка");
        }
        if self.marks.is_forgotten(clock::now(), &self.rules) {
            self.draft_marked("метка забыта");
        }
        if self.streak_due.is_some_and(|due| Instant::now() >= due) {
            self.draft_streak();
        }
    }

    fn draft_marked(&mut self, why: &str) {
        // Серия, которая ещё ждёт своей минуты, либо войдёт сюда, либо ляжет рядом.
        self.draft_streak();
        let (Some(from), Some(end)) = (self.marks.pin(&self.rules), self.marks.end(&self.rules)) else { return };
        log::write(&format!("{why}, кладу в черновики"));
        let to = end.min(clock::now());
        self.write(from, to, true);
        self.marks.clear_until(clock::now());
        self.history.pin(None);
    }

    fn draft_streak(&mut self) {
        let due = self.streak_due.take();
        let Some(streak) = self.streak.take().filter(|_| due.is_some()) else { return };
        // Метка раньше серии держит и её: серия попадёт в тот же клип.
        if self.marks.pin(&self.rules).is_some_and(|pin| pin <= streak.from) {
            self.marks.hold_until(streak.last + AFTERMATH);
            return;
        }
        log::write(&format!("убийств за раунд: {}, кладу в черновики", streak.kills));
        self.write(streak.from, streak.last + AFTERMATH, true);
    }

    fn on_written(&mut self, Written { result, draft, from, to }: Written) {
        self.writing -= 1;
        match result {
            Ok(saved) => {
                log::write(&format!("{} сохранён: {}", if draft { "черновик" } else { "клип" }, saved.path.display()));
                let title = if draft { "Положил в черновики" } else { "Клип сохранён" };
                self.notify(Tone::Saved, title, &saved.describe());
                if !draft {
                    sounds::play(Sound::Saved);
                }
            }
            Err(why) => {
                log::write(&format!("беда. клип не сохранился: {why}"));
                // Путь длинный и съел бы саму причину, он есть в журнале.
                self.fail("Клип не сохранился", why.rsplit(": ").next().unwrap_or(&why));
                // Этого куска на диске нет, пусть попадёт в следующий клип.
                if !draft && self.saved_until == to {
                    self.saved_until = from;
                }
            }
        }
    }

    fn notify(&self, tone: Tone, title: &str, detail: &str) {
        if self.settings.notices {
            toast::show(Notice { tone, title: title.into(), detail: detail.into(), right: self.settings.notices_right });
        }
    }

    fn fail(&self, title: &str, detail: &str) {
        self.notify(Tone::Failed, title, detail);
        sounds::play(Sound::Failed);
    }

    fn on_video(&mut self, event: VideoEvent) {
        self.last_event = Instant::now();
        match event {
            VideoEvent::Started { size, source } => {
                log::write(&format!("пишу {}x{}, источник: {source}", size.0, size.1));
                self.params = Default::default();
                self.size = size;
                self.source = source;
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
            AudioEvent::Level(at, power) => self.on_level(track, at, power),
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

    /// Слушаем только игру на переднем плане: музыка и ролики на столе моментами не считаются.
    fn on_level(&mut self, track: usize, at: i64, power: f32) {
        let Some(game) = self.scene.current() else { return };
        let zeal = Zeal::from(self.settings.loud_marks);
        let Some(loud_at) = self.loudness.hear(track, &game, at, power, zeal) else { return };
        // CS2 сама говорит об убийствах, её стрельба ничего не добавит.
        let is_game = self.tracks[track].voice() == Voice::Game;
        if is_game && clock::now() - self.cs2_heard.load(Ordering::Relaxed).max(0) < CS2_TALKS {
            return;
        }
        log::write(&format!("громко: {}", self.tracks[track].title()));
        self.marks.add_auto(loud_at, &self.rules);
    }

    fn save_loudness(&mut self) {
        self.loudness_saved = Instant::now();
        let Some(memory) = self.loudness.take_memory() else { return };
        if let Err(e) = std::fs::write(loud::memory_path(&self.home), memory) {
            log::write(&format!("привычная громкость не записалась: {e}"));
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
            self.fail("Запись не идёт", self.alerts.first().unwrap_or_default());
        }
        Ok(())
    }

    fn save(&mut self) {
        let Some((_, to)) = self.pressed.take() else { return };
        let floor = if self.settings.continue_last { self.saved_until } else { i64::MIN };
        let from = self.marks.clip_start(to, &self.rules).max(floor);
        if to - from < FRESH {
            log::write("нового с прошлого клипа ещё нет");
            self.notify(Tone::Marked, "Уже сохранено", "Нового с прошлого клипа ещё нет");
            return;
        }
        if !self.write(from, to, false) {
            log::write("сохранять пока нечего");
            self.fail("Сохранять пока нечего", "Запись только началась");
            return;
        }
        self.saved_until = to;
        // Серия уже в клипе, второй раз в черновики не нужна.
        if self.streak.is_some_and(|s| s.is_inside(from, to)) {
            self.streak = None;
            self.streak_due = None;
        }
        self.marks.clear_until(to);
        self.history.pin(self.marks.pin(&self.rules));
    }

    /// Черновики всегда называются одинаково: по имени уборка узнаёт свои.
    fn naming(&self, folder: PathBuf, draft: bool) -> Naming {
        if draft {
            Naming { folder: drafts::folder(&folder), split_by_game: true, template: clip::USUAL_NAME.into() }
        } else {
            Naming { folder, split_by_game: self.settings.split_by_game, template: self.settings.name_template.clone() }
        }
    }

    /// Отдаёт отрезок на запись. `false` — в памяти его нет.
    fn write(&mut self, from: i64, to: i64, draft: bool) -> bool {
        let mut clips = self.history.cut(from, to);
        let longest = clips.iter().map(Clip::duration).max().unwrap_or(0);
        clips.retain(|c| c.duration() >= SCRAP.min(longest));
        let count = clips.len();
        let game = self.scene.game_since(from).unwrap_or_else(|| "Desktop".into());
        let (date, time) = clock::local_time(".", ".");
        let naming = clip_folders(&self.settings).map(|folder| self.naming(folder, draft));
        let sent = count > 0 && self.writer.send(Job { clips, game, at: Moment { date, time }, draft, from, to, naming }).is_ok();
        self.writing += if sent { count } else { 0 };
        sent
    }
}

fn rules(s: &Settings) -> marks::Rules {
    marks::Rules::new(s.clip_seconds, s.longest_clip_seconds, s.lead_seconds, s.forget_minutes)
}

/// Пишет клипы в стороне, чтобы медленный диск не задержал запись.
fn start_writer(tracks: &[Track], done: Sender<Message>) -> Sender<Job> {
    let formats: Vec<_> = tracks
        .iter()
        .map(|t| AudioFormat { title: t.title(), channels: t.channels(), bytes_per_second: t.bytes_per_second() })
        .collect();
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        for job in rx {
            let many = job.clips.len() > 1;
            for (i, clip) in job.clips.iter().enumerate() {
                let result = write_anywhere(&job, many.then_some(i + 1), clip, &formats);
                if done.send(Message::Written(Written { result, draft: job.draft, from: job.from, to: job.to })).is_err() {
                    return;
                }
            }
        }
    });
    tx
}

fn write_anywhere(job: &Job, part: Option<usize>, clip: &Clip, formats: &[AudioFormat]) -> Result<Saved, String> {
    let mut errors = Vec::new();
    for naming in &job.naming {
        let path = naming.free_path(&job.game, &job.at, part);
        match clip::write(&path, clip, formats) {
            Ok(bytes) => {
                return Ok(Saved { path, game: job.game.clone(), seconds: clip.duration() / SECOND, bytes });
            }
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    Err(errors.join("; "))
}

impl Saved {
    /// «Counter-Strike 2 · 1:04 · 187 МБ»
    fn describe(&self) -> String {
        let megabytes = (self.bytes as f64 / 1e6).round().max(1.0);
        format!("{} · {}:{:02} · {megabytes} МБ", self.game, self.seconds / 60, self.seconds % 60)
    }
}

/// Раз в секунду обновляет состояние для окна и значка в трее.
struct Pulse {
    at: Instant,
    beat: u64,
    encoded: u64,
}

impl Pulse {
    fn new() -> Self {
        Self { at: Instant::now(), beat: 0, encoded: 0 }
    }

    fn tick(&mut self, engine: &Engine) {
        const EVERY: Duration = Duration::from_secs(1);
        let passed = self.at.elapsed();
        let Some(board) = engine.board.as_ref().filter(|_| passed >= EVERY) else { return };
        let encoded = engine.video.control.encoded.load(Ordering::Relaxed);
        board.write(&Status {
            beat: self.beat,
            width: engine.size.0,
            height: engine.size.1,
            fps: ((encoded - self.encoded) as f64 / passed.as_secs_f64()).round() as u32,
            source: engine.source.into(),
            game: engine.scene.current(),
            held_seconds: engine.history.held() / SECOND,
            memory_mb: engine.history.bytes() / 1_000_000,
            marked: engine.marks.count_manual() > 0,
            trouble: engine.alerts.first().map(String::from),
        });
        *self = Self { at: Instant::now(), beat: self.beat + 1, encoded };
    }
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
