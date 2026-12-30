//! One local, user-initiated recording. Only the transcript goes back to the draft.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Mutex, time::Duration};

const SECONDS: u32 = 120;
const SAMPLES: u32 = 16_000 * SECONDS;
static SESSION: Mutex<Option<String>> = Mutex::new(None);

unsafe extern "C" {
    fn kanzo_mic_permission() -> bool;
    fn kanzo_mic_begin(seconds: u32) -> bool;
    fn kanzo_mic_end(samples: *mut f32, capacity: u32) -> i32;
}

fn transcribe(directory: &Path, samples: &[f32]) -> Result<String> {
    ensure!(samples.len() >= 3200, "Запись слишком короткая");
    let mut models = tinyasr::Models::load(tinyasr::Files {
        asr: &fs::read(directory.join("en-ru-uk.tzf")).context("Модель TinyASR недоступна")?,
        vad: &fs::read(directory.join("silero_vad.onnx")).context("Детектор речи недоступен")?,
    })
    .map_err(|e| anyhow::anyhow!("Не удалось открыть TinyASR · {e}"))?;
    models.set_threads(3);
    let mut text = String::new();
    for word in
        tinyasr::Transcription::new(&models, samples, &["ru"], tinyasr::DEFAULT_BEAM).flatten()
    {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    ensure!(
        !text.trim().is_empty(),
        "Не слышно речи. Попробуйте ещё раз."
    );
    Ok(text)
}

pub fn cancel(token: Option<&str>) {
    let mut session = SESSION.lock().unwrap();
    if session.is_some() && (token.is_none() || token == session.as_deref()) {
        // SAFETY: the session lock serializes recorder access. Null means discard.
        unsafe { kanzo_mic_end(std::ptr::null_mut(), 0) };
        *session = None;
    }
}

pub fn command(op: &str, data: Value) -> Result<Value> {
    let token = data["token"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 80)
        .context("Не удалось определить сеанс диктовки")?;
    if op == "voice_cancel" {
        cancel(Some(token));
        return Ok(json!({}));
    }
    let directory = std::env::current_exe()?
        .parent()
        .and_then(Path::parent)
        .context("Не найдена папка приложения")?
        .join("Resources/TinyASR");
    let mut session = SESSION.lock().unwrap();
    if op == "voice_start" {
        ensure!(session.is_none(), "Запись уже идёт в другом чате");
        ensure!(
            directory.join("en-ru-uk.tzf").is_file() && directory.join("silero_vad.onnx").is_file(),
            "Установите сборку с моделью TinyASR"
        );
        *session = Some(token.to_owned());
        drop(session);
        // A chat can close while macOS asks for permission.
        let allowed = unsafe { kanzo_mic_permission() };
        let mut session = SESSION.lock().unwrap();
        ensure!(session.as_deref() == Some(token), "Диктовка отменена");
        if !allowed {
            *session = None;
            bail!("Разрешите доступ к микрофону для Zakaz SPB в системных настройках macOS");
        }
        // SAFETY: only this session can start or stop the recorder under the lock.
        if !unsafe { kanzo_mic_begin(SECONDS) } {
            *session = None;
            bail!("Не удалось включить микрофон. Проверьте устройство ввода.");
        }
        let owner = token.to_owned();
        // AVFoundation stops recording at the limit even if the webview is suspended.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(u64::from(SECONDS) + 10));
            cancel(Some(&owner));
        });
        return Ok(json!({"seconds":SECONDS}));
    }
    ensure!(
        op == "voice_finish" && session.as_deref() == Some(token),
        "Диктовка завершена"
    );
    let mut samples = vec![0.0f32; SAMPLES as usize];
    // SAFETY: the buffer holds SAMPLES floats. The native reader never exceeds capacity.
    let count = unsafe { kanzo_mic_end(samples.as_mut_ptr(), SAMPLES) };
    *session = None;
    drop(session);
    ensure!(count >= 0, "Не удалось прочитать звук");
    Ok(json!({"text":transcribe(&directory, &samples[..count as usize])?}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn too_short_does_not_open_a_model() {
        assert!(
            transcribe(Path::new(""), &[0.; 300])
                .unwrap_err()
                .to_string()
                .contains("короткая")
        );
    }
    #[test]
    #[ignore = "requires the packaged model and a 16 kHz mono test file"]
    fn offline_russian_dictation() {
        unsafe extern "C" {
            fn kanzo_read_pcm(path: *const std::ffi::c_char, out: *mut f32, capacity: u32) -> i32;
        }
        let path = std::ffi::CString::new(std::env::var("VOICE_TEST_WAV").unwrap()).unwrap();
        let mut samples = vec![0.0f32; SAMPLES as usize];
        let count = unsafe { kanzo_read_pcm(path.as_ptr(), samples.as_mut_ptr(), SAMPLES) };
        assert!(count > 0);
        let dir = std::env::var("VOICE_TEST_MODELS").unwrap();
        let text = transcribe(Path::new(&dir), &samples[..count as usize]).unwrap();
        println!("{text}");
        assert!(text.to_lowercase().contains("бумаг"));
        assert!(transcribe(Path::new(&dir), &[0.0; 16000]).is_err());
    }
}
