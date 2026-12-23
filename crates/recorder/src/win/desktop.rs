//! Запасной захват средствами Windows (Desktop Duplication). Нужен, если драйвер NVIDIA
//! перестал пускать к себе. Курсор в кадр не попадает.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{ID3D11Texture2D, D3D11_BIND_RENDER_TARGET};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{IDXGIOutput1, IDXGIOutputDuplication, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO};

use super::d3d::Gpu;
use super::nvenc::InputFormat;
use super::screens::Screen;
use super::video::{Grab, Grabber, POOL};

pub struct DesktopGrabber {
    gpu: Gpu,
    duplication: IDXGIOutputDuplication,
    /// Последний кадр: на неподвижном экране Windows новых не присылает.
    latest: ID3D11Texture2D,
    pool: Vec<ID3D11Texture2D>,
    size: (u32, u32),
}

impl DesktopGrabber {
    pub fn open(screen: &Screen) -> Result<Self, String> {
        let text = |e: windows::core::Error| format!("захват Windows: {}", e.message());
        let gpu = Gpu::new(&screen.adapter).map_err(text)?;
        let output: IDXGIOutput1 = screen.output.cast().map_err(text)?;
        let duplication = unsafe { output.DuplicateOutput(&gpu.device) }.map_err(text)?;
        let mode = unsafe { duplication.GetDesc() }.ModeDesc;
        let size = (mode.Width & !1, mode.Height & !1);
        let texture = || gpu.texture(mode.Width, mode.Height, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET).map_err(text);
        let latest = texture()?;
        let pool = (0..POOL).map(|_| texture()).collect::<Result<_, _>>()?;
        let mut grabber = Self { gpu, duplication, latest, pool, size };
        let deadline = Instant::now() + Duration::from_secs(1);
        while !grabber.refresh(50)? {
            if Instant::now() > deadline {
                return Err("захват Windows: первый кадр не пришёл".into());
            }
        }
        Ok(grabber)
    }

    /// Забирает новый кадр, если он есть.
    fn refresh(&mut self, wait_ms: u32) -> Result<bool, String> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        match unsafe { self.duplication.AcquireNextFrame(wait_ms, &mut info, &mut resource) } {
            Ok(()) => {
                if let Some(frame) = resource.and_then(|r| r.cast::<ID3D11Texture2D>().ok()) {
                    unsafe { self.gpu.context.CopyResource(&self.latest, &frame) };
                }
                let _ = unsafe { self.duplication.ReleaseFrame() };
                Ok(true)
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => Ok(false),
            Err(e) => Err(format!("захват Windows: {}", e.message())),
        }
    }
}

impl Grabber for DesktopGrabber {
    fn name(&self) -> &'static str {
        "захват Windows"
    }

    fn is_spare(&self) -> bool {
        true
    }

    fn device(&self) -> *mut c_void {
        self.gpu.device.as_raw()
    }

    fn surfaces(&self) -> Vec<*mut c_void> {
        self.pool.iter().map(|t| t.as_raw()).collect()
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn format(&self) -> InputFormat {
        InputFormat::Bgra
    }

    fn grab(&mut self, slot: usize) -> Grab {
        if let Err(why) = self.refresh(0) {
            return Grab::Lost(why);
        }
        unsafe { self.gpu.context.CopyResource(&self.pool[slot], &self.latest) };
        Grab::Frame
    }
}
