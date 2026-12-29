# Local voice on macOS

Install the Xcode command line tools and have Python 3 available. From the repository root, run the following in one shell. The first two environment lines select a private test profile. For a normal installation omit those two lines and leave `HOVER_DATA_DIR` unset. Use an absolute path to a trusted, user-controlled profile.

```bash
umask 077
mkdir -p ../phase21-tools
export HOVER_DATA_DIR="$(cd ../phase21-tools && pwd)"
python3 -m venv ../phase21-tools/build-env
../phase21-tools/build-env/bin/python -m pip install cmake==3.31.6
PATH="$(cd ../phase21-tools/build-env/bin && pwd):$PATH" scripts/setup-local-voice.sh
```

Setup requires internet access. It checks pinned SHA-256 digests for the whisper.cpp v1.8.2 source and English base weights before building the CPU CLI. Rerunning setup replaces the two installed files. The default directory is `~/Library/Application Support/ReflexDesk/local-voice/`. With the test profile it is `../phase21-tools/local-voice/`.

- `whisper-cli` is the executable, mode 0700.
- `ggml-base.en.bin` is the model, mode 0600.

The app must use the same profile. The backend trusts the installed files and rejects symlinks at the local-voice directory and file paths. It does no downloading, PATH lookup or provider fallback during transcription.

## Test with synthetic speech

Keep the test profile selected. These commands use the installed Samantha voice and write only synthetic audio to the test profile. No microphone is needed.

```bash
(
  cd "$HOVER_DATA_DIR" || exit 1
  say -v Samantha -o dusk.aiff "And at sunset?"
  afconvert -f WAVE -d LEI16@16000 -c 1 dusk.aiff dusk.wav
  python3 -c 'import wave; f=wave.open("dusk.wav"); open("dusk.pcm","wb").write(f.readframes(f.getnframes()))'
  say -v Samantha -o sample.aiff "Please open the calendar and check the weather tomorrow."
  afconvert -f WAVE -d LEI16@16000 -c 1 sample.aiff sample.wav
  python3 -c 'import wave; f=wave.open("sample.wav"); open("sample.pcm","wb").write(f.readframes(f.getnframes()))'
)
cargo test --manifest-path src-rust/Cargo.toml --lib --no-default-features local_voice::tests -- --include-ignored
```

The speech tests check “calendar” and “weather” and repeat “And at sunset?” with three lengths of leading silence. Ordinary test runs skip these audio fixtures. Only opted-in follow-ups normalize quiet leading samples and give Whisper a fixed question hint. No prior conversation is passed to Whisper.

## Rust interface

`local_voice::transcribe(pcm: &str) -> anyhow::Result<String>` is async. Supply standard base64 of raw signed PCM16 little-endian mono at 16,000 Hz without a WAV header. The maximum is 30 seconds (960,000 bytes). The caller supplies the format because raw samples carry no metadata.

The backend passes WAV through anonymous temporary storage on stdin, clears the child environment, discards stderr and returns trimmed text. It allows one process at a time, limits stdout to 16 KiB and stops the child on cancellation or a 30-second timeout. Empty transcripts return an error. The backend does not log audio or text.
