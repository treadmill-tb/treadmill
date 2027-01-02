pub mod hex_slice {
    //! Wrapper type around a slice to print it as a lower-case hex
    //! string.
    use std::fmt;

    /// Wrapper type around a slice to print it as a lower-case hex
    /// string. Implements both [`Display`](fmt::Display) and
    /// [`Debug`](fmt::Debug).
    pub struct HexSlice<'a>(pub &'a [u8]);

    impl<'a> fmt::Debug for HexSlice<'a> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            for b in self.0.iter() {
                write!(f, "{:0>2x}", *b)?;
            }

            Ok(())
        }
    }

    impl<'a> fmt::Display for HexSlice<'a> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{self:?}")
        }
    }
}

/// Based on https://serde.rs/custom-date-format.html.
pub mod chrono {
    use chrono::TimeDelta;

    /// A non-negative duration in the single-unit form `fundu`'s default parser
    /// reads back: whole seconds (`90s`) where exact, else nanoseconds.
    /// `fundu`'s own `Display` writes compound forms (`1m 30s`) that it does
    /// not parse.
    pub fn duration_string(duration: TimeDelta) -> String {
        match duration.num_nanoseconds() {
            Some(nanos) if duration.subsec_nanos() != 0 => format!("{nanos}ns"),
            _ => format!("{}s", duration.num_seconds()),
        }
    }

    pub mod optional_duration {
        use chrono::TimeDelta;
        use serde::{Deserialize, Deserializer, Serializer};

        pub fn serialize<S>(duration: &Option<TimeDelta>, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            match duration.as_ref() {
                Some(duration) => serializer.serialize_some(&super::duration_string(*duration)),
                None => serializer.serialize_none(),
            }
        }
        pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<TimeDelta>, D::Error>
        where
            D: Deserializer<'de>,
        {
            Option::<&str>::deserialize(deserializer)?
                .map(|s| {
                    fundu::DurationParser::new()
                        .parse(s)
                        .map_err(serde::de::Error::custom)?
                        .try_into()
                        .map_err(serde::de::Error::custom)
                })
                .transpose()
        }
    }

    pub mod duration {
        use chrono::TimeDelta;
        use serde::{Deserialize, Deserializer, Serializer};

        pub fn serialize<S>(duration: &TimeDelta, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            serializer.serialize_str(&super::duration_string(*duration))
        }

        pub fn deserialize<'de, D>(deserializer: D) -> Result<TimeDelta, D::Error>
        where
            D: Deserializer<'de>,
        {
            String::deserialize(deserializer)
                .map(|s| {
                    fundu::DurationParser::new()
                        .parse(&s)
                        .map_err(serde::de::Error::custom)?
                        .try_into()
                        .map_err(serde::de::Error::custom)
                })
                // same as Result::flatten, since that hasn't been stabilized
                .and_then(|x| x)
        }
    }
}

/// Human-readable durations in configuration files and on the command line,
/// such as `500ms`, `1h 30m` or `7d`.
///
/// For use as `#[serde(with = "treadmill_rs::util::human_duration")]`, or as a
/// clap `value_parser` through [`parse`](human_duration::parse).
pub mod human_duration {
    use std::time::Duration;

    use jiff::{Span, SpanRelativeTo};
    use serde::{Deserialize, Deserializer, Serializer};

    /// Parse a duration. Days and weeks are fixed multiples of 24 hours. Months
    /// and years have no fixed length and are rejected.
    pub fn parse(s: &str) -> Result<Duration, jiff::Error> {
        // A bare zero is the one number that needs no unit.
        if s.trim() == "0" {
            return Ok(Duration::ZERO);
        }
        s.trim()
            .parse::<Span>()?
            .to_duration(SpanRelativeTo::days_are_24_hours())?
            .try_into()
    }

    pub fn serialize<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        jiff::fmt::serde::unsigned_duration::friendly::compact::required::serialize(
            duration, serializer,
        )
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        parse(&String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// A value that must not appear in logs.
///
/// The wrapper is transparent on the wire — these types exist to be sent, and
/// serialize as the bare inner value — and redacts only [`Debug`], which is
/// what tracing and `{:?}` reach for. There is deliberately no `Display`,
/// `Deref`, `AsRef` or `PartialEq`: every read is a visible
/// [`expose`](Self::expose), and no comparison silently picks up a
/// non-constant-time `==`.
#[derive(Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Secret(value)
    }

    pub fn expose(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> std::fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Secret, human_duration};
    use crate::api::switchboard::AuthToken;

    #[test]
    fn human_durations_parse() {
        const HOUR: u64 = 3600;
        for (text, expected) in [
            ("0", Duration::ZERO),
            ("0s", Duration::ZERO),
            ("500us", Duration::from_micros(500)),
            ("100ms", Duration::from_millis(100)),
            ("2s", Duration::from_secs(2)),
            ("30m", Duration::from_secs(1800)),
            ("30 min", Duration::from_secs(1800)),
            ("24h", Duration::from_secs(24 * HOUR)),
            ("1h 30m", Duration::from_secs(5400)),
            ("1h30m", Duration::from_secs(5400)),
            ("2hours 5minutes", Duration::from_secs(7500)),
            ("7d", Duration::from_secs(7 * 24 * HOUR)),
            ("7days", Duration::from_secs(7 * 24 * HOUR)),
            ("2w", Duration::from_secs(14 * 24 * HOUR)),
        ] {
            assert_eq!(human_duration::parse(text).unwrap(), expected, "{text}");
        }
    }

    #[test]
    fn ambiguous_human_durations_are_rejected() {
        for text in [
            "",
            "10",
            "-5s",
            "5s ago",
            "1month",
            "1M",
            "1y",
            "1 fortnight",
        ] {
            assert!(human_duration::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn debug_does_not_leak_the_value() {
        let secret = Secret::new("hunter2".to_string());
        assert!(!format!("{secret:?}").contains("hunter2"));

        let token = AuthToken([0xab; 32]);
        let rendered = format!("{token:?}");
        assert!(!rendered.contains("ab"));
        assert!(!rendered.contains(&token.encode_for_http()));
    }

    #[test]
    fn serde_is_transparent() {
        let secret = Secret::new("hunter2".to_string());
        assert_eq!(
            serde_json::to_string(&secret).unwrap(),
            serde_json::to_string("hunter2").unwrap()
        );
        assert_eq!(
            serde_json::from_str::<Secret<String>>("\"hunter2\"")
                .unwrap()
                .expose(),
            "hunter2"
        );
    }
}
