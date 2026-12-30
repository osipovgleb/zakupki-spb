//! A recording has one owner. Only its audio meter and text cross the webview bridge.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    fs,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tinyasr::{Event, Word};

const SECONDS: u32 = 120;
const SAMPLES: usize = 16_000 * SECONDS as usize;
static SESSION: Mutex<Option<Recording>> = Mutex::new(None);

unsafe extern "C" {
    fn kanzo_mic_permission() -> bool;
    fn kanzo_mic_begin() -> *mut c_void;
    fn kanzo_mic_read(handle: *mut c_void, out: *mut f32, capacity: u32) -> i32;
    fn kanzo_mic_end(handle: *mut c_void);
}

struct Mic(*mut c_void);
impl Drop for Mic {
    fn drop(&mut self) {
        // SAFETY: a successful begin transfers one retained object to the worker.
        unsafe { kanzo_mic_end(self.0) };
    }
}

#[derive(Default)]
struct Preview {
    text: String,
    level: f32,
}

struct Recording {
    token: String,
    preview: Arc<Mutex<Preview>>,
    finish: mpsc::Sender<()>,
    worker: JoinHandle<Result<String>>,
}

fn models(directory: &Path) -> Result<tinyasr::Models> {
    let mut models = tinyasr::Models::load(tinyasr::Files {
        asr: &fs::read(directory.join("en-ru-uk.tzf")).context("Модель TinyASR недоступна")?,
        vad: &fs::read(directory.join("silero_vad.onnx")).context("Детектор речи недоступен")?,
    })
    .map_err(|e| anyhow::anyhow!("Не удалось открыть TinyASR · {e}"))?;
    models.set_threads(3);
    Ok(models)
}

#[derive(Default)]
struct Transcript {
    fixed: String,
    text: String,
}

fn append(text: &mut String, words: Vec<Word>) {
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
}

impl Transcript {
    fn update(&mut self, events: Vec<Event>) {
        for event in events {
            let replace = matches!(event, Event::Replace(_));
            match event {
                Event::Commit(words) | Event::Replace(words) => {
                    if replace {
                        self.fixed.clear();
                    }
                    append(&mut self.fixed, words);
                    self.text.clone_from(&self.fixed);
                }
                Event::Partial { open, tail } => {
                    self.text.clone_from(&self.fixed);
                    append(&mut self.text, open);
                    append(&mut self.text, tail);
                }
                _ => {}
            }
        }
    }
}

// RMS in dB, normalized between the noise floor and a loud voice.
fn level(samples: &[f32]) -> f32 {
    let power = samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32;
    ((10.0 * power.log10() + 60.0) / 48.0).clamp(0.0, 1.0)
}

fn run(
    directory: &Path,
    ready: mpsc::Sender<()>,
    finish: mpsc::Receiver<()>,
    preview: Arc<Mutex<Preview>>,
) -> Result<String> {
    // The permission sheet can outlive the originating chat.
    ensure!(
        unsafe { kanzo_mic_permission() },
        "Разрешите доступ к микрофону для Zakaz SPB в системных настройках macOS"
    );
    let model = models(directory)?;
    let mut stream = tinyasr::Session::new(&model, &["ru"], Default::default());
    ensure!(
        matches!(finish.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "Диктовка отменена"
    );
    let handle = unsafe { kanzo_mic_begin() };
    ensure!(
        !handle.is_null(),
        "Не удалось включить микрофон. Проверьте устройство ввода."
    );
    let mic = Mic(handle);
    let _ = ready.send(());
    let mut transcript = Transcript::default();
    let mut buffer = [0.0f32; 4096];
    let mut count = 0;
    let started = Instant::now();
    let mut last_input = started;
    loop {
        let stop = match finish.recv_timeout(Duration::from_millis(48)) {
            Ok(()) => true,
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Диктовка отменена"),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                started.elapsed() >= Duration::from_secs(SECONDS.into())
            }
        };
        loop {
            // SAFETY: mic lives on this worker and the delegate copies at most capacity floats.
            let n = unsafe { kanzo_mic_read(mic.0, buffer.as_mut_ptr(), buffer.len() as u32) };
            ensure!(n >= 0, "Не удалось прочитать звук с микрофона");
            if n == 0 {
                break;
            }
            last_input = Instant::now();
            let input = &buffer[..(n as usize).min(SAMPLES - count)];
            count += input.len();
            preview.lock().unwrap().level = level(input);
            transcript.update(stream.push(input));
            preview.lock().unwrap().text.clone_from(&transcript.text);
            if count == SAMPLES || (n as usize) < buffer.len() {
                break;
            }
        }
        if stop || count == SAMPLES {
            break;
        }
        if last_input.elapsed() > Duration::from_millis(180) {
            preview.lock().unwrap().level = 0.0;
        }
        ensure!(
            last_input.elapsed() < Duration::from_secs(4),
            "Микрофон не передаёт звук. Проверьте устройство ввода."
        );
    }
    drop(mic);
    ensure!(count >= 3200, "Запись слишком короткая");
    transcript.update(stream.finish());
    ensure!(
        !transcript.fixed.trim().is_empty(),
        "Не слышно речи. Попробуйте ещё раз."
    );
    Ok(transcript.fixed)
}

