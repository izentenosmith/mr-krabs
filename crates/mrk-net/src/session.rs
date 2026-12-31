use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use snow::TransportState;
use tracing::info;

use crate::handshake::Agreed;
use crate::timed::Timed;
use crate::wire::{FrameDecoder, Message, Stage, TAG, encode, read_record, record};
use crate::{Closer, Frame, Limits, NetError, PublicKey, lock, wait_while};

/// The connection, shared by both halves and whoever may close it.
pub(crate) struct Link {
    stream: Arc<TcpStream>,
    noise: Mutex<TransportState>,
    stage: Stage,
    limits: Limits,
    opened: Instant,
    /// When the last frame went out. Held for a whole frame, so that frames never mix.
    last_sent: Mutex<Instant>,
    /// Held while the system takes bytes.
    sending: Mutex<()>,
    /// Why it ended: whatever fails afterwards fails for this.
    ended: Mutex<Option<NetError>>,
    has_ended: Condvar,
}

impl Link {
    /// Ends the connection, unless it already has, and gives the reason it ended for.
    pub(crate) fn end(&self, reason: NetError) -> NetError {
        let mut ended = lock(&self.ended);
        if let Some(first) = *ended {
            return first;
        }
        *ended = Some(reason);
        // Each fails only when that way is closed already. macOS refuses both together once the other
        // Mac has said its last, and it would go on waiting for this one's.
        let _ = self.stream.shutdown(Shutdown::Both);
        let _ = self.stream.shutdown(Shutdown::Write);
        self.has_ended.notify_all();
        let seconds = self.opened.elapsed().as_secs();
        info!(stage = ?self.stage, code = reason.code(), seconds, "connection ended");
        reason
    }

    pub(crate) fn close(&self) {
        self.end(NetError::Closed);
    }

    /// Not in the middle of a send: macOS may then say that it went out, and drop it.
    pub(crate) fn close_between_sends(&self) {
        let _sending = lock(&self.sending);
        self.close();
    }

