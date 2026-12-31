// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright 2026 Julian Y. Richard Corbet

//! The sound of a file in the form speech models want.

use cstt::{Error, Result, SAMPLE_RATE};
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

/// The first sound track of a file, mono at 16 kHz. `ffmpeg` reads it, so any
/// sound or film it knows will do, and it has to be installed.
pub fn read(file: &Path) -> Result<Vec<f32>> {
    // `ffmpeg` takes `http://…` or `concat:…` for instructions. This is the
    // name of a file, whatever it looks like.
    let mut name = OsString::from("file:");
    name.push(file);
    let mut ffmpeg = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(name)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", &SAMPLE_RATE.to_string()])
        .args(["-f", "f32le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Audio(format!("ffmpeg does not start: {e}")))?;
    let out = ffmpeg.stdout.take().expect("it was piped");
    let read = samples(out);
    let ended = ffmpeg.wait();
    match (read, ended) {
        (Ok(pcm), Ok(status)) if status.success() => Ok(pcm),
        (Err(e), _) | (_, Err(e)) => Err(Error::Audio(format!("{}: {e}", file.display()))),
        (_, Ok(_)) => Err(Error::Audio(format!(
            "ffmpeg finds no sound in {}",
            file.display()
        ))),
    }
}

/// Every four bytes are one sample, wherever the reads happen to end.
fn samples(mut from: impl Read) -> std::io::Result<Vec<f32>> {
    let (mut pcm, mut buffer, mut kept) = (Vec::new(), vec![0u8; 1 << 16], 0);
    loop {
        let n = match from.read(&mut buffer[kept..]) {
            Ok(0) => return Ok(pcm),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let there = kept + n;
        let (whole, rest) = buffer[..there].as_chunks();
        pcm.extend(whole.iter().map(|sample| f32::from_le_bytes(*sample)));
        kept = rest.len();
        buffer.copy_within(there - kept..there, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hands out its bytes a few at a time.
    struct Drops<'a>(&'a [u8], usize);

    impl Read for Drops<'_> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let n = self.1.min(self.0.len()).min(into.len());
            into[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn a_sample_is_whole_though_its_bytes_come_apart() {
        let sound: Vec<f32> = (0..1000).map(|i| i as f32 / 1000.0).collect();
        let bytes: Vec<u8> = sound.iter().flat_map(|s| s.to_le_bytes()).collect();
        for drop in [1, 3, 5, 4096] {
            assert_eq!(samples(Drops(&bytes, drop)).unwrap(), sound);
        }
    }
}
