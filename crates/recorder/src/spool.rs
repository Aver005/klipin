//! Сжатые данные: либо в памяти, либо во временном файле. На диск уходит только то,
//! что держит метка и что старше обычной памяти.

use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

/// Файл исчезает сам, когда его закрыли, даже если программа упала.
#[derive(Debug)]
pub struct Spool {
    file: File,
}

impl Spool {
    pub fn create(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        // Прошлый файл может ещё читать недописанный клип, поэтому имя каждый раз новое.
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(".klipin-{}-{number}.tmp", std::process::id()));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(path)?;
        Ok(Self { file })
    }

    fn write_all(&self, mut data: &[u8], mut at: u64) -> io::Result<()> {
        while !data.is_empty() {
            let written = self.file.seek_write(data, at)?;
            if written == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            data = &data[written..];
            at += written as u64;
        }
        Ok(())
    }

    fn read_all(&self, length: usize, mut at: u64) -> io::Result<Vec<u8>> {
        let mut data = vec![0; length];
        let mut rest = &mut data[..];
        while !rest.is_empty() {
            let read = self.file.seek_read(rest, at)?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            at += read as u64;
            rest = &mut rest[read..];
        }
        Ok(data)
    }
}

#[derive(Clone, Debug)]
pub enum Data {
    Memory(Arc<[u8]>),
    Disk { spool: Arc<Spool>, at: u64, length: usize },
}

impl From<Vec<u8>> for Data {
    fn from(data: Vec<u8>) -> Self {
        Data::Memory(data.into())
    }
}

impl Data {
    pub fn len(&self) -> usize {
        match self {
            Data::Memory(data) => data.len(),
            Data::Disk { length, .. } => *length,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn in_memory(&self) -> usize {
        if matches!(self, Data::Memory(_)) {
            self.len()
        } else {
            0
        }
    }

    pub fn load(&self) -> io::Result<Cow<'_, [u8]>> {
        match self {
            Data::Memory(data) => Ok(Cow::Borrowed(data)),
            Data::Disk { spool, at, length } => spool.read_all(*length, *at).map(Cow::Owned),
        }
    }

    /// Переезжает на диск. При ошибке остаётся в памяти целым.
    pub fn move_to(&mut self, spool: &Arc<Spool>, at: u64) -> io::Result<()> {
        if let Data::Memory(data) = self {
            spool.write_all(data, at)?;
            *self = Data::Disk { spool: spool.clone(), at, length: data.len() };
        }
        Ok(())
    }
}
