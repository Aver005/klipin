//! Захват из драйвера NVIDIA (NvFBC), тот же путь, что у ShadowPlay: кадр не покидает
//! видеопамять, в игру ничего не внедряется. Описания структур и смещения взяты из rbuf.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::{s, Interface, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D9::{
    Direct3DCreate9Ex, IDirect3DDevice9Ex, IDirect3DSurface9, D3DCREATE_DISABLE_PSGP_THREADING, D3DCREATE_FPU_PRESERVE,
    D3DCREATE_HARDWARE_VERTEXPROCESSING, D3DCREATE_MULTITHREADED, D3DCREATE_NOWINDOWCHANGES, D3DDEVTYPE_HAL, D3DFMT_UNKNOWN,
    D3DFORMAT, D3DPOOL_DEFAULT, D3DPRESENT_PARAMETERS, D3DSWAPEFFECT_DISCARD, D3DTEXF_NONE, D3D_SDK_VERSION,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

use super::nvenc::InputFormat;
use super::screens::Screen;
use super::video::{Grab, Grabber, POOL};

const DLL_VERSION: u32 = 0x70;

/// `NVFBC_STRUCT_VERSION`: the struct size, its version and the API version in one word.
const fn struct_version(size: usize, ver: u32) -> u32 {
    size as u32 | ver << 16 | DLL_VERSION << 24
}

/// Ключ, без которого драйвер на GeForce отказывает. Подставляет `build.rs`, в репозитории его нет.
const KEY: Option<[u32; 4]> = include!(concat!(env!("OUT_DIR"), "/nvfbc_key.rs"));

/// Собрана ли программа с ключом. Без него драйвер незачем и спрашивать.
pub const HAS_KEY: bool = KEY.is_some();

/// `NVFBC_TO_DX9_VID`: capture into the caller's Direct3D 9 surfaces.
const INTERFACE_DX9: u32 = 0x2003;
/// `NVFBC_TODX9VID_NV12`: the driver converts to NV12 itself, into NV12 surfaces.
const MODE_NV12: u32 = 1;
/// The whole frame as it is, without scaling.
const GRAB_FULL: u32 = 0;
/// Setup flag bit 0: draw the hardware cursor into the frame.
const SETUP_WITH_CURSOR: u32 = 0x1;
/// Grab flag `NVFBC_TODX9VID_NOWAIT`: return the newest frame at once (see the module comment).
const GRAB_NOWAIT: u32 = 0x1;
/// Больше трёх драйвер не принимает: с восемью процесс молча падает.
const BUFFERS: usize = 3;

#[repr(C)]
struct CreateParams {
    version: u32,
    interface_type: u32,
    max_width: u32,
    max_height: u32,
    device: *mut c_void,
    private_data: *const c_void,
    private_data_size: u32,
    interface_version: u32,
    object: *mut c_void,
    adapter_idx: u32,
    nvfbc_version: u32,
    cuda_ctx: *mut c_void,
    /// Захват одного процесса, здесь не нужен.
    pid_data: *const c_void,
    pid_data_size: u32,
    reserved: [u32; 55],
    reserved_ptrs: [*mut c_void; 27],
}
const _: () = assert!(std::mem::size_of::<CreateParams>() == 512);
const _: () = assert!(std::mem::offset_of!(CreateParams, device) == 0x10 && std::mem::offset_of!(CreateParams, object) == 0x28);
const _: () =
    assert!(std::mem::offset_of!(CreateParams, pid_data) == 0x40 && std::mem::offset_of!(CreateParams, pid_data_size) == 0x48);

/// `NVFBC_TODX9VID_SETUP_PARAMS_V3`. Offsets from the checks in `NvFBCToDx9Vid_v3::NvFBCToDx9VidSetUp`.
#[repr(C)]
struct Dx9SetupParams {
    version: u32,
    /// Bit 0 hardware cursor, 1 stereo, 2 difference map, 3 separate cursor, 5 classification map.
    flags: u32,
    mode: u32,
    buffer_count: u32,
    diff_map_block_size: u32,
    stereo_format: u32,
    diff_map_size: u32,
    classification_map_size: u32,
    classification_stamp_width: u32,
    classification_stamp_height: u32,
    diff_maps: *mut c_void,
    classification_maps: *mut c_void,
    buffers: *const OutBuffer,
    cursor_event: *mut c_void,
    reserved: [u32; 46],
    reserved_ptrs: [*mut c_void; 32],
}
const _: () = assert!(std::mem::size_of::<Dx9SetupParams>() == 512);
const _: () =
    assert!(std::mem::offset_of!(Dx9SetupParams, buffer_count) == 0xc && std::mem::offset_of!(Dx9SetupParams, buffers) == 0x38);