pub fn cancel(token: Option<&str>) {
    let mut session = SESSION.lock().unwrap();
    if session
        .as_ref()
        .is_some_and(|s| token.is_none_or(|t| t == s.token))
    {
        // Dropping the sender cancels the worker, including during permission requests.
        *session = None;
    }
}

fn result(recording: Recording) -> Result<String> {
    recording
        .worker
        .join()
        .map_err(|_| anyhow::anyhow!("Ошибка распознавания речи"))?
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
    let mut session = SESSION.lock().unwrap();
    if op == "voice_start" {
        ensure!(session.is_none(), "Запись уже идёт в другом чате");
        let directory = std::env::current_exe()?
            .parent()
            .and_then(Path::parent)
            .context("Не найдена папка приложения")?
            .join("Resources/TinyASR");
        let (ready, started) = mpsc::channel();
        let (finish, stop) = mpsc::channel();
        let preview = Arc::new(Mutex::new(Preview::default()));
        let view = Arc::clone(&preview);
        let worker = thread::spawn(move || run(&directory, ready, stop, view));
        *session = Some(Recording {
            token: token.to_owned(),
            preview,
            finish,
            worker,
        });
        drop(session);
        if started.recv().is_err() {
            let mut session = SESSION.lock().unwrap();
            if session.as_ref().is_some_and(|s| s.token == token) {
                result(session.take().unwrap())?;
            }
            bail!("Диктовка отменена");
        }
        return Ok(json!({"seconds":SECONDS}));
    }
    let recording = session
        .as_ref()
        .filter(|s| s.token == token)
        .context("Диктовка завершена")?;
    if op == "voice_poll" {
        let preview = recording.preview.lock().unwrap();
        return Ok(
            json!({"level":preview.level,"text":preview.text,"done":recording.worker.is_finished()}),
        );
    }
    ensure!(op == "voice_finish", "Неизвестная команда диктовки");
    let recording = session.take().unwrap();
    drop(session);
    let _ = recording.finish.send(());
    Ok(json!({"text":result(recording)?}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meter_tracks_amplitude_and_not_elapsed_time() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&[0.0; 1024]), 0.0);
        assert!(level(&[0.001; 1024]) < level(&[0.05; 1024]));
        assert_eq!(level(&[0.8; 1024]), 1.0);
    }
    #[test]
    #[ignore = "requires the packaged model and a mono test file"]
    fn offline_russian_dictation() {
        unsafe extern "C" {
            fn kanzo_read_pcm(path: *const std::ffi::c_char, out: *mut f32, capacity: u32) -> i32;
        }
        let path = std::ffi::CString::new(std::env::var("VOICE_TEST_WAV").unwrap()).unwrap();
        let mut samples = vec![0.0f32; SAMPLES];
        let count = unsafe { kanzo_read_pcm(path.as_ptr(), samples.as_mut_ptr(), SAMPLES as u32) };
        assert!(count > 0);
        let dir = std::env::var("VOICE_TEST_MODELS").unwrap();
        let model = models(Path::new(&dir)).unwrap();
        let mut stream = tinyasr::Session::new(&model, &["ru"], Default::default());
        let mut text = Transcript::default();
        let mut changes = 0;
        for chunk in samples[..count as usize].chunks(960) {
            let before = text.text.clone();
            text.update(stream.push(chunk));
            if before != text.text && !text.text.is_empty() {
                changes += 1;
                println!("{}", text.text);
            }
        }
        assert!(changes > 1);
        text.update(stream.finish());
        println!("{}", text.fixed);
        assert!(text.fixed.to_lowercase().contains("бумаг"));
        let mut silence = tinyasr::Session::new(&model, &["ru"], Default::default());
        let mut empty = Transcript::default();
        empty.update(silence.push(&[0.0; 16000]));
        empty.update(silence.finish());
        assert_eq!(empty.text, "");
    }
}