    /// As a send in progress does.
    #[cfg(test)]
    pub(crate) fn hold_sends(&self) -> std::sync::MutexGuard<'_, ()> {
        lock(&self.sending)
    }

    pub(crate) fn check_open(&self) -> Result<(), NetError> {
        lock(&self.ended).map_or(Ok(()), Err)
    }

    fn write(&self, message: &Message) -> Result<(), NetError> {
        self.write_most(self.limits.send_frame, message)
    }

    /// The wait for a ping that is being sent counts as this message's time.
    pub(crate) fn write_most(&self, most: Duration, message: &Message) -> Result<(), NetError> {
        let since = Instant::now();
        let mut last_sent = lock(&self.last_sent);
        let left = most.saturating_sub(since.elapsed());
        self.write_within(left, &mut last_sent, message)
    }

    /// Writes the last message of this side, waits a little for the other Mac to close, and closes.
    /// Closing at once could destroy it on the way: TCP does so when something unread, such as a
    /// ping, has crossed it.
    /// Someone must be reading meanwhile. Fails only if the message could not be written.
    pub(crate) fn write_last(&self, message: &Message) -> Result<(), NetError> {
        let most = self.limits.farewell;
        // Held until the end, so that no ping comes after it. One that is stuck lets go of it only
        // when the connection ends.
        let mut last_sent = self.in_time(most, || Ok(lock(&self.last_sent)))?;
        self.write_within(most, &mut last_sent, message)?;
        // It fails only when the other Mac has closed it already.
        let _ = self.stream.shutdown(Shutdown::Write);
        drop(wait_while(&self.has_ended, &self.ended, most, |ended| {
            ended.is_none()
        }));
        self.close();
        Ok(())
    }

    fn write_within(
        &self,
        most: Duration,
        last_sent: &mut Instant,
        message: &Message,
    ) -> Result<(), NetError> {
        self.check_open()?;
        self.in_time(most, || self.write_records(message))?;
        *last_sent = Instant::now();
        Ok(())
    }

    /// Ends the connection if `work` takes longer.
    fn in_time<T>(
        &self,
        most: Duration,
        work: impl FnOnce() -> Result<T, NetError>,
    ) -> Result<T, NetError> {
        // Not the socket's own timeout, which macOS starts again whenever the peer takes a little.
        thread::scope(|scope| {
            let (done, waiting) = mpsc::channel::<()>();
            let watching = thread::Builder::new().spawn_scoped(scope, move || {
                let waited = waiting.recv_timeout(most);
                if waited == Err(RecvTimeoutError::Timeout) {
                    self.end(NetError::TimedOut);
                }
            });
            watching.map_err(NetError::no_thread)?;
            let worked = work();
            drop(done);
            worked
        })
    }

    fn write_records(&self, message: &Message) -> Result<(), NetError> {
        for plaintext in encode(message) {
            let sealed = self.seal(&plaintext)?;
            let _sending = lock(&self.sending);
            (&*self.stream).write_all(&record(self.stage, &sealed)?)?;
        }
        Ok(())
    }

    /// Says that this Mac is there whenever it has said nothing for a while, until the end.
    fn keep_alive(&self) {
        let every = self.limits.ping_every;
        let mut left = every;
        loop {
            let ended = wait_while(&self.has_ended, &self.ended, left, |ended| ended.is_none());
            if ended.is_some() {
                return;
            }
            drop(ended);
            let mut last_sent = lock(&self.last_sent);
            left = every.saturating_sub(last_sent.elapsed());
            if left.is_zero() {
                if let Err(e) =
                    self.write_within(self.limits.send_frame, &mut last_sent, &Message::Ping)
                {
                    self.end(e);
                }
                left = every;
            }
        }
    }

    fn seal(&self, plaintext: &[u8]) -> Result<Vec<u8>, NetError> {
        let mut sealed = vec![0; plaintext.len() + TAG];
        lock(&self.noise).write_message(plaintext, &mut sealed)?;
        Ok(sealed)
    }

    /// Waits for the next message. Any error is the end.
    pub(crate) fn hear(&self) -> Result<Message, NetError> {
        self.check_open()?;
        let message = self.read().map_err(|e| self.end(e))?;
        // One that was already here when the connection was closed is not delivered.
        self.check_open()?;
        Ok(message)
    }

    fn read(&self) -> Result<Message, NetError> {
        let limits = &self.limits;
        let mut stream = Timed::from_first_byte(&self.stream, limits.idle, limits.receive_frame);
        let mut decoder = FrameDecoder::for_stage(self.stage, limits);
        let (mut sealed, mut plaintext) = (Vec::new(), Vec::new());
        loop {
            read_record(&mut stream, self.stage, &mut sealed)?;
            plaintext.resize(sealed.len(), 0);
            let len = lock(&self.noise).read_message(&sealed, &mut plaintext)?;
            if let Some(message) = decoder.push(&plaintext[..len])? {
                return Ok(message);
            }
        }
    }
}

/// Closes the connection when its last holder is dropped.
pub(crate) struct Open(pub(crate) Arc<Link>);

