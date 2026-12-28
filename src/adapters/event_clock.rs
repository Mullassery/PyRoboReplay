//! Puts messages without a header stamp on the same clock as those with one.

use chrono::{DateTime, Duration, Utc};

/// Clocks closer than this are the same clock seen with some latency.
const SAME_CLOCK_SECONDS: i64 = 10;

/// The offset between header stamps and receive times over a recording.
///
/// A simulated robot stamps headers in simulated time while the recorder often
/// uses wall time. Without a correction its velocity commands and transforms,
/// which have no usable stamp, would land years away from its sensor data.
pub struct EventClock {
    /// (receive time, header stamp - receive time), by receive time
    offsets: Vec<(DateTime<Utc>, Duration)>,
}

impl EventClock {
    /// `samples` holds (receive time, header stamp) pairs in any order.
    pub fn new(samples: Vec<(DateTime<Utc>, DateTime<Utc>)>) -> Self {
        let mut sizes: Vec<Duration> = samples.iter().map(|(log, at)| (*at - *log).abs()).collect();
        sizes.sort();
        let differs = sizes
            .get(sizes.len() / 2)
            .is_some_and(|median| *median > Duration::seconds(SAME_CLOCK_SECONDS));
        let mut offsets: Vec<_> = if differs {
            samples.iter().map(|(log, at)| (*log, *at - *log)).collect()
        } else {
            Vec::new()
        };
        offsets.sort();
        EventClock { offsets }
    }

    /// The event time for a message received at `log_time`: the receive time,
    /// moved by the offset of the nearest stamped message when clocks differ.
    pub fn event_time(&self, log_time: DateTime<Utc>) -> DateTime<Utc> {
        let next = self.offsets.partition_point(|(log, _)| *log < log_time);
        let nearest = self.offsets[next.saturating_sub(1)..]
            .iter()
            .take(2)
            .min_by_key(|(log, _)| (*log - log_time).abs());
        nearest.map_or(log_time, |(_, offset)| log_time + *offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp_millis(milliseconds).unwrap()
    }

    #[test]
    fn latency_is_not_a_different_clock() {
        let clock = EventClock::new(vec![(at(100_000), at(99_000)), (at(200_000), at(199_500))]);
        assert_eq!(clock.event_time(at(150_000)), at(150_000));
        assert_eq!(EventClock::new(vec![]).event_time(at(5)), at(5));
    }

    #[test]
    fn simulated_time_follows_the_nearest_stamped_message() {
        // Wall time runs twice as fast as simulated time
        let clock = EventClock::new(vec![(at(1_002_000), at(1_000)), (at(1_000_000), at(0))]);
        assert_eq!(clock.event_time(at(999_900)), at(-100));
        assert_eq!(clock.event_time(at(1_000_100)), at(100));
        assert_eq!(clock.event_time(at(1_001_900)), at(900));
        assert_eq!(clock.event_time(at(1_003_000)), at(2_000));
    }
}
