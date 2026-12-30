//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::fmt::Display;

use aho_corasick::{AhoCorasick, MatchKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secret {
    bytes: Vec<u8>,
}

impl Secret {
    /// Returns the length of the secret in bytes.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Returns the length of the secret in bytes.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Check if the `sample` is long enough to contain this secret.
    pub fn fits_into(&self, sample: &str) -> bool {
        // The length of the byte string is a lower bound. Every other encoding
        // requires more than one byte per the byte of the secret.
        self.len() <= sample.len()
    }

    /// Returns the secret as a direct byte pattern.
    ///
    /// For example, if the secret was `[0x41, 0x42, 0x43]`, the returned
    /// pattern would match the string `"abcd"` when the string is converted to
    /// a direct pattern as well.
    fn byte_direct_pattern(&self) -> Pattern {
        Pattern::from(self.bytes.as_slice())
    }

    /// Returns the secret as a word-based byte pattern.
    ///
    /// For example, if the secret was `[0x41, 0x42, 0x43]`, the returned
    /// pattern would match the string `"41 42 43 QQ"` when the string is parsed
    /// as a word-based hex pattern. It would also match the string
    /// `"65 66 67 QQ"` if the string was parsed as a word-based decimal pattern.
    fn byte_word_pattern(&self) -> Pattern {
        Pattern::from(self.bytes.iter().cloned().map(Some).collect::<Vec<_>>().as_slice())
    }

    /// Returns the secret as a contiguous hex pattern.
    ///
    /// For example, if the secret was `[0x41, 0x42, 0x43]`, the returned
    /// pattern would match the string `"414243AB"` when the string is converted to
    /// a direct pattern.
    fn contiguous_hex_pattern(&self) -> Pattern {
        let hex_string = self.bytes.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().concat();
        Pattern::from(hex_string.as_bytes())
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self { bytes: value.as_bytes().to_owned() }
    }
}

impl TryFrom<Vec<u8>> for Secret {
    type Error = Vec<u8>;

    /// Takes the bytes as a secret as-is.
    ///
    /// # Errors
    ///
    /// If the bytes contain the byte `0xFF`, an error is returned. The byte
    /// `0xFF` is reserved for internal processing.
    fn try_from(bytes: Vec<u8>) -> Result<Self, Self::Error> {
        if bytes.contains(&0xFF) { Err(bytes) } else { Ok(Self { bytes }) }
    }
}

impl Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.bytes))
    }
}

struct Pattern {
    symbols: Vec<u8>,
}

impl From<&[u8]> for Pattern {
    fn from(value: &[u8]) -> Self {
        Self { symbols: value.into() }
    }
}

impl From<&[Option<u8>]> for Pattern {
    fn from(value: &[Option<u8>]) -> Self {
        Self {
            symbols: value
                .iter()
                .map(|value| match value {
                    Some(value) => *value,
                    None => 0xFF,
                })
                .collect(),
        }
    }
}

impl AsRef<[u8]> for Pattern {
    fn as_ref(&self) -> &[u8] {
        &self.symbols
    }
}

pub struct Sample {
    direct: Pattern,
    decimal_words: Pattern,
    hex_words: Pattern,
}

impl Sample {
    pub fn new(content: &str) -> Self {
        let words: Vec<_> = content.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        let decimal_words: Vec<_> = words.iter().map(|word| word.parse().ok()).collect();
        let hex_words: Vec<_> = words.iter().map(|word| parse_hex_byte(word)).collect();
        let direct = Pattern::from(content.as_bytes());
        let decimal_words = Pattern::from(decimal_words.as_slice());
        let hex_words = Pattern::from(hex_words.as_slice());
        Self { direct, decimal_words, hex_words }
    }
}

/// Parses a hexadecimal byte with an optional `0x` prefix.
fn parse_hex_byte(word: &str) -> Option<u8> {
    let digits = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")).unwrap_or(word);
    u8::from_str_radix(digits, 16).ok()
}

pub struct SecretMatcher {
    secrets: Vec<Secret>,
    direct_matcher: AhoCorasick,
    word_matcher: AhoCorasick,
    hex_string_matcher: AhoCorasick,
}

