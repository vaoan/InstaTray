//! "Extraer sonido" (Acciones of a download, user asked): saves the video's sound next to it with exactly the
//! quality it was downloaded with, in the smallest file that keeps it. Sound already compressed (AAC, Opus, MP3…:
//! nearly every download) is copied as it is; any encoder would either lose quality or make it bigger. Sound
//! without loss (PCM, FLAC, ALAC…) is encoded with every lossless encoder ffmpeg has and the smallest file stays.
//! Never a lossy encoder; never overwrites. (Port of AudioExtract.java.)

use crate::names;
use crate::proc;
use crate::replies::{AudioOutcome, AudioResult};
use instatray_engine::fetch;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

const COPY: &str = "copy";

/// The longest one encoder may run.
const ENCODE_LIMIT: Duration = Duration::from_mins(30);
/// How often a running encoder is checked.
const ENCODE_POLL: Duration = Duration::from_millis(100);

/// One way of writing the sound: name to show, file extension, ffmpeg's codec arguments.
#[derive(Clone, Debug, PartialEq)]
struct Candidate {
    name: &'static str,
    extension: &'static str,
    codec_args: Vec<&'static str>,
}

/// The file format that holds each codec on its own. Anything else is copied into Matroska audio (.mka).
fn own_format(codec: &str) -> Option<&'static str> {
    Some(match codec {
        "aac" | "alac" => "m4a",
        "mp3" => "mp3",
        "opus" => "opus",
        "vorbis" => "ogg",
        "flac" => "flac",
        "ac3" => "ac3",
        "eac3" => "eac3",
        "wavpack" => "wv",
        "tta" => "tta",
        _ => return None,
    })
}

const LOSSLESS: [&str; 10] =
    ["flac", "alac", "wavpack", "tta", "ape", "truehd", "mlp", "tak", "shorten", "wmalossless"];

/// No quality was thrown away when this sound was stored: re-encoding it without loss gives the same sound.
fn lossless(codec: &str) -> bool {
    let c = codec.to_lowercase();
    c.starts_with("pcm_") || LOSSLESS.contains(&c.as_str())
}

/// The ways worth trying for a codec; the smallest result is kept. Always at least one.
fn candidates(codec: &str) -> Vec<Candidate> {
    let c = codec.to_lowercase();
    let copy = Candidate { name: COPY, extension: own_format(&c).unwrap_or("mka"), codec_args: vec!["-c:a", "copy"] };
    if !lossless(&c) {
        return vec![copy];
    }
    let mut list = Vec::new();
    if own_format(&c).is_some() {
        list.push(copy); // already compressed without loss: it competes as it is
    }
    if !c.starts_with("pcm_f") {
        // these three store whole numbers only: floating point would be rounded
        list.push(Candidate {
            name: "FLAC",
            extension: "flac",
            codec_args: vec!["-c:a", "flac", "-compression_level", "12"],
        });
        list.push(Candidate { name: "ALAC", extension: "m4a", codec_args: vec!["-c:a", "alac"] });
        list.push(Candidate { name: "TTA", extension: "tta", codec_args: vec!["-c:a", "tta"] });
    }
    list.push(Candidate {
        name: "WavPack",
        extension: "wv",
        codec_args: vec!["-c:a", "wavpack", "-compression_level", "3"],
    });
    list
}

/// "video.mp4" + "m4a" → "video.m4a", next to the video.
fn target(video: &Path, extension: &str) -> PathBuf {
    let name = names::file_name(video);
    let (mut base, ext) = match name.rfind('.') {
        Some(d) if d > 0 => (name[..d].to_string(), name[d + 1..].to_string()),
        _ => (name.clone(), name.clone()),
    };
    if ext.eq_ignore_ascii_case(extension) {
        base.push_str(".audio"); // never the video's own name
    }
    video.with_file_name(format!("{base}.{extension}"))
}

/// ffmpeg's arguments to write one candidate (first audio track only; no video, subtitles or data).
fn command(ffmpeg: &str, video: &Path, c: &Candidate, out: &Path) -> Vec<String> {
    let mut cmd: Vec<String> =
        [ffmpeg, "-hide_banner", "-nostdin", "-y", "-v", "error", "-i"].map(String::from).to_vec();
    cmd.push(video.to_string_lossy().into_owned());
    cmd.extend(["-map", "0:a:0", "-vn", "-sn", "-dn"].map(String::from));
    cmd.extend(c.codec_args.iter().map(ToString::to_string));
    cmd.push(out.to_string_lossy().into_owned());
    cmd
}

/// ffprobe next to ffmpeg, when it is there.
fn ffprobe(ffmpeg: Option<&str>) -> Option<PathBuf> {
    let probe = fetch::ffprobe_for(Path::new(ffmpeg?));
    probe.is_file().then_some(probe)
}

/// Index of the smallest size; None when none is above zero (failed encoders count as -1).
fn smallest(sizes: &[i64]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, &s) in sizes.iter().enumerate() {
        if s > 0 && best.is_none_or(|b| s < sizes[b]) {
            best = Some(i);
        }
    }
    best
}

