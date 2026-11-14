use crate::{Callback, Peer, Stats};
use acto::{AcTokioRuntime, ActoCell, ActoInput, ActoRef};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::sleep;

pub enum Input {
    Peers(BTreeMap<String, Peer>),
    GC,
    SizeSubscription(ActoRef<usize>),
}

fn gc(me: ActoRef<Input>, interval: Duration) {
    tokio::spawn(schedule_gc(me, interval));
}

async fn schedule_gc(me: ActoRef<Input>, interval: Duration) {
    sleep(interval).await;
    while !me.send(Input::GC) && !me.is_gone() {
        sleep(Duration::from_millis(10)).await;
    }
}

/// How long a peer may stay silent before it is dropped, for a swarm of `swarm` known peers.
///
/// Upstream: three times the expected interval between one peer's answers, which assumes
/// every answer arrives and every peer answers on schedule. That gives about one second per
/// swarm member (2.1 s for two peers, 3.2 s for three at the interactive settings). Answers are
/// random (the response rate limit lets only about `tau * phi` peers answer per round) and a
/// multicast packet can be lost, so gaps past that happen without the peer having gone.
/// AxiHub patch: `min_expiry` is a lower bound on the result.
pub(crate) fn peer_grace(tau: Duration, phi: f32, swarm: usize, min_expiry: Option<Duration>) -> Duration {
    let swarm = swarm.max(1) as f32;
    // we send min(swarmsize, ceil(tau * phi)) per cadence
    let expected_frequency = (tau.as_secs_f32() * phi).ceil().min(swarm) / tau.as_secs_f32();
    let frequency_per_peer = expected_frequency / swarm;
    // take per-peer cadence times three to account for jitter
    let grace = Duration::from_secs_f32(3.0 / frequency_per_peer);
    min_expiry.map_or(grace, |m| grace.max(m))
}

pub async fn updater(
    mut ctx: ActoCell<Input, AcTokioRuntime>,
    tau: Duration,
    phi: f32,
    mut callback: Callback,
    // AxiHub patch: the swarm size goes into the counters; `min_expiry` bounds the grace period.
    stats: Arc<Stats>,
    min_expiry: Option<Duration>,
) {
    let gc_interval = tau * 12345 / 9999;
    gc(ctx.me(), gc_interval);

    let mut peers = BTreeMap::new();
    #[allow(clippy::mutable_key_type)]
    let mut subscribers = BTreeSet::<ActoRef<usize>>::new();
    while let ActoInput::Message(msg) = ctx.recv().await {
        match msg {
            Input::Peers(msg) => {
                for (id, peer) in msg {
                    callback(&id, &peer);
                    if peers.insert(id, peer).is_none() {
                        stats.set_swarm_size(peers.len());
                        for sub in &subscribers {
                            sub.send(peers.len());
                        }
                    }
                }
            }
            Input::GC => {
                gc(ctx.me(), gc_interval);
                if peers.is_empty() {
                    continue;
                }
                let now = Instant::now();
                let per_peer_grace_period = peer_grace(tau, phi, peers.len(), min_expiry);
                peers.retain(|peer_id, peer| {
                    let age = now
                        .checked_duration_since(peer.last_seen)
                        .unwrap_or_default();
                    let keep = age < per_peer_grace_period;
                    if !keep {
                        stats.peer_expired();
                        callback(
                            peer_id,
                            &Peer {
                                last_seen: peer.last_seen,
                                addrs: vec![],
                                txt: Default::default(),
                            },
                        );
                    }
                    keep
                });
                stats.set_swarm_size(peers.len());
                for sub in &subscribers {
                    sub.send(peers.len());
                }
            }
            Input::SizeSubscription(sub) => {
                subscribers.insert(sub);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{peer_grace, schedule_gc, Input};
    use acto::{AcTokio, AcTokioRuntime, ActoCell, ActoHandle, ActoInput, ActoRuntime};
    use std::time::Duration;
    use tokio::{sync::mpsc, time::timeout};

    #[test]
    fn grace_grows_with_the_swarm_and_has_a_floor() {
        let (tau, phi) = (Duration::from_millis(700), 2.5);
        let secs = |n, min| peer_grace(tau, phi, n, min).as_secs_f64();
        // Upstream: about a second per swarm member.
        assert!((secs(2, None) - 2.1).abs() < 0.01);
        assert!((secs(3, None) - 3.15).abs() < 0.01);
        assert!((secs(6, None) - 6.3).abs() < 0.01);
        assert!(secs(1, None) > 1.0);
        // The floor lifts small swarms and leaves large ones alone.
        let floor = Some(Duration::from_secs(10));
        assert_eq!(secs(2, floor), 10.0);
        assert_eq!(secs(3, floor), 10.0);
        assert!((secs(20, floor) - 21.0).abs() < 0.01);
        assert_eq!(peer_grace(tau, phi, 0, None), peer_grace(tau, phi, 1, None));
    }

    #[tokio::test]
    async fn gc_stops_after_the_receiver_is_gone() {
        let runtime = AcTokio::from_handle("gc-test", tokio::runtime::Handle::current());
        let (gc_tx, mut gc_rx) = mpsc::unbounded_channel();
        let actor = runtime.spawn_actor(
            "updater",
            move |mut ctx: ActoCell<Input, AcTokioRuntime>| async move {
                if let ActoInput::Message(Input::GC) = ctx.recv().await {
                    gc_tx.send(()).unwrap();
                }
            },
        );

        schedule_gc(actor.me.clone(), Duration::from_millis(1)).await;
        timeout(Duration::from_secs(1), gc_rx.recv())
            .await
            .expect("GC was not received")
            .expect("GC observer was dropped");
        timeout(Duration::from_secs(1), actor.handle.join())
            .await
            .expect("actor did not terminate")
            .expect("actor panicked");

        timeout(
            Duration::from_millis(100),
            schedule_gc(actor.me, Duration::from_millis(1)),
        )
        .await
        .expect("GC kept retrying after actor termination");
    }
}
