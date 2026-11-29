//! Cumulative reported token usage across the entire session.

use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SessionUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_hit_tokens: Option<u64>,
    /// At least one model response omitted one or more usage counts.
    pub incomplete: bool,
}

impl SessionUsage {
    pub(super) fn add(
        &mut self,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        cache_hit_tokens: Option<u64>,
    ) {
        self.input_tokens = sum_reported(self.input_tokens, input_tokens);
        self.output_tokens = sum_reported(self.output_tokens, output_tokens);
        self.cache_hit_tokens = sum_reported(self.cache_hit_tokens, cache_hit_tokens);
        self.incomplete |=
            input_tokens.is_none() || output_tokens.is_none() || cache_hit_tokens.is_none();
    }
}

// Preserve known totals when a response omits usage. Saturate rather than wrap.
fn sum_reported(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.saturating_add(right)),
        (known, None) | (None, known) => known,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreported_usage_stays_unknown_and_overflow_saturates() {
        assert_eq!(sum_reported(None, None), None);
        assert_eq!(sum_reported(None, Some(0)), Some(0));
        assert_eq!(sum_reported(Some(u64::MAX), Some(1)), Some(u64::MAX));
    }
}