/// `NVFBC_TODX9VID_OUT_BUF`: a surface per eye; only the first is used.
#[repr(C)]
struct OutBuffer {
    primary: *mut c_void,
    secondary: *mut c_void,
}

/// `NVFBC_TODX9VID_GRAB_FRAME_PARAMS`.
#[repr(C)]
struct Dx9GrabParams {
    version: u32,
    flags: u32,
    target_width: u32,
    target_height: u32,
    start_x: u32,
    start_y: u32,
    grab_mode: u32,
    buffer_index: u32,
    info: *mut GrabInfo,
    wait_ms: u32,
    reserved: [u32; 57],
    reserved_ptrs: [*mut c_void; 30],
}
const _: () = assert!(std::mem::size_of::<Dx9GrabParams>() == 512);
const _: () = assert!(std::mem::offset_of!(Dx9GrabParams, info) == 0x20);

/// `NvFBCFrameGrabInfo`. The driver writes it; it is padded here so a newer, larger layout still
/// lands inside it.
#[repr(C)]
#[derive(Clone, Copy)]
struct GrabInfo {
    width: u32,
    height: u32,
    buffer_width: u32,
    reserved: u32,
    overlay_active: i32,
    must_recreate: i32,
    first_buffer: i32,
    hw_mouse_visible: i32,
    protected_content: i32,
    driver_internal_error: u32,
    stereo: i32,
    igpu_capture: i32,
    source_pid: u32,
    reserved3: u32,
    flags: u32,
    wait_mode_used: u32,
    padding: [u32; 48],
}

// Vtable slots of the Direct3D 9 capture object (`INvFBCToDx9Vid`), found by following the
// object's vtable to the functions named in NvFBC64.dll's log strings.
const SLOT_SETUP: usize = 0;
const SLOT_GRAB: usize = 1;
const SLOT_RELEASE: usize = 3;

/// Код «режим экрана сменился»: сеанс уже мёртв, ждать нечего.
const INVALIDATED: i32 = -3;
/// Код «на экране защищённое содержимое».
const PROTECTED: i32 = -4;
const PROTECTED_BLINK: Duration = Duration::from_secs(1);
/// `MAKEFOURCC('N', 'V', '1', '2')`.
const D3DFMT_NV12: D3DFORMAT = D3DFORMAT(u32::from_le_bytes(*b"NV12"));

fn describe(code: i32) -> String {
    let name = match code {
        -1 => "общая ошибка",
        -2 => "неверный параметр",
        INVALIDATED => "режим экрана сменился",
        PROTECTED => "на экране защищённое содержимое",
        -5 => "отказ драйвера",
        -7 => "не поддерживается",
        -9 => "драйвер не подходит",
        -10 => "платформа не поддерживается",
        -12 => "неверный указатель",
        -13 => "неверная версия структуры",
        -15 => "не хватает прав",
        -18 => "экран не на карте NVIDIA",
        -19 => "захват не настроен",
        -20 => "захват выключен драйвером",
        _ => "неизвестная ошибка",
    };
    format!("NvFBC: {name} ({code})")
}

fn text(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("{what}: {}", e.message())
}

type CreateEx = unsafe extern "system" fn(*mut CreateParams) -> i32;

unsafe fn symbol<T>(m: HMODULE, name: PCSTR) -> Result<T, String> {
    let f = GetProcAddress(m, name).ok_or_else(|| format!("в драйвере нет {}", name.display()))?;
    Ok(std::mem::transmute_copy(&f))
}

