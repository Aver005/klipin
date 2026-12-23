//! Захват звука через WASAPI: по потоку на дорожку. Пропало устройство, закрылся Discord или
//! сменился микрофон по умолчанию — поток сам открывает источник заново.

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{implement, Interface, Ref, Result, HRESULT};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, BLOB, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::{VARENUM, VT_BLOB};

use super::aac_encoder::AacEncoder;
use super::{clock, processes};
use crate::history::{AudioPacket, SECOND};
use crate::loud::{self, Voice};
use crate::sound::{MonoMix, Timeline, RATE};

/// Как часто проверяем, не сменился ли источник.
const CHECK_SOURCE: Duration = Duration::from_secs(3);
const REOPEN: Duration = Duration::from_secs(1);
/// Столько полной цифровой тишины от микрофона это уже поломка, а не молчание.
const DEAD_MICROPHONE: Duration = Duration::from_secs(60);
/// Звук приходит с опозданием, поэтому тишиной заполняем не до самого «сейчас».
const LATENCY: i64 = SECOND / 10;

#[derive(Clone, Debug, PartialEq)]
pub enum Track {
    Microphone,
    /// Программа для разговоров, например `Discord.exe`.
    Voice(String),
    /// Весь звук компа, кроме программы для разговоров.
    Rest(String),
}

impl Track {
    pub fn title(&self) -> String {
        match self {
            Track::Microphone => "Микрофон".into(),
            Track::Voice(exe) => exe.trim_end_matches(".exe").into(),
            Track::Rest(_) => "Игра и система".into(),
        }
    }

    pub fn voice(&self) -> Voice {
        if matches!(self, Track::Rest(_)) {
            Voice::Game
        } else {
            Voice::Person
        }
    }

    pub fn channels(&self) -> u16 {
        if *self == Track::Microphone {
            1
        } else {
            2
        }
    }

    pub fn bytes_per_second(&self) -> u32 {
        if *self == Track::Microphone {
            16_000
        } else {
            24_000
        }
    }

    /// Откуда дорожка берёт звук прямо сейчас.
    fn source(&self) -> Result<Source> {
        Ok(match self {
            Track::Microphone => Source::Device(default_microphone()?),
            Track::Voice(exe) => processes::find_root(exe).map_or(Source::Nothing, Source::Only),
            // Без Discord исключаем самих себя: режим «всё, кроме» требует какой-нибудь процесс.
            Track::Rest(exe) => Source::AllExcept(processes::find_root(exe).unwrap_or(std::process::id())),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Source {
    Nothing,
    Device(String),
    Only(u32),
    AllExcept(u32),
}

pub enum AudioEvent {
    Packet(AudioPacket),
    /// Громкость кусочка дорожки: время и мощность.
    Level(i64, f32),
    Trouble(String),
    Fine,
}

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn default_microphone() -> Result<String> {
    unsafe {
        let id = devices()?.GetDefaultAudioEndpoint(eCapture, eConsole)?.GetId()?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok(text)
    }
}

fn wave_format() -> WAVEFORMATEX {
    const CHANNELS: u16 = 2;
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: CHANNELS,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: RATE as u32 * CHANNELS as u32 * 2,
        nBlockAlign: CHANNELS * 2,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(Mutex<Option<Sender<()>>>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _op: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        if let Some(tx) = self.0.lock().unwrap().take() {
            let _ = tx.send(());
        }
        Ok(())
    }
}

fn process_client(pid: u32, mode: PROCESS_LOOPBACK_MODE) -> Result<IAudioClient> {
    unsafe {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: mode },
            },
        };
        // Не освобождаем: Drop у PROPVARIANT попытался бы вернуть Windows память с нашего стека.
        let value = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VARENUM(VT_BLOB.0),
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 {
                        blob: BLOB {
                            cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                            pBlobData: &mut params as *mut _ as *mut u8,
                        },
                    },
                }),
            },
        });
        let (tx, rx) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(Mutex::new(Some(tx))).into();
        let operation =
            ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*value), &handler)?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| windows::core::Error::new(HRESULT(-1), "Windows не ответила на запрос звука"))?;
        let mut status = HRESULT(0);
        let mut client = None;
        operation.GetActivateResult(&mut status, &mut client)?;
        status.ok()?;
        client.ok_or_else(|| windows::core::Error::new(HRESULT(-1), "Windows не отдала звук"))?.cast()
    }
}

