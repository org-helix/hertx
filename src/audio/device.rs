//! The sound card: runs the [`Engine`] in the output stream's callback.

use super::MAX_BLOCK;
use super::commands::{Command, Shared};
use super::engine::{Engine, EngineState, frames};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::Arc;

/// Room for bursts of edits (a knob drag sends one state per frame) between two
/// audio callbacks.
const QUEUE: usize = 256;

/// The interface's side of the audio: send commands, collect replaced states.
pub struct Audio {
    pub shared: Arc<Shared>,
    /// Sample rate of the output, in Hz.
    pub rate: u32,
    /// Why there is no sound, when the output could not start.
    pub error: Option<String>,
    commands: Option<Producer<Command>>,
    garbage: Option<Consumer<Box<EngineState>>>,
    _stream: Option<cpal::Stream>,
}

impl Audio {
    /// Opens the default output device. Without one, hertx still runs (no sound).
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        match open(Arc::clone(&shared)) {
            Ok((stream, rate, commands, garbage)) => Self {
                shared,
                rate,
                error: None,
                commands: Some(commands),
                garbage: Some(garbage),
                _stream: Some(stream),
            },
            Err(error) => Self {
                shared,
                rate: super::DEFAULT_RATE,
                error: Some(error),
                commands: None,
                garbage: None,
                _stream: None,
            },
        }
    }

    /// Sends a command. Returns false when the queue is full (the caller retries later)
    /// or there is no output.
    pub fn send(&mut self, command: Command) -> bool {
        match &mut self.commands {
            Some(tx) => tx.push(command).is_ok(),
            None => false,
        }
    }

    pub fn has_output(&self) -> bool {
        self.commands.is_some()
    }

    /// Frees the states the audio thread replaced. Call once per frame.
    pub fn collect_garbage(&mut self) {
        if let Some(rx) = &mut self.garbage {
            while rx.pop().is_ok() {}
        }
    }
}

/// What runs inside the audio callback.
struct AudioThread {
    engine: Engine,
    commands: Consumer<Command>,
    garbage: Producer<Box<EngineState>>,
    scratch: Vec<f32>,
}

impl AudioThread {
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T], channels: usize) {
        while let Ok(command) = self.commands.pop() {
            if let Some(old) = self.engine.handle(command)
                && let Err(rtrb::PushError::Full(old)) = self.garbage.push(old)
            {
                // Never free on this thread: leak it instead (only if the
                // interface stopped collecting, which it doesn't).
                std::mem::forget(old);
            }
        }
        for chunk in data.chunks_mut(channels * MAX_BLOCK) {
            let n = chunk.len() / channels;
            let buf = &mut self.scratch[..n * 2];
            self.engine.process(buf);
            for (out, &[l, r]) in chunk.chunks_mut(channels).zip(frames(buf)) {
                if channels == 1 {
                    out[0] = T::from_sample((l + r) * 0.5);
                } else {
                    out[0] = T::from_sample(l);
                    out[1] = T::from_sample(r);
                    for o in &mut out[2..] {
                        *o = T::from_sample(0.0);
                    }
                }
            }
        }
    }
}

type Opened = (
    cpal::Stream,
    u32,
    Producer<Command>,
    Consumer<Box<EngineState>>,
);

fn open(shared: Arc<Shared>) -> Result<Opened, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no output device".to_owned())?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate;
    let channels = usize::from(config.channels);

    let (commands_tx, commands_rx) = RingBuffer::new(QUEUE);
    let (garbage_tx, garbage_rx) = RingBuffer::new(QUEUE);
    let thread = AudioThread {
        engine: Engine::new(rate, shared),
        commands: commands_rx,
        garbage: garbage_tx,
        scratch: vec![0.0; MAX_BLOCK * 2],
    };
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, channels, thread),
        SampleFormat::F64 => build::<f64>(&device, config, channels, thread),
        SampleFormat::I16 => build::<i16>(&device, config, channels, thread),
        SampleFormat::I32 => build::<i32>(&device, config, channels, thread),
        SampleFormat::U16 => build::<u16>(&device, config, channels, thread),
        SampleFormat::U8 => build::<u8>(&device, config, channels, thread),
        other => Err(format!("unsupported sample format {other}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, rate, commands_tx, garbage_rx))
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    mut thread: AudioThread,
) -> Result<cpal::Stream, String> {
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| thread.fill(data, channels),
            |e| eprintln!("hertx: audio stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}