fn create_device(screen: &Screen) -> Result<IDirect3DDevice9Ex, String> {
    unsafe {
        let d3d = Direct3DCreate9Ex(D3D_SDK_VERSION).map_err(text("Direct3D 9"))?;
        // Экран выбирает именно это устройство: номер монитора драйвер здесь не смотрит.
        let adapter = (0..d3d.GetAdapterCount())
            .find(|&i| d3d.GetAdapterMonitor(i) == screen.monitor())
            .ok_or("Direct3D 9: монитор не найден")?;
        let mut present = D3DPRESENT_PARAMETERS {
            BackBufferWidth: 1,
            BackBufferHeight: 1,
            BackBufferFormat: D3DFMT_UNKNOWN,
            BackBufferCount: 1,
            SwapEffect: D3DSWAPEFFECT_DISCARD,
            hDeviceWindow: GetDesktopWindow(),
            Windowed: true.into(),
            ..Default::default()
        };
        // Без DISABLE_PSGP_THREADING драйвер держит свой поток, который впустую крутит ядро.
        let flags = D3DCREATE_HARDWARE_VERTEXPROCESSING
            | D3DCREATE_FPU_PRESERVE
            | D3DCREATE_MULTITHREADED
            | D3DCREATE_NOWINDOWCHANGES
            | D3DCREATE_DISABLE_PSGP_THREADING;
        let mut device = None;
        d3d.CreateDeviceEx(
            adapter,
            D3DDEVTYPE_HAL,
            GetDesktopWindow(),
            flags as u32,
            &mut present,
            std::ptr::null_mut(),
            &mut device,
        )
        .map_err(text("устройство Direct3D 9"))?;
        device.ok_or_else(|| "устройство Direct3D 9 не создано".into())
    }
}

fn surfaces(device: &IDirect3DDevice9Ex, (w, h): (u32, u32), count: usize) -> Result<Vec<IDirect3DSurface9>, String> {
    (0..count)
        .map(|_| unsafe {
            let mut surface = None;
            device
                .CreateOffscreenPlainSurface(w, h, D3DFMT_NV12, D3DPOOL_DEFAULT, &mut surface, std::ptr::null_mut())
                .map_err(text("поверхность NV12"))?;
            surface.ok_or_else(|| "поверхность NV12 не создана".to_string())
        })
        .collect()
}

struct Session {
    object: *mut c_void,
}

impl Session {
    unsafe fn slot<T>(&self, i: usize) -> T {
        let vtable = *(self.object as *const *const *const c_void);
        std::mem::transmute_copy(&*vtable.add(i))
    }

    fn open(device: &IDirect3DDevice9Ex, targets: &[IDirect3DSurface9]) -> Result<Self, String> {
        let key = KEY.ok_or("сборка без ключа NvFBC")?;
        // SAFETY: структуры из целых и указателей, нули для них — начальное состояние.
        let (mut p, mut setup): (CreateParams, Dx9SetupParams) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        let create: CreateEx = unsafe {
            let m = LoadLibraryA(s!("NvFBC64.dll")).map_err(|_| "нет NvFBC64.dll, нужен драйвер NVIDIA")?;
            symbol(m, s!("NvFBC_CreateEx"))?
        };
        p.version = struct_version(std::mem::size_of::<CreateParams>(), 2);
        p.interface_type = INTERFACE_DX9;
        p.device = device.as_raw();
        p.private_data = key.as_ptr().cast();
        p.private_data_size = std::mem::size_of_val(&key) as u32;
        let r = unsafe { create(&mut p) };
        if r != 0 || p.object.is_null() {
            return Err(describe(r));
        }
        let session = Session { object: p.object };

        let out: Vec<OutBuffer> =
            targets.iter().map(|s| OutBuffer { primary: s.as_raw(), secondary: std::ptr::null_mut() }).collect();
        setup.version = struct_version(std::mem::size_of::<Dx9SetupParams>(), 3);
        setup.flags = SETUP_WITH_CURSOR;
        setup.mode = MODE_NV12;
        setup.buffer_count = out.len() as u32;
        setup.buffers = out.as_ptr();
        let call: unsafe extern "system" fn(*mut c_void, *mut Dx9SetupParams) -> i32 = unsafe { session.slot(SLOT_SETUP) };
        match unsafe { call(session.object, &mut setup) } {
            0 => Ok(session),
            r => Err(describe(r)),
        }
    }