impl Open {
    pub(crate) fn start(
        stream: Arc<TcpStream>,
        noise: TransportState,
        stage: Stage,
        limits: &Limits,
    ) -> Result<Self, NetError> {
        // The handshake's. It fails only when the other Mac has closed the connection already.
        let _ = stream.set_write_timeout(None);
        let link = Arc::new(Link {
            stream,
            noise: Mutex::new(noise),
            stage,
            limits: limits.clone(),
            opened: Instant::now(),
            last_sent: Mutex::new(Instant::now()),
            sending: Mutex::default(),
            ended: Mutex::default(),
            has_ended: Condvar::new(),
        });
        let pinging = link.clone();
        thread::Builder::new()
            .spawn(move || pinging.keep_alive())
            .map_err(NetError::no_thread)?;
        Ok(Self(link))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// An open connection to a paired Mac.
pub struct Session {
    open: Arc<Open>,
    peer: PublicKey,
    is_dialer: bool,
}

impl Session {
    pub(crate) fn start(
        stream: Arc<TcpStream>,
        (peer, noise): Agreed,
        is_dialer: bool,
        limits: &Limits,
    ) -> Result<Self, NetError> {
        let open = Open::start(stream, noise, Stage::Session, limits)?;
        info!(is_dialer, "session opened");
        Ok(Self {
            open: Arc::new(open),
            peer,
            is_dialer,
        })
    }

    pub fn peer(&self) -> &PublicKey {
        &self.peer
    }

    /// The side that dialled sends its hello first.
    pub fn is_dialer(&self) -> bool {
        self.is_dialer
    }

    pub fn closer(&self) -> Closer {
        Closer::of_connection(&self.open.0)
    }

    /// One half per direction, so that both Macs can send at once. The connection closes when
    /// both are dropped. Neither can close it from another thread: for that, take
    /// [`closer`](Self::closer) first.
    pub fn split(self) -> (Sender, Receiver) {
        (Sender(self.open.clone()), Receiver(self.open))
    }
}

pub struct Sender(Arc<Open>);

impl Sender {
    /// Returns once the system has taken it all, which says nothing about the other Mac having
    /// applied it. A frame over its cap is refused before any byte leaves, and the session goes
    /// on; any other error is its end.
    ///
    /// [`Frame::Closing`] ends it: this waits for a ping being sent, writes it, waits for the other
    /// Mac to close, each for [`Limits::farewell`] at most, and closes. Keep
    /// reading meanwhile, so that what crosses it doesn't destroy it.
    pub fn send(&mut self, frame: Frame) -> Result<(), NetError> {
        let link = &self.0.0;
        link.check_open()?;
        let message = Message::Frame(frame);
        if !message.fits(&link.limits) {
            return Err(NetError::TooLarge);
        }
        let written = match &message {
            Message::Frame(Frame::Closing(_)) => link.write_last(&message),
            _ => link.write(&message),
        };
        written.map_err(|e| link.end(e))
    }
}

pub struct Receiver(Arc<Open>);

impl Receiver {
    /// Waits for the next frame. Any error is the session's end.
    pub fn recv(&mut self) -> Result<Frame, NetError> {
        let link = &self.0.0;
        loop {
            if let Message::Frame(frame) = link.hear()? {
                return Ok(frame);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::{Dialer, Listener, StaticKey, Trust};

    /// Both ends of a session. The listener goes with them, since it closes what it opened.
    pub(crate) fn pair(limits: &Limits) -> (Listener, Session, Session) {
        let key = StaticKey::generate().unwrap();
        let trust: Trust = Arc::new(|_| true);
        let anywhere = "127.0.0.1:0".parse().unwrap();
        let listener = Listener::start(anywhere, &key, trust.clone(), limits.clone()).unwrap();
        let mut dialer = Dialer::new(&key, trust, limits.clone());
        let far = dialer.next(listener.local_address()).unwrap();
        let near = listener.next(Duration::from_secs(60)).unwrap().unwrap();
        (listener, near, far)
    }

    #[test]
    fn a_frame_already_read_when_the_session_is_closed_is_not_delivered() {
        let (_listener, near, far) = pair(&Limits::default());
        let closer = near.closer();
        let link = near.open.0.clone();
        let (mut sender, _far) = far.split();
        let (_sender, mut receiver) = near.split();

        // It has the record and can't open it until the close has happened.
        let noise = lock(&link.noise);
        let reading = thread::spawn(move || receiver.recv());
        sender.send(Frame::Hello(vec![1])).unwrap();
        thread::sleep(Duration::from_millis(500));
        closer.close();
        drop(noise);
        assert_eq!(reading.join().unwrap(), Err(NetError::Closed));
    }

    #[test]
    fn a_session_that_ended_leaves_nothing_behind() {
        let (_listener, near, _far) = pair(&Limits::default());
        let link = Arc::downgrade(&near.open.0);
        drop(near);
        // Its thread holds it too, and by itself would only look at the next ping, in 15 seconds.
        let start = Instant::now();
        while link.strong_count() > 0 {
            assert!(start.elapsed() < Duration::from_secs(6), "its thread stays");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_send_that_waits_for_another_gets_no_more_time() {
        let limits = Limits {
            send_frame: Duration::from_secs(3),
            // More than the system could take at once.
            batch_body: 64 * 1024 * 1024,
            ..Limits::default()
        };
        let (_listener, near, _far) = pair(&limits);
        let link = near.open.0.clone();
        let (mut sender, _receiver) = near.split();
        let ping = lock(&link.last_sent);
        let sending = thread::spawn(move || {
            let bytes = vec![0; 64 * 1024 * 1024];
            let start = Instant::now();
            let ended = sender.send(Frame::Batch {
                bytes,
                remaining: 0,
            });
            (ended, start.elapsed())
        });
        thread::sleep(Duration::from_millis(2_500));
        drop(ping);
        let (ended, took) = sending.join().unwrap();
        assert_eq!(ended, Err(NetError::TimedOut));
        assert!(took < Duration::from_millis(4_500), "{took:?}");
    }

    /// A ping to a Mac that has stopped reading holds it for as long as a message may take.
    #[test]
    fn the_last_message_doesnt_wait_for_a_ping_that_is_stuck() {
        let limits = Limits {
            farewell: Duration::from_millis(300),
            ..Limits::default()
        };
        let (_listener, near, _far) = pair(&limits);
        let link = near.open.0.clone();
        let (mut sender, _receiver) = near.split();
        let pinging = thread::spawn(move || {
            let ping = lock(&link.last_sent);
            // Only the end of the connection frees it, or this test giving up.
            let start = Instant::now();
            while link.check_open().is_ok() && start.elapsed() < Duration::from_secs(5) {
                thread::sleep(Duration::from_millis(10));
            }
            drop(ping);
        });
        thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        let ended = sender.send(Frame::Closing(crate::Farewell::Unpaired));
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!(ended, Err(NetError::TimedOut));
        pinging.join().unwrap();
    }

    #[test]
    fn the_last_message_has_its_whole_time_after_a_slow_ping() {
        let limits = Limits {
            farewell: Duration::from_millis(1_000),
            ..Limits::default()
        };
        let (_listener, near, far) = pair(&limits);
        let link = near.open.0.clone();
        let (mut sender, mut receiver) = near.split();
        let (_far_sender, mut far_receiver) = far.split();
        let reading = thread::spawn(move || receiver.recv());
        let ping = lock(&link.last_sent);
        let writes = link.hold_sends();
        let closing = Frame::Closing(crate::Farewell::Unpaired);
        let last = closing.clone();
        let sending = thread::spawn(move || sender.send(last));
        thread::sleep(Duration::from_millis(600));
        drop(ping);
        thread::sleep(Duration::from_millis(600));
        drop(writes);
        assert_eq!(far_receiver.recv(), Ok(closing));
        assert_eq!(sending.join().unwrap(), Ok(()));
        assert!(reading.join().unwrap().is_err());
    }

    #[test]
    fn a_close_between_sends_waits_for_the_one_in_progress() {
        let limits = Limits {
            // More than the system could take at once.
            batch_body: 64 * 1024 * 1024,
            ..Limits::default()
        };
        let (_listener, near, _far) = pair(&limits);
        let link = near.open.0.clone();
        let (mut sender, _receiver) = near.split();
        let bytes = vec![0; 64 * 1024 * 1024];
        let remaining = 0;
        let sending = thread::spawn(move || sender.send(Frame::Batch { bytes, remaining }));
        thread::sleep(Duration::from_millis(500));
        let closing = link.clone();
        let closing = thread::spawn(move || closing.close_between_sends());
        thread::sleep(Duration::from_millis(500));
        assert_eq!(link.check_open(), Ok(()));
        // The plain one cuts it, and then nothing waits.
        link.close();
        assert_eq!(sending.join().unwrap(), Err(NetError::Closed));
        closing.join().unwrap();
    }
}
