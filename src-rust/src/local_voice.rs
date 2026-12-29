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

pub(crate) async fn record_request(id: Uuid, pcm: &str, follow_up: bool) -> Result<String> {
    let token = CancellationToken::new();
    if let Some((_, previous)) = ACTIVE.lock().unwrap().replace((id, token.clone())) {
        previous.cancel();
    }
    let result = tokio::select! {
        biased;
        _ = token.cancelled() => Err(anyhow::anyhow!("Transcription cancelled")),
        result = decode(pcm, follow_up) => result,
    };
    cancel(id);
    result
}

const MAX_BYTES: usize = 30 * 16_000 * 2;
const MAX_TEXT: u64 = 16_384;
static TRANSCRIBER: Semaphore = Semaphore::const_new(1);

fn wav(pcm: &str, follow_up: bool) -> Result<Vec<u8>> {
    ensure!(pcm.len() <= MAX_BYTES / 3 * 4, "Audio exceeds 30 seconds");
    let samples = STANDARD
        .decode(pcm)
        .map_err(|_| anyhow::anyhow!("Invalid base64 audio"))?;
    ensure!(
        !samples.is_empty() && samples.len().is_multiple_of(2),
        "Expected complete PCM16 samples"
    );
    // Whisper can mis-segment short questions after a long quiet lead-in.
    // Normalize to 30 ms of pre-roll without exceeding the 30-second limit.
    let mut samples = samples.as_slice();
    let mut padding = 0;
    if follow_up {
        let (frames, _) = samples.as_chunks::<2>();
        let start = frames
            .iter()
            .position(|v| i16::from_le_bytes(*v).unsigned_abs() > 100)
            .context("No speech detected")?;
        padding = (480usize.saturating_sub(start) * 2).min(MAX_BYTES - samples.len());
        samples = &samples[start.saturating_sub(480) * 2..];
    }
    let size = (samples.len() + padding) as u32;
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
    bytes.resize(44 + padding, 0);
    bytes.extend_from_slice(samples);
    Ok(bytes)
}

/// Accepts standard base64 of raw signed 16-bit little-endian mono PCM at 16 kHz.
pub async fn transcribe(pcm: &str) -> Result<String> {
    decode(pcm, false).await
}

async fn decode(pcm: &str, follow_up: bool) -> Result<String> {
    let _permit = timeout(Duration::from_secs(2), TRANSCRIBER.acquire())
        .await
        .context("Local transcription busy")??;
    let audio = wav(pcm, follow_up)?;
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
    let mut command = Command::new(cli);
    if follow_up {
        // Fixed context only. Never expose the previous exchange in process arguments.
        command.args(["--prompt", "A short follow-up question."]);
    }
    let mut child = command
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
        let job = tokio::spawn(record_request(id, "AAA=", false));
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
    fn only_follow_ups_trim_quiet_lead_in() {
        let mut samples = vec![0; 16000];
        let quiet = STANDARD.encode(&samples);
        assert!(wav(&quiet, true).is_err());
        samples.extend_from_slice(&(-1200i16).to_le_bytes());
        let pcm = STANDARD.encode(&samples);
        assert_eq!(&wav(&pcm, false).unwrap()[44..], samples);
        let normalized = wav(&pcm, true).unwrap();
        assert_eq!(&normalized[44..], &samples[16000 - 960..]);
        assert_eq!(
            wav(&STANDARD.encode(&samples[16000..]), true).unwrap(),
            normalized
        );
    }

    #[test]
    fn rejects_invalid_audio() {
        for input in ["", "%bad", "AA==", &STANDARD.encode(vec![0; MAX_BYTES + 2])] {
            assert!(wav(input, false).is_err());
        }
    }

    #[test]
    fn wraps_thirty_seconds_without_changing_samples() {
        let samples = [0x00, 0x80, 0xff, 0x7f].repeat(MAX_BYTES / 4);
        let bytes = wav(&STANDARD.encode(&samples), false).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[24..28], &16_000u32.to_le_bytes());
        assert_eq!(&bytes[40..44], &(MAX_BYTES as u32).to_le_bytes());
        assert_eq!(&bytes[44..], samples);
        assert_eq!(wav(&STANDARD.encode(&samples), true).unwrap(), bytes);
    }

    #[tokio::test]
    #[ignore = "requires local voice and synthetic dusk.pcm (see LOCAL-VOICE-SETUP.md)"]
    async fn short_follow_up_with_leading_silence() {
        let speech = std::fs::read(crate::settings::data_dir().join("dusk.pcm")).unwrap();
        for lead_ms in [0, 200, 500] {
            let mut pcm = vec![0; lead_ms * 32];
            pcm.extend_from_slice(&speech);
            pcm.resize(pcm.len() + 1200 * 32, 0);
            let text = decode(&STANDARD.encode(pcm), true).await.unwrap();
            assert_eq!(
                text.trim_end_matches(['?', '.']).to_lowercase(),
                "and at sunset"
            );
        }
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
