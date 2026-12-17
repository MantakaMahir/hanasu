//! Turns meeting tracks into timestamped lines, one piece at a time, while the
//! meeting is still recording or afterwards. Each track keeps its own speaker label.

use super::awake::Awake;
use super::capture::Shared;
use super::chunks::{self, Step};
use super::echo;
use super::made_up;
use super::store::{Line, OTHERS, YOU};
use super::wav::{self, PER_MS};
use crate::transcription::{Source, TranscriptionClient};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const STOPPED: &str = "Transcription stopped.";
const READ_ERROR: &str = "Hanasu couldn't read the meeting recording.";
/// How much sound before a piece the echo canceller learns the room from.
const ECHO_WARM_UP_MS: u64 = 10_000;
/// How long to wait out a rate limit before giving up on a piece.
const RATE_LIMIT_WAIT: Duration = Duration::from_secs(120);

pub struct Job {
    pub tracks: [PathBuf; 2],
    /// Which tracks exist. The second one is the computer's sound.
    pub present: [bool; 2],
    /// Where each track's transcript left off, in milliseconds.
    pub start_ms: [u64; 2],
    pub source: Source,
    pub dictionary: Vec<String>,
    pub languages: Vec<String>,
    /// Set while the meeting is still recording.
    pub live: Option<Arc<Shared>>,
    pub cancel: Arc<AtomicBool>,
}

/// New lines, and how far each track is transcribed.
pub type Emit<'a> = dyn Fn(Vec<Line>, [u64; 2]) + 'a;

fn speaker(index: usize) -> &'static str {
    if index == 0 { YOU } else { OTHERS }
}

pub fn run(job: &Job, emit: &Emit) -> Result<(), &'static str> {
    let _awake = Awake::hold();
    let mut client = TranscriptionClient::new()?;
    let mut position = job.start_ms.map(|ms| ms * PER_MS);
    let mut finished = job.present.map(|present| !present);
    loop {
        if job.cancel.load(Ordering::Relaxed) {
            return Err(STOPPED);
        }
        let recording_done = job
            .live
            .as_ref()
            .is_none_or(|shared| shared.done.load(Ordering::Acquire));
        // Work on the track that is further behind, so lines arrive in about the right order.
        let order = if position[1] < position[0] {
            [1, 0]
        } else {
            [0, 1]
        };
        let mut progressed = false;
        for index in order {
            if finished[index] {
                continue;
            }
            let available = match &job.live {
                Some(shared) if !recording_done => shared.frames[index].load(Ordering::Acquire),
                _ => wav::frames(&job.tracks[index]),
            };
            let count = available
                .saturating_sub(position[index])
                .min(chunks::window_frames());
            let samples = if count == 0 {
                Vec::new()
            } else {
                wav::read(&job.tracks[index], position[index], count).map_err(|_| READ_ERROR)?
            };
            let last = recording_done && position[index] + samples.len() as u64 >= available;
            match chunks::next(&samples, last) {
                Step::Wait => {
                    finished[index] = last;
                    continue;
                }
                Step::Skip(frames) => position[index] += frames,
                Step::Piece(frames) => {
                    let mut piece = samples[..frames as usize].to_vec();
                    if index == 0 && job.present[1] && chunks::has_speech(&piece) {
                        piece = without_echo(job, position[0], frames)?;
                    }
                    let mut lines = Vec::new();
                    if chunks::has_speech(&piece) {
                        let text = transcribe(&mut client, job, wav::encode(&piece))?;
                        if let Some(text) =
                            text.and_then(|text| made_up::remove(&text, &piece, &job.dictionary))
                        {
                            lines.push(Line {
                                start_ms: position[index] / PER_MS,
                                end_ms: (position[index] + frames) / PER_MS,
                                speaker: speaker(index).into(),
                                text,
                            });
                        }
                    }
                    position[index] += frames;
                    emit(lines, position.map(|frames| frames / PER_MS));
                }
            }
            progressed = true;
            break;
        }
        if finished.iter().all(|&done| done) {
            emit(Vec::new(), position.map(|frames| frames / PER_MS));
            return Ok(());
        }
        if !progressed {
            pause(job, Duration::from_millis(500))?;
        }
    }
}

/// A piece of the microphone without the call that it picked up from the speakers.
fn without_echo(job: &Job, position: u64, frames: u64) -> Result<Vec<i16>, &'static str> {
    let start = position.saturating_sub(ECHO_WARM_UP_MS * PER_MS);
    let before = position - start;
    let read = |index: usize| {
        wav::read(&job.tracks[index], start, before + frames).map_err(|_| READ_ERROR)
    };
    let microphone = read(0)?;
    // The other track can end earlier, when the computer was quiet.
    let mut call = read(1)?;
    call.resize(microphone.len(), 0);
    Ok(echo::clean(&microphone, &call, before as usize))
}

