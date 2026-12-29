use std::time::Duration;

/// What a peer may make this Mac hold or wait for. The defaults are the product's; tests lower
/// them so as not to wait. Nothing checks them: `idle` must be well over the other Mac's
/// `ping_every`, none may be zero, and a duration too long to add to the present time panics.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Largest body of a batch, in bytes.
    pub batch_body: usize,
    /// Largest body of a hello and of a receipt, in bytes.
    pub small_body: usize,
    /// For the TCP connection alone.
    pub connect: Duration,
    /// For the whole handshake, however it is split.
    pub handshake: Duration,
    /// A ping goes out when nothing else has for this long.
    pub ping_every: Duration,
    /// Waiting for a frame to begin.
    pub idle: Duration,
    /// For one whole frame, from its first byte.
    pub receive_frame: Duration,
    /// For the peer to take one whole frame.
    pub send_frame: Duration,
    /// Incoming handshakes in progress.
    pub handshakes: usize,
    /// The same, from one IP address.
    pub handshakes_per_address: usize,
    /// Before the second dial; each wait doubles the one before.
    pub first_wait: Duration,
    pub longest_wait: Duration,
    /// The waits start over once the last session is this old.
    pub steady_after: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            batch_body: 4 * 1024 * 1024,
            small_body: 64 * 1024,
            connect: Duration::from_secs(5),
            handshake: Duration::from_secs(10),
            ping_every: Duration::from_secs(15),
            idle: Duration::from_secs(45),
            receive_frame: Duration::from_secs(60),
            send_frame: Duration::from_secs(60),
            handshakes: 8,
            handshakes_per_address: 2,
            first_wait: Duration::from_secs(1),
            longest_wait: Duration::from_secs(60),
            steady_after: Duration::from_secs(60),
        }
    }
}
