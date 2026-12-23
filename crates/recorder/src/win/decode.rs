//! Чтение звукового файла силами Windows: mp3, wav, flac, m4a, wma и всё, для чего у неё есть
//! расшифровщик.

use std::path::Path;

use windows::core::{Result, HSTRING};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::tones::RATE;

/// Дольше для сигнала незачем: он догонял бы следующий.
const LONGEST_SECONDS: usize = 6;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

/// Первые секунды файла: стерео, 48 кГц, 16 бит.
pub fn read(path: &Path) -> std::result::Result<Vec<i16>, String> {
    read_pcm(path).map_err(|e| format!("не понимаю такой файл: {}", e.message()))
}

fn read_pcm(path: &Path) -> Result<Vec<i16>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(AUDIO, true)?;
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        wanted.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        wanted.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        wanted.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        reader.SetCurrentMediaType(AUDIO, None, &wanted)?;

        let limit = RATE as usize * 2 * LONGEST_SECONDS;
        let mut samples: Vec<i16> = Vec::new();
        while samples.len() < limit {
            let (mut flags, mut sample) = (0, None);
            reader.ReadSample(AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            samples.extend_from_slice(std::slice::from_raw_parts(data.cast(), length as usize / 2));
            buffer.Unlock()?;
        }
        samples.truncate(limit);
        Ok(samples)
    }
}
