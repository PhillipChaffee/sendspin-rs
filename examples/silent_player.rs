//! Loopback-only player for the fork's two-client regression suite.

use sendspin::audio::{
    decode::{Decoder, StreamDecoder},
    AudioBuffer, OutputError, PlayerEvent, PlayerOutput,
};
use sendspin::protocol::messages::{
    AudioFormatSpec, PlayerState, PlayerStateCommand, PlayerV1Support,
};
use sendspin::{FileStore, ProtocolClientBuilder};
use std::io::{self, Write};
use std::sync::{mpsc, Arc};

enum Observation {
    Buffer(AudioBuffer),
    Event(String),
}

// Keep formatting and pipe I/O off the session's output callbacks.
#[derive(Clone)]
struct Sink(mpsc::Sender<Observation>);

impl Sink {
    fn event(&self, value: String) -> Result<(), OutputError> {
        self.0
            .send(Observation::Event(value))
            .map_err(|_| OutputError::Closed)
    }
}

impl PlayerOutput for Sink {
    fn commit(&self, buffer: AudioBuffer) -> Result<(), OutputError> {
        self.0
            .send(Observation::Buffer(buffer))
            .map_err(|_| OutputError::Closed)
    }

    fn clear(&self) -> Result<(), OutputError> {
        self.event("clear".into())
    }

    fn set_volume(&self, volume: u8) -> Result<(), OutputError> {
        self.event(format!("volume {volume}"))
    }

    fn set_mute(&self, muted: bool) -> Result<(), OutputError> {
        self.event(format!("mute {muted}"))
    }

    fn set_static_delay(&self, delay_ms: u16) -> Result<(), OutputError> {
        self.event(format!("delay {delay_ms}"))
    }
}

fn report(events: mpsc::Receiver<Observation>) -> io::Result<()> {
    let mut out = io::stdout().lock();
    for event in events {
        match event {
            Observation::Buffer(b) => writeln!(out, "buffer {} {:?}", b.timestamp, b.samples)?,
            Observation::Event(line) => writeln!(out, "{line}")?,
        }
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let port = args.next().ok_or("missing loopback port")?.parse::<u16>()?;
    let store = args.next().ok_or("missing temporary identity directory")?;
    let client = ProtocolClientBuilder::builder()
        .name("Silent test player".into())
        .persistence(Arc::new(FileStore::new(store)))
        .unpaired_access(true)
        .player_v1_support(PlayerV1Support {
            supported_formats: vec![AudioFormatSpec {
                codec: "pcm".into(),
                bit_depth: 16,
                channels: 2,
                sample_rate: 48_000,
            }],
            supported_commands: vec!["volume".into(), "mute".into()],
            buffer_capacity: 4 * 1024 * 1024,
        })
        .initial_player_state(PlayerState {
            volume: Some(10),
            muted: Some(false),
            static_delay_ms: Some(0),
            required_lead_time_ms: Some(500),
            min_buffer_ms: Some(500),
            supported_commands: Some(vec![PlayerStateCommand::SetStaticDelay]),
        })
        .build()
        .connect(&format!("ws://127.0.0.1:{port}/sendspin"))
        .await?;
    let connection = client.split();
    let (tx, rx) = mpsc::channel();
    let writer = std::thread::spawn(move || report(rx));
    let sink = Sink(tx);
    let mut session = connection.player.attach(sink.clone());
    let mut decoder = None;
    while let Some(event) = session.recv().await {
        match event {
            PlayerEvent::Start(config) => {
                sink.event(format!(
                    "start {} {} {} {}",
                    config.codec, config.sample_rate, config.channels, config.bit_depth
                ))?;
                decoder = Some(StreamDecoder::new(&config)?);
            }
            PlayerEvent::Audio(work) => {
                let codec = decoder.as_ref().ok_or("audio before stream start")?;
                let buffer = AudioBuffer {
                    timestamp: work.timestamp(),
                    samples: codec.decode(work.data())?,
                    format: codec.format().clone(),
                };
                work.commit(buffer)?;
            }
            PlayerEvent::Clear => {}
            PlayerEvent::End => sink.event("end".into())?,
            PlayerEvent::OutputLost(error) => return Err(error.into()),
        }
    }
    drop(session);
    drop(sink);
    writer.join().map_err(|_| "reporter thread failed")??;
    Ok(())
}