/// Sends one piece, waiting out rate limits and retrying brief failures twice.
fn transcribe(
    client: &mut TranscriptionClient,
    job: &Job,
    wav: Vec<u8>,
) -> Result<Option<String>, &'static str> {
    let mut attempt = 0;
    loop {
        let waiting_since = Instant::now();
        while let Err(error) = client.ready(job.source.destination()) {
            if waiting_since.elapsed() > RATE_LIMIT_WAIT {
                return Err(error);
            }
            pause(job, Duration::from_secs(1))?;
        }
        match client.transcribe_with_languages(
            &job.source,
            wav.clone(),
            &job.dictionary,
            &job.languages,
        ) {
            Ok(text) => return Ok(text),
            Err(error) if attempt >= 2 => return Err(error),
            Err(_) => {
                attempt += 1;
                pause(job, Duration::from_secs(4 * attempt))?;
            }
        }
    }
}

fn pause(job: &Job, duration: Duration) -> Result<(), &'static str> {
    let until = Instant::now() + duration;
    while Instant::now() < until {
        if job.cancel.load(Ordering::Relaxed) {
            return Err(STOPPED);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meetings::wav::Writer;
    use crate::settings::CustomEndpoint;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    /// An OpenAI-compatible endpoint that answers each request with the next text.
    fn endpoint(answers: &'static [&'static str]) -> (Source, std::thread::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://localhost:{}/v1/audio/transcriptions",
            listener.local_addr().unwrap().port()
        );
        let server = std::thread::spawn(move || {
            for (served, answer) in answers.iter().enumerate() {
                let Ok((socket, _)) = listener.accept() else {
                    return served;
                };
                let mut request = BufReader::new(socket);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    request.read_line(&mut line).unwrap();
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; length];
                request.read_exact(&mut body).unwrap();
                assert!(body.windows(4).any(|window| window == b"RIFF"));
                let json = format!(r#"{{"text":" {answer} "}}"#);
                write!(
                    request.get_mut(),
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                    json.len()
                )
                .unwrap();
            }
            answers.len()
        });
        let source = Source::Custom {
            endpoint: CustomEndpoint::new(&url, "test-whisper", "").unwrap(),
            key: None,
        };
        (source, server)
    }

    fn write_track(path: &std::path::Path, parts: &[(u64, bool)]) {
        let mut writer = Writer::create(path).unwrap();
        for &(ms, speech) in parts {
            let samples: Vec<f32> = (0..ms * PER_MS)
                .map(|index| {
                    if speech {
                        (index as f32 * 0.2).sin() * 0.3
                    } else {
                        0.0
                    }
                })
                .collect();
            writer.write(&samples).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn each_track_becomes_timed_lines_with_its_speaker() {
        let dir = tempfile::tempdir().unwrap();
        let tracks = [dir.path().join("you.wav"), dir.path().join("others.wav")];
        // You speak twice with a pause; the call is quiet until the others answer.
        write_track(&tracks[0], &[(7_000, true), (1_500, false), (3_000, true)]);
        write_track(&tracks[1], &[(12_000, false), (2_000, true)]);
        let (source, server) = endpoint(&["first", "second", "reply"]);
        let job = Job {
            tracks,
            present: [true, true],
            start_ms: [0, 0],
            source,
            dictionary: Vec::new(),
            languages: Vec::new(),
            live: None,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let lines = Mutex::new(Vec::new());
        let progress = Mutex::new([0, 0]);
        run(&job, &|new: Vec<Line>, done: [u64; 2]| {
            lines.lock().unwrap().extend(new);
            *progress.lock().unwrap() = done;
        })
        .unwrap();
        assert_eq!(server.join().unwrap(), 3);
        let lines = lines.into_inner().unwrap();
        let summary: Vec<_> = lines
            .iter()
            .map(|line| {
                (
                    line.speaker.as_str(),
                    line.text.as_str(),
                    line.start_ms / 1000,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [(YOU, "first", 0), (YOU, "second", 8), (OTHERS, "reply", 11)]
        );
        assert_eq!(lines[0].end_ms, 7_200);
        assert_eq!(progress.into_inner().unwrap(), [11_500, 14_000]);
    }

    #[test]
    fn transcription_resumes_where_it_stopped_and_can_be_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let tracks = [dir.path().join("you.wav"), dir.path().join("others.wav")];
        write_track(&tracks[0], &[(7_000, true), (1_500, false), (3_000, true)]);
        let (source, server) = endpoint(&["second"]);
        let job = Job {
            tracks,
            present: [true, false],
            start_ms: [7_200, 0],
            source,
            dictionary: Vec::new(),
            languages: Vec::new(),
            live: None,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let lines = Mutex::new(Vec::new());
        run(&job, &|new: Vec<Line>, _: [u64; 2]| {
            lines.lock().unwrap().extend(new)
        })
        .unwrap();
        assert_eq!(server.join().unwrap(), 1);
        assert_eq!(lines.into_inner().unwrap()[0].start_ms / 1000, 8);

        job.cancel.store(true, Ordering::Relaxed);
        assert_eq!(run(&job, &|_: Vec<Line>, _: [u64; 2]| {}), Err(STOPPED));
    }
}
