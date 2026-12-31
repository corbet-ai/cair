// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright 2026 Julian Y. Richard Corbet

//! A transcript for the eye: in paragraphs to read, or as subtitles to a film.
//! Both follow the pauses of the voice, so both need the times of the words.

use crate::{Transcript, Word};
use std::fmt::Write;

/// A pause this long after the end of a sentence starts a paragraph. Reading
/// aloud for 13 minutes had 34 of them; no pause inside a sentence was as long
/// as two seconds, and only two were longer than this.
const PARAGRAPH_MS: u64 = 1_500;

/// Subtitles as they are common in film and television: at most two lines of
/// 42 columns, at most seven seconds, and none that only flashes up.
const COLUMNS: usize = 42;
const LONGEST_MS: u64 = 7_000;
const SHORTEST_MS: u64 = 1_000;
/// The voice has stopped: the subtitle goes, and the next word starts another.
const SILENCE_MS: u64 = 1_000;

/// The text with a blank line wherever the voice stopped after a sentence.
/// Without times, or where they do not cover the whole text, it is the text as
/// the model gave it: no word is ever left out for the sake of the form.
pub fn paragraphs(t: &Transcript) -> String {
    let space = space_of(t.language.as_deref());
    let mut out = String::with_capacity(t.text.len());
    let mut before: Option<&Word> = None;
    for word in &t.words {
        if let Some(before) = before {
            let new = ends_sentence(&before.text) && pause(before, word) >= PARAGRAPH_MS;
            out.push_str(if new { "\n\n" } else { space });
        }
        out.push_str(&word.text);
        before = Some(word);
    }
    let letters = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    if letters(&out) == letters(&t.text) {
        out
    } else {
        t.text.clone()
    }
}

/// One subtitle: when it is shown, and its lines from top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub lines: Vec<String>,
}

/// The subtitles of a transcript; none when it has no times.
pub fn cues(t: &Transcript) -> Vec<Cue> {
    let space = space_of(t.language.as_deref());
    let mut groups: Vec<&[Word]> = Vec::new();
    let mut rest = t.words.as_slice();
    while !rest.is_empty() {
        let (group, after) = rest.split_at(first_group(rest, space));
        groups.push(group);
        rest = after;
    }
    let starts: Vec<u64> = groups.iter().map(|g| g[0].start_ms).collect();
    let mut cues = Vec::with_capacity(groups.len());
    for (i, group) in groups.iter().enumerate() {
        let start = starts[i];
        let next = starts.get(i + 1).copied().unwrap_or(u64::MAX);
        let end = group[group.len() - 1].end_ms;
        cues.push(Cue {
            start_ms: start,
            // A short word stays long enough to be read, if the next one lets it.
            end_ms: end.max((start + SHORTEST_MS).min(next)),
            lines: lines(group, space).unwrap_or_else(|| vec![joined(group, space)]),
        });
    }
    cues
}

/// How many of these words the next subtitle shows, at least one.
fn first_group(words: &[Word], space: &str) -> usize {
    let mut n = 1;
    while n < words.len() {
        if pause(&words[n - 1], &words[n]) >= SILENCE_MS {
            return n;
        }
        let too_long = words[n].end_ms.saturating_sub(words[0].start_ms) > LONGEST_MS;
        if too_long || lines(&words[..=n], space).is_none() {
            // It is full. Better a little shorter and cut where the speaker
            // cuts: after a sentence, else after a comma, but not so early
            // that hardly anything is left.
            let later_half = n.div_ceil(2)..=n;
            let after = |ends: fn(&str) -> bool| {
                let mut places = later_half.clone().rev();
                places.find(|&i| ends(&words[i - 1].text))
            };
            return after(ends_sentence).or(after(ends_clause)).unwrap_or(n);
        }
        n += 1;
    }
    n
}

/// The words in one line or, if they need it, in two of about the same width;
/// `None` when they do not fit. A single word fits, however long it is.
fn lines(words: &[Word], space: &str) -> Option<Vec<String>> {
    let one = joined(words, space);
    if words.len() == 1 || width(&one) <= COLUMNS {
        return Some(vec![one]);
    }
    let halves = (1..words.len()).map(|i| {
        let (upper, lower) = words.split_at(i);
        (joined(upper, space), joined(lower, space))
    });
    let widest = |(upper, lower): &(String, String)| width(upper).max(width(lower));
    let best = halves.min_by_key(widest)?;
    (widest(&best) <= COLUMNS).then(|| vec![best.0, best.1])
}