impl SecretMatcher {
    pub fn new(secrets: impl IntoIterator<Item = Secret>) -> Self {
        let secrets: Vec<_> = secrets.into_iter().filter(|secret| !secret.is_empty()).collect();
        let direct_patterns = secrets.iter().map(Secret::byte_direct_pattern);
        let word_patterns = secrets.iter().map(Secret::byte_word_pattern);
        let hex_string_patterns = secrets.iter().map(Secret::contiguous_hex_pattern);
        let direct_matcher = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostFirst)
            .ascii_case_insensitive(false)
            .build(direct_patterns)
            .expect("normally only fails for too large inputs");
        let word_matcher = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostFirst)
            .ascii_case_insensitive(false)
            .build(word_patterns)
            .expect("normally only fails for too large inputs");
        let hex_string_matcher = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostFirst)
            .ascii_case_insensitive(true)
            .build(hex_string_patterns)
            .expect("normally only fails for too large inputs");
        Self { secrets, direct_matcher, word_matcher, hex_string_matcher }
    }

    pub fn matches(&self, sample: &Sample) -> Vec<&Secret> {
        let matches = self
            .direct_matcher
            .find_iter(&sample.direct)
            .chain(self.hex_string_matcher.find_iter(&sample.direct))
            .chain(self.word_matcher.find_iter(&sample.decimal_words))
            .chain(self.word_matcher.find_iter(&sample.hex_words));
        let mut matched_pattern_ids: Vec<_> = matches.map(|m| m.pattern().as_usize()).collect();
        matched_pattern_ids.sort();
        matched_pattern_ids.dedup();
        matched_pattern_ids.into_iter().map(|id| self.secrets.get(id).expect("secret not saved")).collect()
    }

    pub fn secrets(&self) -> &[Secret] {
        &self.secrets
    }
}

#[cfg(test)]
mod tests {
    use googletest::{assert_that, matchers::*};
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::text("secret", "the secret is out")]
    #[case::decimal_no_space("secret", "[115,101,99,114,101,116]")]
    #[case::decimal_pretty("secret", &format!("{:#?}", Some(b"secret")))]
    #[case::decimal_surrounded("secret", "[208, 6, 115, 101, 99, 114, 101, 116, 0]")]
    #[case::hex_lowercase("jklmno", "6a 6b 6c 6d 6e 6f")]
    #[case::hex_uppercase("jklmno", "6A 6B 6C 6D 6E 6F")]
    #[case::hex_prefix("secret", "[0x73, 0x65, 0x63, 0x72, 0x65, 0x74]")]
    #[case::hex_colon("secret", "73:65:63:72:65:74")]
    #[case::hex_debug("secret", &format!("{:02x?}", b"secret"))]
    #[case::hex_unpadded("\x01\x0a\x7f", "1, a, 7f")]
    #[case::hex_padded("\x01\x0a\x7f", "01, 0a, 7f")]
    #[case::hex_continuous_lowercase("jklmno", "6a6b6c6d6e6f")]
    #[case::hex_continuous_uppercase("jklmno", "6A6B6C6D6E6F")]
    #[case::hex_continuous_prefix("secret", "0x736563726574")]
    #[case::hex_continuous_padded("\x01\x0a\x7f", "010a7f")]
    #[case::non_ascii("jelszó", &format!("{:?}", "jelszó".as_bytes()))]
    fn contains_match(#[case] secret: &str, #[case] value: &str) {
        let secret = Secret::from(secret);
        let sample = Sample::new(value);
        let matcher = SecretMatcher::new([secret.clone()]);
        assert_that!(
            matcher.matches(&sample).first(),
            some(eq(&&secret)),
            "secret `\"{secret}\"` expected in `\"{value}\"`"
        );
    }

    #[rstest]
    #[case::empty_value("secret", "")]
    #[case::empty_secret("", "[115, 101, 99]")]
    #[case::empty_secret_and_value("", "")]
    #[case::unrelated_text("secret", "take_ownership")]
    #[case::unrelated_bytes("secret", "[1, 2, 3, 4, 5, 6, 7, 8]")]
    #[case::text_case_differs("secret", "SECRET")]
    #[case::truncated("secret", "[115, 101, 99, 114, 101]")]
    #[case::reordered("secret", "[101, 115, 99, 114, 101, 116]")]
    #[case::interrupted_by_byte("secret", "[115, 101, 99, 0, 114, 101, 116]")]
    #[case::interrupted_by_word("secret", "[115, 101, 99], other: [114, 101, 116]")]
    #[case::first_number_longer("\x0fe", "[115, 101]")]
    #[case::last_number_longer("e\x0b", "[101, 116]")]
    #[case::number_too_large("secret", "[371, 357, 355, 370, 357, 372]")]
    fn contains_no_match(#[case] secret: &str, #[case] value: &str) {
        let secret = Secret::from(secret);
        let sample = Sample::new(value);
        let matcher = SecretMatcher::new([secret.clone()]);
        assert_that!(matcher.matches(&sample).first(), none(), "secret `\"{secret}\"` NOT expected in `\"{value}\"`");
    }

    #[test]
    fn match_correct_secret() {
        let expected = Secret::from("bob");
        let sample = Sample::new("today bob sent a message to aliiice");
        let matcher = SecretMatcher::new([Secret::from("alice"), Secret::from("bob")]);
        assert_that!(matcher.matches(&sample).first(), some(eq(&&expected)));
    }
}