/// Открытый источник. При закрытии останавливается сам.
struct Input {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

impl Input {
    fn open(source: &Source) -> Result<Option<Self>> {
        unsafe {
            let (client, loopback) = match source {
                Source::Nothing => return Ok(None),
                Source::Device(id) => {
                    let device = devices()?.GetDevice(&windows::core::HSTRING::from(id.as_str()))?;
                    (device.Activate(CLSCTX_ALL, None)?, false)
                }
                Source::Only(pid) => (process_client(*pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)?, true),
                Source::AllExcept(pid) => (process_client(*pid, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE)?, true),
            };
            let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if loopback {
                flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }
            // Полсекунды запаса: читаем каждые 10 мс, но игра может занять процессор.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND / 2, 0, &wave_format(), None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Some(Self { client, capture }))
        }
    }

    /// Отдаёт всё, что накопилось: время первого отсчёта и стерео.
    fn read(&self, mut each: impl FnMut(i64, &[i16])) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags, mut at) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut at))?;
                let count = frames as usize * 2;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    each(at as i64, &vec![0; count]);
                } else {
                    each(at as i64, std::slice::from_raw_parts(data.cast(), count));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
            Ok(())
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioCapture {
    pub fn start(track: Track, send: impl Fn(AudioEvent) -> bool + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let shared = stop.clone();
        let thread = std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let encoder = match AacEncoder::new(track.channels(), track.bytes_per_second()) {
                Ok(encoder) => encoder,
                Err(e) => {
                    send(AudioEvent::Trouble(format!("кодировщик звука: {}", e.message())));
                    return;
                }
            };
            Recorder { timeline: Timeline::new(track.channels() as usize), mono: MonoMix::default(), track, encoder, send }
                .run(&shared);
        });
        Self { stop, thread: Some(thread) }
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Recorder<S> {
    track: Track,
    timeline: Timeline,
    mono: MonoMix,
    encoder: AacEncoder,
    send: S,
}

impl<S: Fn(AudioEvent) -> bool> Recorder<S> {
    fn run(mut self, stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            if let Err(e) = self.record(stop) {
                (self.send)(AudioEvent::Trouble(e.message()));
                self.wait(stop, REOPEN);
                // Сломаться мог и сам кодировщик, а после ошибки он не оживает.
                if let Ok(fresh) = AacEncoder::new(self.track.channels(), self.track.bytes_per_second()) {
                    self.encoder = fresh;
                }
            }
        }
    }

    /// Пишет один источник. `Ok` — он сменился или попросили остановиться.
    fn record(&mut self, stop: &AtomicBool) -> Result<()> {
        let source = self.track.source()?;
        let input = Input::open(&source)?;
        let mut announced = false;
        let mut checked = Instant::now();
        let mut heard = Instant::now();
        let mut dead = false;
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
            if let Some(input) = &input {
                input.read(|at, stereo| {
                    if stereo.iter().any(|&s| s != 0) {
                        heard = Instant::now();
                    }
                    if self.track == Track::Microphone {
                        self.timeline.push(at, &self.mono.mix(stereo));
                    } else {
                        self.timeline.push(at, stereo);
                    }
                })?;
            }
            self.timeline.fill(clock::now() - LATENCY);
            self.flush()?;
            if !announced {
                (self.send)(AudioEvent::Fine);
                announced = true;
            }
            let silent = self.track == Track::Microphone && heard.elapsed() > DEAD_MICROPHONE;
            if silent != dead {
                dead = silent;
                (self.send)(if dead {
                    AudioEvent::Trouble("полная тишина больше минуты".into())
                } else {
                    AudioEvent::Fine
                });
            }
            if checked.elapsed() > CHECK_SOURCE {
                checked = Instant::now();
                if self.track.source()? != source {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Источника нет, но дорожка идёт дальше тишиной.
    fn wait(&mut self, stop: &AtomicBool, time: Duration) {
        let started = Instant::now();
        while started.elapsed() < time && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
            self.timeline.fill(clock::now() - LATENCY);
            let _ = self.flush();
        }
    }

    fn flush(&mut self) -> Result<()> {
        while let Some((at, block)) = self.timeline.take_block() {
            (self.send)(AudioEvent::Level(at, loud::power(&block)));
            self.encoder.encode(&block, at, |packet| {
                (self.send)(AudioEvent::Packet(packet));
            })?;
        }
        Ok(())
    }
}