    /// Кладёт свежий кадр в поверхность `index` и возвращает его описание.
    fn grab(&self, index: usize) -> Result<GrabInfo, i32> {
        // SAFETY: см. `open`.
        let (mut p, mut info): (Dx9GrabParams, GrabInfo) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        p.version = struct_version(std::mem::size_of::<Dx9GrabParams>(), 1);
        p.flags = GRAB_NOWAIT;
        p.grab_mode = GRAB_FULL;
        p.buffer_index = index as u32;
        p.info = &mut info;
        let call: unsafe extern "system" fn(*mut c_void, *mut Dx9GrabParams) -> i32 = unsafe { self.slot(SLOT_GRAB) };
        match unsafe { call(self.object, &mut p) } {
            0 => Ok(info),
            r => Err(r),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "system" fn(*mut c_void) -> i32 = self.slot(SLOT_RELEASE);
            release(self.object);
        }
    }
}

/// Кадр драйвер кладёт в одну из трёх своих поверхностей, оттуда он копируется в видеопамяти
/// в набор кодировщика: B-кадрам нужно держать больше трёх кадров сразу.
pub struct DriverGrabber {
    session: Session,
    device: IDirect3DDevice9Ex,
    targets: Vec<IDirect3DSurface9>,
    pool: Vec<IDirect3DSurface9>,
    size: (u32, u32),
    next: usize,
    failures: u32,
    failing_since: Option<Instant>,
}

impl DriverGrabber {
    pub fn open(screen: &Screen) -> Result<Self, String> {
        let device = create_device(screen)?;
        let targets = surfaces(&device, screen.size, BUFFERS)?;
        let session = Session::open(&device, &targets)?;
        let mut last = 0;
        for _ in 0..25 {
            match session.grab(0) {
                Ok(info) if info.width > 0 && info.height > 0 => {
                    let size = (info.width & !1, info.height & !1);
                    let pool = surfaces(&device, size, POOL)?;
                    // Кадр меньше экрана: свои поверхности тоже нужны ровно под него.
                    let targets = surfaces(&device, size, BUFFERS)?;
                    drop(session);
                    let session = Session::open(&device, &targets)?;
                    return Ok(Self { session, device, targets, pool, size, next: 0, failures: 0, failing_since: None });
                }
                Ok(_) => {}
                Err(code) => last = code,
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(format!("первый кадр не пришёл, {}", describe(last)))
    }
}

impl Grabber for DriverGrabber {
    fn name(&self) -> &'static str {
        "драйвер NVIDIA"
    }

    fn device(&self) -> *mut c_void {
        self.device.as_raw()
    }

    fn surfaces(&self) -> Vec<*mut c_void> {
        self.pool.iter().map(|s| s.as_raw()).collect()
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn format(&self) -> InputFormat {
        InputFormat::Nv12
    }

    fn grab(&mut self, slot: usize) -> Grab {
        let info = match self.session.grab(self.next) {
            Ok(info) => info,
            Err(code) => {
                self.failures += 1;
                let since = *self.failing_since.get_or_insert_with(Instant::now);
                // Защищённое видео мелькает на долю секунды: из-за него не рвём отрезок сразу.
                let lost = match code {
                    INVALIDATED => true,
                    PROTECTED => since.elapsed() > PROTECTED_BLINK,
                    _ => self.failures > 10,
                };
                return if lost { Grab::Lost(describe(code)) } else { Grab::Skip };
            }
        };
        self.failures = 0;
        self.failing_since = None;
        if info.must_recreate != 0 {
            return Grab::Lost("NvFBC просит начать заново".into());
        }
        if (info.width & !1, info.height & !1) != self.size {
            return Grab::Lost("сменился размер кадра".into());
        }
        let source = &self.targets[self.next];
        self.next = (self.next + 1) % self.targets.len();
        match unsafe { self.device.StretchRect(source, std::ptr::null(), &self.pool[slot], std::ptr::null(), D3DTEXF_NONE) } {
            Ok(()) => Grab::Frame,
            Err(e) => Grab::Lost(format!("копия кадра: {}", e.message())),
        }
    }
}
