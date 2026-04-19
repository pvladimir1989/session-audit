//! Time-bucketing utilities for timeline and heatmap views.

use chrono::{DateTime, Duration, Utc};

use crate::classify::{Category, Classifier};
use crate::transcript::{Session, ToolCall};

#[derive(Debug, Clone)]
pub struct TimeBucket {
    pub start: DateTime<Utc>,
    /// Category counts for this bucket.
    pub counts: Vec<(Category, usize)>,
    pub total: usize,
}

/// Bucket a session's calls by wall time. Calls without a timestamp are ignored.
/// Returns contiguous buckets from the first to the last call (inclusive) so that
/// gaps in activity show up as zero-height bars rather than missing entries.
pub fn bucket_by_time(
    session: &Session,
    classifier: &Classifier,
    bucket_secs: u64,
) -> Vec<TimeBucket> {
    let timestamped: Vec<&ToolCall> = session
        .calls
        .iter()
        .filter(|c| c.timestamp.is_some())
        .collect();
    if timestamped.is_empty() {
        return Vec::new();
    }

    let start = timestamped
        .iter()
        .map(|c| c.timestamp.unwrap())
        .min()
        .unwrap();
    let end = timestamped
        .iter()
        .map(|c| c.timestamp.unwrap())
        .max()
        .unwrap();

    let bucket = Duration::seconds(bucket_secs as i64);
    let anchor = align_down(start, bucket_secs);

    let n = ((end - anchor).num_seconds() / bucket_secs as i64) as usize + 1;
    let mut buckets: Vec<TimeBucket> = (0..n)
        .map(|i| TimeBucket {
            start: anchor + bucket * i as i32,
            counts: Vec::new(),
            total: 0,
        })
        .collect();

    for call in timestamped {
        let ts = call.timestamp.unwrap();
        let idx = ((ts - anchor).num_seconds() / bucket_secs as i64) as usize;
        if idx >= buckets.len() {
            continue;
        }
        let cat = classifier.classify(call).category;
        let b = &mut buckets[idx];
        b.total += 1;
        if let Some(entry) = b.counts.iter_mut().find(|(c, _)| *c == cat) {
            entry.1 += 1;
        } else {
            b.counts.push((cat, 1));
        }
    }

    buckets
}

fn align_down(t: DateTime<Utc>, bucket_secs: u64) -> DateTime<Utc> {
    let secs = t.timestamp();
    let aligned = secs - (secs % bucket_secs as i64);
    DateTime::<Utc>::from_timestamp(aligned, 0).unwrap_or(t)
}
