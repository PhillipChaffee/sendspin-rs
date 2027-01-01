//! The player's audio callback, driven in real time through a fake output device.
//!
//! The callback reads the system clock, so these tests take a few seconds and allow for a machine
//! that wakes a thread late.

mod fake_device;

use cpal::{SizedSample, I24, U24};
use fake_device::FakeDevice;
use parking_lot::Mutex;
use sendspin::audio::{AudioBuffer, AudioFormat, Codec, SyncedPlayer, SyncedPlayerConfig};
use sendspin::sync::{Clock, ClockSync};
use std::fmt::Debug;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
/// Frames per callback, which is 10 ms.
const PERIOD: usize = 480;

/// The clock of a machine that has been up for an hour, on every system.
struct UpAnHour(Instant);

impl Clock for UpAnHour {
    fn now_micros(&self) -> i64 {
        3_600_000_000 + self.0.elapsed().as_micros() as i64
    }
}

struct Rig {
    player: SyncedPlayer,
    device: FakeDevice,
    /// When the device starts, late enough for a test to queue its audio first.
    start: Instant,
    /// The same moment on the server's clock.
    start_us: i64,
}

impl Rig {
    /// A player whose clock is in step with the server's, on a device that takes `S`.
    fn new<S: SizedSample>() -> Self {
        let device = FakeDevice::new(S::FORMAT);
        let mut sync = ClockSync::new(Arc::new(UpAnHour(Instant::now())));
        let clock = sync.clock();
        let first = clock.now_micros() - 20_000_000;
        for i in 0..12 {
            let sent = first + i * 1_000_000;
            assert!(sync.update(sent, sent + 50, sent + 50, sent + 100));
        }
        let format = AudioFormat {
            codec: Codec::Pcm,
            sample_rate: RATE,
            channels: 2,
            bit_depth: 24,
            codec_header: None,
        };
        let config = SyncedPlayerConfig {
            device: Some(cpal::platform::CustomDevice::from_device(device.clone()).into()),
            ..SyncedPlayerConfig::new()
        };
        Self {
            player: SyncedPlayer::new(format, Arc::new(Mutex::new(sync)), config).unwrap(),
            device,
            start: Instant::now() + Duration::from_millis(500),
            start_us: clock.now_micros() + 500_000,
        }
    }

    /// Queues frames with both channels alike, the first one due `due_us` after the start.
    fn queue(&self, due_us: i64, frames: &[i32]) {
        let due = self.start_us + due_us;
        for (due, frames) in (due..).step_by(20_000).zip(frames.chunks(960)) {
            self.player.enqueue(AudioBuffer {
                timestamp: due,
                samples: frames.iter().flat_map(|&frame| [frame, frame]).collect(),
                format: self.player.format().clone(),
            });
        }
    }

    /// Waits until `at` after the start, then returns how long after the start it really is, and
    /// what the device was given for a period that sounds `latency` later.
    fn period<S: SizedSample>(&self, at: Duration, latency: Duration) -> (i64, Vec<S>) {
        std::thread::sleep((self.start + at).saturating_duration_since(Instant::now()));
        let mut buffer = vec![S::EQUILIBRIUM; PERIOD * 2];
        let now = Instant::now().saturating_duration_since(self.start);
        self.device.play(&mut buffer, latency);
        (now.as_micros() as i64, buffer)
    }
}

/// Plays silence, half scale and both ends of the scale, and expects exactly `levels`.
fn plays_only<S: SizedSample + PartialEq + Debug>(levels: &[S]) {
    let rig = Rig::new::<S>();
    let mut frames = vec![1 << 30; 9_600];
    frames[2_400..4_800].fill(i32::MAX);
    frames[4_800..].fill(i32::MIN);
    rig.queue(30_000, &frames);
    let heard: Vec<S> = (0..30)
        .flat_map(|i| rig.period(Duration::from_millis(i * 10), Duration::ZERO).1)
        .collect();
    for level in levels {
        assert!(heard.contains(level), "{level:?} never played");
    }
    let odd = heard.iter().find(|sample| !levels.contains(sample));
    assert_eq!(odd, None, "nothing that was queued has this level");
}

#[test]
fn full_scale_audio_reaches_the_device_intact() {
    std::thread::scope(|s| {
        s.spawn(|| plays_only(&[0, 4_194_304, 8_388_607, -8_388_608].map(I24::new_unchecked)));
        s.spawn(|| plays_only(&[1 << 23, 12_582_912, 16_777_215, 0].map(U24::new_unchecked)));
        s.spawn(|| plays_only::<i16>(&[0, 16_384, 32_767, -32_768]));
        s.spawn(|| plays_only::<f32>(&[0.0, 0.5, 1.0, -1.0]));
    });
}

