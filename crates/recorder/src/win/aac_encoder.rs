//! Сжатие звука в AAC встроенным кодировщиком Windows.

use std::mem::ManuallyDrop;

use windows::core::{Result, HRESULT};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;

use crate::history::{AudioPacket, SECOND};

const RATE: u32 = crate::sound::RATE as u32;

/// Кодировщик AAC из самой Windows.
pub struct AacEncoder {
    channels: u32,
    t: IMFTransform,
    out_size: u32,
}

impl AacEncoder {
    pub fn new(channels: u16, bytes_per_second: u32) -> Result<AacEncoder> {
        let channels = channels as u32;
        unsafe {
            let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
            let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Audio, guidSubtype: MFAudioFormat_PCM };
            let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Audio, guidSubtype: MFAudioFormat_AAC };
            let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut n = 0u32;
            MFTEnumEx(
                MFT_CATEGORY_AUDIO_ENCODER,
                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&input),
                Some(&output),
                &mut ptr,
                &mut n,
            )?;
            let mut acts = Vec::new();
            for i in 0..n as usize {
                if let Some(a) = std::ptr::read(ptr.add(i)) {
                    acts.push(a);
                }
            }
            if !ptr.is_null() {
                CoTaskMemFree(Some(ptr as *const _));
            }
            let a = acts.first().ok_or_else(|| windows::core::Error::new(HRESULT(-1), "no AAC encoder on this machine"))?;
            let t: IMFTransform = a.ActivateObject()?;
            let common = |sub: &windows::core::GUID| -> Result<IMFMediaType> {
                let m = MFCreateMediaType()?;
                m.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                m.SetGUID(&MF_MT_SUBTYPE, sub)?;
                m.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                m.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                m.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
                Ok(m)
            };
            let out = common(&MFAudioFormat_AAC)?;
            out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
            out.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?; // raw AAC, what MP4 stores
            t.SetOutputType(0, &out, 0)?;
            let inp = common(&MFAudioFormat_PCM)?;
            inp.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
            inp.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * channels * 2)?;
            t.SetInputType(0, &inp, 0)?;
            t.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            let info = t.GetOutputStreamInfo(0)?;
            Ok(AacEncoder { channels, t, out_size: info.cbSize.max(8192) })
        }
    }

    pub fn encode(&self, samples: &[i16], pts: i64, mut out: impl FnMut(AudioPacket)) -> Result<()> {
        unsafe {
            let bytes = std::mem::size_of_val(samples) as u32;
            let buf = MFCreateMemoryBuffer(bytes)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(samples.as_ptr().cast(), p, bytes as usize);
            buf.Unlock()?;
            buf.SetCurrentLength(bytes)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&buf)?;
            s.SetSampleTime(pts)?;
            s.SetSampleDuration(samples.len() as i64 / self.channels as i64 * SECOND / RATE as i64)?;
            self.t.ProcessInput(0, &s, 0)?;
            loop {
                let ob = MFCreateMemoryBuffer(self.out_size)?;
                let os = MFCreateSample()?;
                os.AddBuffer(&ob)?;
                let mut db = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(Some(os.clone())),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0;
                let r = self.t.ProcessOutput(0, &mut db, &mut status);
                drop(ManuallyDrop::take(&mut db[0].pSample));
                drop(ManuallyDrop::take(&mut db[0].pEvents));
                match r {
                    Ok(()) => {
                        let b = os.ConvertToContiguousBuffer()?;
                        let mut q = std::ptr::null_mut();
                        let mut len = 0u32;
                        b.Lock(&mut q, None, Some(&mut len))?;
                        let data = std::slice::from_raw_parts(q, len as usize).to_vec();
                        b.Unlock()?;
                        if !data.is_empty() {
                            out(AudioPacket { pts: os.GetSampleTime().unwrap_or(pts), data: data.into() });
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(e) => return Err(e),
                }
            }
        }
    }
}
