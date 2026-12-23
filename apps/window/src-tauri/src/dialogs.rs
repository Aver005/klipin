//! Окна выбора папки и файла, как в Проводнике.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
    SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Result, w};

/// `None` — закрыли, ничего не выбрав.
pub fn pick_folder(owner: isize, start: &Path) -> std::result::Result<Option<PathBuf>, String> {
    pick(owner, |dialog| unsafe {
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(w!("Куда сохранять клипы"))?;
        // Прежней папки может уже не быть, тогда окно откроется где обычно.
        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None) {
            let _ = dialog.SetFolder(&folder);
        }
        Ok(())
    })
}

pub fn pick_sound(owner: isize) -> std::result::Result<Option<PathBuf>, String> {
    pick(owner, |dialog| unsafe {
        dialog.SetOptions(FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(w!("Свой звук"))?;
        dialog.SetFileTypes(&[
            COMDLG_FILTERSPEC { pszName: w!("Звуки"), pszSpec: w!("*.mp3;*.wav;*.flac;*.m4a;*.aac;*.ogg;*.opus;*.wma") },
            COMDLG_FILTERSPEC { pszName: w!("Все файлы"), pszSpec: w!("*.*") },
        ])
    })
}

fn pick(owner: isize, prepare: impl FnOnce(&IFileOpenDialog) -> Result<()>) -> std::result::Result<Option<PathBuf>, String> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|e| e.message())?;
        let picked = show(owner, prepare).map_err(|e| e.message());
        CoUninitialize();
        picked
    }
}

unsafe fn show(owner: isize, prepare: impl FnOnce(&IFileOpenDialog) -> Result<()>) -> Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        prepare(&dialog)?;
        match dialog.Show(Some(HWND(owner as _))) {
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path.ok().map(PathBuf::from))
    }
}