/// Frames whose level is their number, counting from 1, so that a test can tell which one played.
fn numbered(seconds: u32) -> Vec<i32> {
    (1..=(RATE * seconds) as i32).collect()
}

fn number(sample: f32) -> i64 {
    (f64::from(sample) * 2_147_483_648.0) as i64
}

/// Frames dropped, frames repeated, and the fewest frames between two corrections, when the
/// callbacks move by `shift_ms` after 200 ms.
fn corrections(shift_ms: i64) -> (usize, usize, usize) {
    let rig = Rig::new::<f32>();
    rig.queue(50_000, &numbered(12));
    let mut heard = Vec::new();
    // The player takes its time over a correction: up to eight seconds.
    for i in 0..1_000 {
        let at = i * 10 + if i < 20 { 0 } else { shift_ms };
        let (_, buffer) = rig.period(Duration::from_millis(at as u64), Duration::ZERO);
        heard.extend(buffer.chunks(2).map(|frame| number(frame[0])));
    }
    let first = heard.iter().position(|&frame| frame > 0).unwrap();
    let (mut dropped, mut repeated, mut at) = (0, 0, Vec::new());
    for (i, pair) in heard[first..].windows(2).enumerate() {
        match pair[1] - pair[0] {
            1 => continue,
            0 => repeated += 1,
            2 => dropped += 1,
            jump => panic!("jumped {jump} frames at frame {i}"),
        }
        at.push(i);
    }
    let closest = at.windows(2).map(|pair| pair[1] - pair[0]).min();
    (dropped, repeated, closest.unwrap())
}

#[test]
fn late_audio_drops_frames_and_early_audio_repeats_them() {
    let (late, early) = std::thread::scope(|s| {
        let late = s.spawn(|| corrections(5));
        let early = s.spawn(|| corrections(-5));
        (late.join().unwrap(), early.join().unwrap())
    });
    // 5 ms is 240 frames. Threads that wake late move that, by less than 1 ms, or 48 frames.
    let expected = 192..=288;
    let (dropped, repeated, closest) = late;
    assert!(expected.contains(&dropped) && repeated == 0, "{late:?}");
    assert!(closest >= 222, "{late:?}");
    let (dropped, repeated, closest) = early;
    assert!(expected.contains(&repeated) && dropped == 0, "{early:?}");
    assert!(closest >= 222, "{early:?}");
}

/// How many microseconds early the audio sounds, as a median: after the start, after the output
/// delay grows by 30 ms, and after the callbacks turn 80 ms late.
fn misalignment(latency_ms: u64, delay_ms: u16) -> [i64; 3] {
    let rig = Rig::new::<f32>();
    let latency = Duration::from_millis(latency_ms);
    let mut ahead = (latency_ms as i64 + i64::from(delay_ms)) * 1_000;
    let first_due = ahead + 105_000;
    rig.queue(first_due, &numbered(7));
    rig.player.set_static_delay(delay_ms);
    let mut errors = [Vec::new(), Vec::new(), Vec::new()];
    for i in 0..600 {
        if i == 100 {
            rig.player.set_static_delay(delay_ms + 30);
            ahead += 30_000;
        }
        let at = i * 10 + if i < 300 { 0 } else { 80 };
        let (now, buffer) = rig.period(Duration::from_millis(at), latency);
        let settled = match i {
            0..=99 => 0,
            110..=179 => 1,
            540.. => 2,
            _ => continue,
        };
        let frame = number(buffer[0]);
        if frame > 0 {
            let due = first_due + (frame - 1) * 1_000_000 / i64::from(RATE);
            errors[settled].push(due - (now + ahead));
        }
    }
    errors.map(|mut errors| {
        assert!(errors.len() > 20, "only {} callbacks played", errors.len());
        errors.sort_unstable();
        errors[errors.len() / 2]
    })
}

#[test]
fn every_frame_sounds_when_the_server_scheduled_it() {
    std::thread::scope(|s| {
        for (latency_ms, delay_ms) in [(0, 0), (20, 0), (0, 40), (20, 40)] {
            s.spawn(move || {
                let errors = misalignment(latency_ms, delay_ms);
                assert!(
                    errors.iter().all(|error| error.abs() <= 5_000),
                    "latency {latency_ms} ms, delay {delay_ms} ms: {errors:?} us"
                );
            });
        }
    });
}
