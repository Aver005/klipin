//! Устройство Direct3D 11 для запасного захвата и приоритет в очереди видеокарты.

use windows::core::{Interface, Result};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D, D3D11_BIND_FLAG,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;

#[derive(Clone)]
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

impl Gpu {
    pub fn new(adapter: &IDXGIAdapter1) -> Result<Gpu> {
        unsafe {
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                // No driver worker thread: klipin issues a handful of calls per frame, and NVIDIA's
                // worker spins waiting for them. Measured (xperf): klipin's CPU time under NvFBC went
                // from 6 to 8% of one logical CPU to 4 to 5% with this flag.
                D3D11_CREATE_DEVICE_BGRA_SUPPORT
                    | D3D11_CREATE_DEVICE_VIDEO_SUPPORT
                    | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.unwrap();
            let context = context.unwrap();
            // Capture callbacks, the converter and the encoder use the device from different threads.
            let mt: ID3D11Multithread = context.cast()?;
            let _ = mt.SetMultithreadProtected(true);
            Ok(Gpu { device, context })
        }
    }

    pub fn texture(&self, width: u32, height: u32, format: DXGI_FORMAT, bind: D3D11_BIND_FLAG) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut t = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut t))? };
        Ok(t.unwrap())
    }
}

/// Puts this process in the realtime GPU scheduling class (`D3DKMTSetProcessSchedulingPriorityClass`,
/// falling back to high), so its capture and encoding work is not queued behind a GPU-bound game.
/// Windows grants it to normal, non-elevated processes on the test machine.
pub fn raise_gpu_priority() -> std::result::Result<(), u32> {
    use windows::core::s;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
    use windows::Win32::System::Threading::GetCurrentProcess;
    const HIGH: i32 = 4;
    const REALTIME: i32 = 5;
    unsafe {
        let m = LoadLibraryA(s!("gdi32.dll")).map_err(|e| e.code().0 as u32)?;
        let f = GetProcAddress(m, s!("D3DKMTSetProcessSchedulingPriorityClass")).ok_or(0xC000_0139u32)?;
        let set: unsafe extern "system" fn(HANDLE, i32) -> i32 = std::mem::transmute(f);
        match set(GetCurrentProcess(), REALTIME) {
            0 => Ok(()),
            _ => match set(GetCurrentProcess(), HIGH) {
                0 => Ok(()),
                status => Err(status as u32),
            },
        }
    }
}