/// The subtitles as a WebVTT file, the form browsers and players read.
pub fn web_vtt(cues: &[Cue]) -> String {
    let mut out = "WEBVTT\n".to_owned();
    for cue in cues {
        // Writing to a String cannot fail.
        let _ = write!(out, "\n{} --> {}\n", clock(cue.start_ms), clock(cue.end_ms));
        for line in &cue.lines {
            // What WebVTT would read as markup or as a time line.
            let line = line
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// `01:02:03.004`
fn clock(ms: u64) -> String {
    let (s, ms) = (ms / 1_000, ms % 1_000);
    format!("{:02}:{:02}:{:02}.{ms:03}", s / 3_600, s / 60 % 60, s % 60)
}

fn pause(before: &Word, after: &Word) -> u64 {
    after.start_ms.saturating_sub(before.end_ms)
}

/// What stands between two words: nothing in Chinese and Japanese.
fn space_of(language: Option<&str>) -> &'static str {
    match language {
        Some("zh" | "ja") => "",
        _ => " ",
    }
}

fn joined(words: &[Word], space: &str) -> String {
    let words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    words.join(space)
}

/// Columns on the screen. The characters of East Asia take two each.
fn width(text: &str) -> usize {
    text.chars()
        .map(|c| if c >= '\u{2e80}' { 2 } else { 1 })
        .sum()
}

/// The last character that is not a closing quotation mark or bracket.
fn last(word: &str) -> Option<char> {
    word.trim_end_matches(['"', '\'', '”', '“', '’', '»', '«', ')', ']', '」', '』'])
        .chars()
        .next_back()
}

fn ends_sentence(word: &str) -> bool {
    matches!(last(word), Some('.' | '?' | '!' | '…' | '。' | '？' | '！'))
}

fn ends_clause(word: &str) -> bool {
    matches!(last(word), Some(',' | ';' | ':' | '–' | '—' | '、' | '，'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words of 400 ms with 100 ms between them; `|` in the text is a pause of
    /// as many seconds as the number behind it.
    fn said(text: &str, language: &str) -> Transcript {
        let (mut words, mut now) = (Vec::new(), 0);
        for part in text.split_whitespace() {
            if let Some(secs) = part.strip_prefix('|') {
                now += secs.parse::<u64>().unwrap() * 1_000;
                continue;
            }
            words.push(Word {
                text: part.to_owned(),
                start_ms: now,
                end_ms: now + 400,
            });
            now += 500;
        }
        let space = space_of(Some(language));
        Transcript {
            text: joined(&words, space),
            language: Some(language.to_owned()),
            words,
            ..Transcript::default()
        }
    }

    #[test]
    fn a_long_pause_after_a_sentence_starts_a_paragraph_and_one_inside_does_not() {
        let t = said("So it is. |2 Next, |3 we go. On.", "en");
        assert_eq!(paragraphs(&t), "So it is.\n\nNext, we go. On.");
    }

    #[test]
    fn no_word_is_lost_where_the_times_do_not_cover_the_text() {
        let mut t = said("one two three", "en");
        t.words.remove(1);
        assert_eq!(paragraphs(&t), "one two three");
        t.words.clear();
        assert_eq!(paragraphs(&t), "one two three");
        assert!(cues(&t).is_empty());
    }

    #[test]
    fn a_subtitle_has_two_lines_at_most_and_ends_where_the_speaker_ends() {
        let t = said(
            "Here is a first sentence of some length, and it comes to its end. \
             Then another one begins.",
            "en",
        );
        let two = cues(&t);
        assert_eq!(
            two[0].lines,
            [
                "Here is a first sentence of some",
                "length, and it comes to its end."
            ]
        );
        assert_eq!((two[0].start_ms, two[0].end_ms), (0, 6_900));
        assert_eq!(two[1].lines, ["Then another one begins."]);
        // Without the end of a sentence it is a comma that parts them.
        let t = said(&t.text.replace("end. Then", "end then"), "en");
        assert_eq!(
            cues(&t)[0].lines,
            ["Here is a first sentence of some length,"]
        );
    }

    #[test]
    fn every_word_is_shown_once_in_order_and_no_subtitle_is_too_large() {
        let text = "a bb ccc, dddd eeeee ffffff. ggggggg |1 hhhhhhhh iiiiiiiii ".repeat(40);
        let t = said(&text, "de");
        let cues = cues(&t);
        let shown: Vec<&str> = cues
            .iter()
            .flat_map(|c| &c.lines)
            .map(|l| l.as_str())
            .collect();
        assert_eq!(shown.join(" "), t.text);
        for (i, cue) in cues.iter().enumerate() {
            assert!(cue.lines.len() <= 2 && cue.lines.iter().all(|l| width(l) <= COLUMNS));
            assert!(cue.end_ms > cue.start_ms && cue.end_ms - cue.start_ms <= LONGEST_MS);
            let next = cues.get(i + 1).map_or(u64::MAX, |c| c.start_ms);
            assert!(cue.end_ms <= next, "{cue:?} is still there at {next}");
        }
    }

    #[test]
    fn a_single_word_stays_a_second_and_a_very_long_one_is_shown_all_the_same() {
        let long = "x".repeat(60);
        let t = said(&format!("Ja. |5 {long}"), "de");
        let cues = cues(&t);
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (0, 1_000));
        assert_eq!(cues[1].lines, [long]);
    }

    #[test]
    fn japanese_is_written_without_spaces_and_counts_double() {
        let t = said(&"これは 長い 文章 です。 ".repeat(8), "ja");
        assert!(!paragraphs(&t).contains(' '));
        for line in cues(&t).iter().flat_map(|c| &c.lines) {
            assert!(
                !line.contains(' ') && line.chars().count() <= COLUMNS / 2,
                "{line}"
            );
        }
    }

    #[test]
    fn a_web_vtt_file_has_its_head_its_times_and_no_markup_of_the_speaker() {
        let cue = Cue {
            start_ms: 3_723_004,
            end_ms: 3_725_000,
            lines: vec!["R&D <b> -->".to_owned(), "zwei".to_owned()],
        };
        assert_eq!(
            web_vtt(&[cue]),
            "WEBVTT\n\n01:02:03.004 --> 01:02:05.000\nR&amp;D &lt;b&gt; --&gt;\nzwei\n"
        );
    }
}
