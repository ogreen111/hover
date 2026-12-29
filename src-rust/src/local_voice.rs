//! Offline English transcription with the profile's installed whisper.cpp.
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    io::{Seek, Write},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command, sync::Semaphore, time::timeout};

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

static ACTIVE: std::sync::Mutex<Option<(Uuid, CancellationToken)>> = std::sync::Mutex::new(None);

pub(crate) fn cancel(id: Uuid) {
    let mut slot = ACTIVE.lock().unwrap();
    if slot.as_ref().is_some_and(|(current, _)| *current == id) {
        if let Some((_, token)) = slot.take() {
            token.cancel();
        }
    }
}

pub(crate) async fn record_request(id: Uuid, pcm: &str) -> Result<String> {
    let token = CancellationToken::new();
    if let Some((_, previous)) = ACTIVE.lock().unwrap().replace((id, token.clone())) {
        previous.cancel();
    }
    let result = tokio::select! {
        biased;
        _ = token.cancelled() => Err(anyhow::anyhow!("Transcription cancelled")),
        result = transcribe(pcm) => result,
    };
    cancel(id);
    result
}

const MAX_BYTES: usize = 30 * 16_000 * 2;
const MAX_TEXT: u64 = 16_384;
static TRANSCRIBER: Semaphore = Semaphore::const_new(1);

fn wav(pcm: &str) -> Result<Vec<u8>> {
    ensure!(pcm.len() <= MAX_BYTES / 3 * 4, "Audio exceeds 30 seconds");
    let samples = STANDARD
        .decode(pcm)
        .map_err(|_| anyhow::anyhow!("Invalid base64 audio"))?;
    ensure!(
        !samples.is_empty() && samples.len().is_multiple_of(2),
        "Expected complete PCM16 samples"
    );
    let size = samples.len() as u32;
    let mut bytes = Vec::with_capacity(44 + samples.len());
    bytes.extend(b"RIFF");
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes()); // PCM
    bytes.extend(1u16.to_le_bytes()); // mono
    bytes.extend(16_000u32.to_le_bytes());
    bytes.extend(32_000u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(size.to_le_bytes());
    bytes.extend(samples);
    Ok(bytes)
}

/// Accepts standard base64 of raw signed 16-bit little-endian mono PCM at 16 kHz.
pub async fn transcribe(pcm: &str) -> Result<String> {
    let _permit = timeout(Duration::from_secs(2), TRANSCRIBER.acquire())
        .await
        .context("Local transcription busy")??;
    let audio = wav(pcm)?;
    let dir = crate::settings::data_dir().join("local-voice");
    let cli = dir.join("whisper-cli");
    let model = dir.join("ggml-base.en.bin");
    ensure!(
        !dir.is_symlink()
            && [&cli, &model]
                .iter()
                .all(|p| p.is_file() && !p.is_symlink()),
        "Local voice setup required"
    );

    // Anonymous stdin keeps recordings out of arguments and directory listings.
    let mut input = tempfile::tempfile()?;
    input.write_all(&audio)?;
    input.rewind()?;
    let mut child = Command::new(cli)
        .env_clear()
        .arg("-m")
        .arg(model)
        .args(["-l", "en", "-nt", "-np", "-sns", "-otxt", "-"])
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("Cannot launch local transcription")?;
    timeout(Duration::from_secs(30), async {
        let mut output = String::new();
        let count = child
            .stdout
            .take()
            .unwrap()
            .take(MAX_TEXT + 1)
            .read_to_string(&mut output)
            .await?;
        ensure!(count <= MAX_TEXT as usize, "Local transcript too long");
        ensure!(child.wait().await?.success(), "Local transcription failed");
        let text = output.trim();
        ensure!(!text.is_empty(), "No speech detected");
        Ok(text.to_owned())
    })
    .await
    .context("Local transcription timed out")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancel_targets_only_the_pending_recording() {
        let permit = TRANSCRIBER.acquire().await.unwrap();
        let id = Uuid::new_v4();
        let job = tokio::spawn(record_request(id, "AAA="));
        tokio::task::yield_now().await;
        cancel(Uuid::new_v4());
        assert!(!job.is_finished());
        cancel(id);
        assert_eq!(
            job.await.unwrap().unwrap_err().to_string(),
            "Transcription cancelled"
        );
        drop(permit);
        let _next = timeout(Duration::from_secs(5), TRANSCRIBER.acquire())
            .await
            .unwrap()
            .unwrap();
    }

    #[test]
    fn rejects_invalid_audio() {
        for input in ["", "%bad", "AA==", &STANDARD.encode(vec![0; MAX_BYTES + 2])] {
            assert!(wav(input).is_err());
        }
    }

    #[test]
    fn wraps_thirty_seconds_without_changing_samples() {
        let samples = [0x00, 0x80, 0xff, 0x7f].repeat(MAX_BYTES / 4);
        let bytes = wav(&STANDARD.encode(&samples)).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[24..28], &16_000u32.to_le_bytes());
        assert_eq!(&bytes[40..44], &(MAX_BYTES as u32).to_le_bytes());
        assert_eq!(&bytes[44..], samples);
    }

    #[tokio::test]
    #[ignore = "requires installed local voice and synthetic sample.pcm"]
    async fn synthetic_speech() {
        let pcm = std::fs::read(crate::settings::data_dir().join("sample.pcm")).unwrap();
        let text = transcribe(&STANDARD.encode(pcm))
            .await
            .unwrap()
            .to_lowercase();
        assert!(text.contains("calendar") && text.contains("weather"));
    }
}
