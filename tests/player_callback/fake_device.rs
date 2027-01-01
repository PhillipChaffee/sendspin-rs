//! A cpal output device with no sound card behind it.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{
    Data, DeviceDescription, DeviceDescriptionBuilder, DeviceId, Error, ErrorKind, FrameCount,
    InputCallbackInfo, OutputCallbackInfo, OutputStreamTimestamp, SampleFormat, SizedSample,
    StreamConfig, StreamInstant, SupportedBufferSize, SupportedStreamConfig,
    SupportedStreamConfigRange,
};
use parking_lot::Mutex;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

type Callback = Box<dyn FnMut(&mut Data, &OutputCallbackInfo) + Send>;

/// Keeps the player's callback so that a test can call it as a sound card would.
#[derive(Clone)]
pub struct FakeDevice {
    format: SampleFormat,
    callback: Arc<Mutex<Option<Callback>>>,
}

impl FakeDevice {
    pub fn new(format: SampleFormat) -> Self {
        Self {
            format,
            callback: Arc::default(),
        }
    }

    /// Asks the player to fill `buffer`, which will sound `latency` from now.
    pub fn play<S: SizedSample>(&self, buffer: &mut [S], latency: Duration) {
        assert_eq!(S::FORMAT, self.format);
        let now = StreamInstant::new(1, 0);
        let timestamp = OutputStreamTimestamp {
            callback: now,
            playback: now + latency,
        };
        // SAFETY: the pointer, length and format all describe `buffer`.
        let mut data =
            unsafe { Data::from_parts(buffer.as_mut_ptr().cast(), buffer.len(), S::FORMAT) };
        let mut callback = self.callback.lock();
        callback.as_mut().unwrap()(&mut data, &OutputCallbackInfo::new(timestamp));
    }
}

pub struct FakeStream;

impl StreamTrait for FakeStream {
    fn play(&self) -> Result<(), Error> {
        Ok(())
    }
    fn pause(&self) -> Result<(), Error> {
        Ok(())
    }
    fn now(&self) -> StreamInstant {
        StreamInstant::new(0, 0)
    }
    fn buffer_size(&self) -> Result<FrameCount, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
}

impl PartialEq for FakeDevice {
    fn eq(&self, other: &Self) -> bool {
        self.format == other.format
    }
}
impl Eq for FakeDevice {}
impl std::hash::Hash for FakeDevice {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.format.hash(state);
    }
}
impl fmt::Debug for FakeDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl fmt::Display for FakeDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("fake")
    }
}

impl DeviceTrait for FakeDevice {
    type SupportedInputConfigs = std::iter::Empty<SupportedStreamConfigRange>;
    type SupportedOutputConfigs = std::iter::Empty<SupportedStreamConfigRange>;
    type Stream = FakeStream;

    fn description(&self) -> Result<DeviceDescription, Error> {
        Ok(DeviceDescriptionBuilder::new("fake").build())
    }
    fn id(&self) -> Result<DeviceId, Error> {
        Ok(DeviceId::new(cpal::platform::HostId::Custom, "fake"))
    }
    fn supported_input_configs(&self) -> Result<Self::SupportedInputConfigs, Error> {
        Ok(std::iter::empty())
    }
    fn supported_output_configs(&self) -> Result<Self::SupportedOutputConfigs, Error> {
        Ok(std::iter::empty())
    }
    fn default_input_config(&self) -> Result<SupportedStreamConfig, Error> {
        Err(Error::new(ErrorKind::UnsupportedConfig))
    }
    fn default_output_config(&self) -> Result<SupportedStreamConfig, Error> {
        let size = SupportedBufferSize::Unknown;
        Ok(SupportedStreamConfig::new(2, 48_000, size, self.format))
    }
    fn build_input_stream_raw<D, E>(
        &self,
        _: StreamConfig,
        _: SampleFormat,
        _: D,
        _: E,
        _: Option<Duration>,
    ) -> Result<FakeStream, Error>
    where
        D: FnMut(&Data, &InputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        Err(Error::new(ErrorKind::UnsupportedConfig))
    }
    fn build_output_stream_raw<D, E>(
        &self,
        _: StreamConfig,
        format: SampleFormat,
        callback: D,
        _: E,
        _: Option<Duration>,
    ) -> Result<FakeStream, Error>
    where
        D: FnMut(&mut Data, &OutputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        assert_eq!(format, self.format);
        *self.callback.lock() = Some(Box::new(callback));
        Ok(FakeStream)
    }
}