/// Blocking (seconds for a copy; longer when encoders compete).
pub fn run(video: Option<&Path>, ffmpeg: Option<&str>, env: &[(String, String)]) -> AudioResult {
    let Some(video) = video.filter(|v| v.is_file()) else { return AudioResult::of(AudioOutcome::NO_FILE) };
    let (Some(probe), Some(ffmpeg)) = (ffprobe(ffmpeg), ffmpeg) else {
        return AudioResult::of(AudioOutcome::NO_FFMPEG);
    };
    let Some(codec) = sound_codec(&probe, video, env) else { return AudioResult::of(AudioOutcome::NO_AUDIO) };
    let candidates = candidates(&codec);
    let tried = candidates.len() as u32;
    let answer = |outcome, file, encoder: &str, tried| AudioResult {
        outcome,
        file,
        codec: codec.clone(),
        encoder: encoder.to_string(),
        tried,
    };
    if let Some(there) = candidates.iter().map(|c| target(video, c.extension)).find(|t| t.exists()) {
        return answer(AudioOutcome::ALREADY_THERE, Some(there), "", 0);
    }
    let file_name = names::file_name(video);
    let temps: Vec<PathBuf> = candidates
        .iter()
        .enumerate()
        .map(|(i, c)| video.with_file_name(format!("{file_name}.sound{i}.temp.{}", c.extension)))
        .collect();
    let sizes: Vec<i64> = candidates.iter().zip(&temps).map(|(c, temp)| encode(ffmpeg, video, c, temp, env)).collect();
    let result = match smallest(&sizes) {
        None => answer(AudioOutcome::FAILED, None, "", tried),
        Some(best) => {
            let out = target(video, candidates[best].extension);
            match std::fs::rename(&temps[best], &out) {
                Ok(()) => answer(AudioOutcome::SAVED, Some(out), candidates[best].name, tried),
                Err(_) => answer(AudioOutcome::FAILED, None, "", tried),
            }
        }
    };
    for t in &temps {
        let _ = std::fs::remove_file(t);
    }
    result
}

/// The codec of the video's first sound stream (ffprobe); None when it has no sound.
fn sound_codec(probe: &Path, video: &Path, env: &[(String, String)]) -> Option<String> {
    let mut cmd: Vec<String> = [
        probe.to_string_lossy().as_ref(),
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-show_entries",
        "stream=codec_name",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    cmd.push(video.to_string_lossy().into_owned());
    let codec = proc::run(&cmd, env).map(|o| o.text.trim().to_string()).unwrap_or_default();
    let one_word = !codec.is_empty() && !codec.contains(' ') && !codec.contains('\n');
    one_word.then_some(codec)
}

/// Writes the sound into temp with one candidate (at most `ENCODE_LIMIT`): the file's size, -1 when it failed.
fn encode(ffmpeg: &str, video: &Path, c: &Candidate, temp: &Path, env: &[(String, String)]) -> i64 {
    let mut p = proc::command(&command(ffmpeg, video, c, temp), env);
    p.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = p.spawn() else { return -1 };
    let started = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if started.elapsed() > ENCODE_LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            Ok(None) => std::thread::sleep(ENCODE_POLL),
            Err(_) => break false,
        }
    };
    if ok {
        std::fs::metadata(temp).map_or(-1, |m| m.len() as i64)
    } else {
        -1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lossy_sound_is_copied_into_its_own_format() {
        assert_eq!(
            candidates("aac"),
            vec![Candidate { name: COPY, extension: "m4a", codec_args: vec!["-c:a", "copy"] }]
        );
        assert_eq!(candidates("opus")[0].extension, "opus");
        assert_eq!(candidates("mp3")[0].extension, "mp3");
        assert_eq!(candidates("weird")[0].extension, "mka");
        assert!(!lossless("aac"));
    }

    #[test]
    fn lossless_sound_competes() {
        let names: Vec<&str> = candidates("pcm_s16le").iter().map(|c| c.name).collect();
        assert_eq!(names, ["FLAC", "ALAC", "TTA", "WavPack"]);
        let names: Vec<&str> = candidates("flac").iter().map(|c| c.name).collect();
        assert_eq!(names, [COPY, "FLAC", "ALAC", "TTA", "WavPack"]);
        let names: Vec<&str> = candidates("pcm_f32le").iter().map(|c| c.name).collect();
        assert_eq!(names, ["WavPack"]);
    }

    #[test]
    fn target_never_takes_the_video_name() {
        assert_eq!(target(Path::new("/v/a.mp4"), "m4a"), PathBuf::from("/v/a.m4a"));
        assert_eq!(target(Path::new("/v/a.m4a"), "m4a"), PathBuf::from("/v/a.audio.m4a"));
        assert_eq!(smallest(&[-1, 30, 20, 0]), Some(2));
        assert_eq!(smallest(&[-1, 0]), None);
    }
}
