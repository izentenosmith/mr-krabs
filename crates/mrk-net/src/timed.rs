use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// A stream with a deadline for everything read or written through it, however many calls that
/// takes: a peer that trickles bytes gains no time.
pub(crate) struct Timed<'a> {
    stream: &'a TcpStream,
    until: Instant,
    /// Replaces the deadline when the first byte arrives.
    once_begun: Option<Duration>,
}

impl<'a> Timed<'a> {
    pub(crate) fn new(stream: &'a TcpStream, within: Duration) -> Self {
        Self {
            stream,
            until: Instant::now() + within,
            once_begun: None,
        }
    }

    /// Waits up to `idle` for the first byte, then gives the rest `within`.
    pub(crate) fn from_first_byte(stream: &'a TcpStream, idle: Duration, within: Duration) -> Self {
        Self {
            once_begun: Some(within),
            ..Self::new(stream, idle)
        }
    }

    /// Repeats `call`, with the time left as its timeout, until it does something.
    fn attempt(
        &self,
        set_timeout: impl Fn(Option<Duration>) -> io::Result<()>,
        mut call: impl FnMut() -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            let left = self.until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            match set_timeout(Some(left)) {
                // macOS says this of a connection already closed, where the call won't wait.
                Err(e) if e.kind() == ErrorKind::InvalidInput => {}
                set => set?,
            }
            match call() {
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) => {}
                done => return done,
            }
        }
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let stream = self.stream;
        let read = self.attempt(|t| stream.set_read_timeout(t), || (&*stream).read(into))?;
        if let Some(within) = self.once_begun.take() {
            self.until = Instant::now() + within;
        }
        Ok(read)
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let stream = self.stream;
        self.attempt(|t| stream.set_write_timeout(t), || (&*stream).write(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
