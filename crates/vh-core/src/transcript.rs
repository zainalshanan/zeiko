use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::config::BrandConfig;
use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordToken {
    pub id: String,
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default = "default_conf")]
    pub confidence: f32,
    #[serde(default)]
    pub speaker: Option<String>,
    #[serde(default)]
    pub is_filler: bool,
    #[serde(default)]
    pub cut: bool,
}

fn default_conf() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SilenceSpan {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionCue {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub word_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transcript {
    pub source_media: String,
    pub provider: String,
    pub language: String,
    pub duration_ms: u64,
    pub words: Vec<WordToken>,
    #[serde(default)]
    pub silences: Vec<SilenceSpan>,
}

const FILLER_WORDS: &[&str] = &["um", "uh", "erm", "hmm", "uhh", "umm", "ah"];

/// Fillers that often carry tone or a reaction ("hmm… then he called", "ah, right").
/// Automatic cleanup leaves these in; only an explicit request cuts them.
const EXPRESSIVE_FILLERS: &[&str] = &["hmm", "ah"];

/// True for a flagged filler that may be expressive and should survive automatic cleanup.
pub fn is_expressive_filler(text: &str) -> bool {
    let cleaned = text
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    EXPRESSIVE_FILLERS.contains(&cleaned.as_str())
}

impl Transcript {
    pub fn load(path: &Path) -> VhResult<Self> {
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> VhResult<()> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    /// Flag common spoken fillers ("um", "uh", etc.) and detect dead-air gaps > min_silence_ms.
    pub fn annotate_fillers_and_silences(&mut self, min_silence_ms: u64) {
        self.silences.clear();
        let mut prev_end = 0u64;
        for w in &mut self.words {
            let cleaned = w
                .text
                .trim()
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            w.is_filler = FILLER_WORDS.contains(&cleaned.as_str());

            if w.start_ms > prev_end && (w.start_ms - prev_end) >= min_silence_ms {
                self.silences.push(SilenceSpan {
                    start_ms: prev_end,
                    end_ms: w.start_ms,
                });
            }
            if w.end_ms > prev_end {
                prev_end = w.end_ms;
            }
        }
    }

    /// Group uncut words into tight, readable subtitle cues (e.g. 4–6 words per cue or pause break).
    pub fn build_captions(&self, max_words_per_cue: usize, max_gap_ms: u64) -> Vec<CaptionCue> {
        let max_words = max_words_per_cue.max(1);
        let mut cues = Vec::new();
        let mut current: Vec<&WordToken> = Vec::new();

        for w in self.words.iter().filter(|w| !w.cut) {
            let should_flush = if let Some(last) = current.last() {
                current.len() >= max_words
                    || w.start_ms.saturating_sub(last.end_ms) > max_gap_ms
                    || last.text.ends_with('.')
                    || last.text.ends_with('?')
                    || last.text.ends_with('!')
            } else {
                false
            };

            if should_flush && !current.is_empty() {
                cues.push(Self::make_cue(cues.len() + 1, &current));
                current.clear();
            }
            current.push(w);
        }

        if !current.is_empty() {
            cues.push(Self::make_cue(cues.len() + 1, &current));
        }

        cues
    }

    fn make_cue(index: usize, words: &[&WordToken]) -> CaptionCue {
        let start_ms = words.first().map(|w| w.start_ms).unwrap_or(0);
        let end_ms = words.last().map(|w| w.end_ms).unwrap_or(start_ms);
        let text = words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let word_ids = words.iter().map(|w| w.id.clone()).collect();
        CaptionCue {
            index,
            start_ms,
            end_ms,
            text,
            word_ids,
        }
    }

    /// Export standard SubRip (.srt) subtitles.
    pub fn to_srt(&self, max_words_per_cue: usize) -> String {
        let cues = self.build_captions(max_words_per_cue, 650);
        let mut out = String::new();
        for cue in cues {
            out.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                cue.index,
                format_srt_time(cue.start_ms),
                format_srt_time(cue.end_ms),
                cue.text
            ));
        }
        out
    }

    /// Export styled Advanced SubStation Alpha (.ass) subtitles with CapCut-grade presets & auto-fit.
    pub fn to_ass(
        &self,
        brand: &BrandConfig,
        width: u32,
        height: u32,
        max_words_per_cue: usize,
    ) -> String {
        self.to_ass_styled(brand, width, height, max_words_per_cue, &brand.captions.style)
    }

    /// CapCut-grade caption presets:
    /// - "hormozi-pop"   : Bold uppercase popping captions (2–3 words, active word pops + accent color)
    /// - "karaoke-read"  : Smooth reading captions (3–5 words, active word highlighted cleanly as read)
    /// - "box-pill"      : CapCut dark pill backdrop behind crisp captions
    /// - "viral-bounce"  : High-energy 1–2 word punchy bounce-in captions
    /// - "minimal-clean" : Refined Apple/documentary subtitle look
    /// - "editorial-sub" : Subtle cinema/editorial lower-third subtitle bar (6 words, clean readability)
    /// - "editorial-thin": One small thin word at a time (Inter Display Light) at chest height, soft halo, blur-free pop
    /// Always auto-fits long words/URLs inside safe margins and bridges micro-gaps so captions never disappear!
    pub fn to_ass_styled(
        &self,
        brand: &BrandConfig,
        width: u32,
        height: u32,
        max_words_per_cue: usize,
        preset_raw: &str,
    ) -> String {
        self.to_ass_styled_filtered(brand, width, height, max_words_per_cue, preset_raw, &[], None)
    }

    /// Same as `to_ass_styled`, additionally omitting words inside any `(start_ms, end_ms)`
    /// `suppress_ranges` window so burned captions never double up over kinetic typography or title cards.
    pub fn to_ass_styled_filtered(
        &self,
        brand: &BrandConfig,
        width: u32,
        height: u32,
        max_words_per_cue: usize,
        preset_raw: &str,
        suppress_ranges: &[(u64, u64)],
        caption_y: Option<f64>,
    ) -> String {
        if !suppress_ranges.is_empty() {
            let mut filtered = self.clone();
            for w in &mut filtered.words {
                let mid = (w.start_ms + w.end_ms) / 2;
                if suppress_ranges.iter().any(|(s, e)| mid >= *s && mid <= *e) {
                    w.cut = true;
                }
            }
            return filtered.to_ass_styled_filtered(
                brand,
                width,
                height,
                max_words_per_cue,
                preset_raw,
                &[],
                caption_y,
            );
        }
        let preset = preset_raw.trim().to_lowercase();
        let (eff_max_words, base_fs_1080, uppercase, border_style, outline_w, shadow_d, pos_y_ratio, accent_hex) =
            match preset.as_str() {
                "hormozi-pop" | "pop" | "popping" => (
                    3usize,
                    78.0_f64,
                    true,
                    1u32,
                    7u32,
                    3u32,
                    0.79_f64,
                    "#FACC15", // punchy Hormozi yellow
                ),
                "viral-bounce" | "bounce" => (
                    2usize,
                    86.0_f64,
                    true,
                    1u32,
                    7u32,
                    3u32,
                    0.77_f64,
                    brand.captions.active_word_color.as_str(),
                ),
                "box-pill" | "pill" | "box" => (
                    4usize,
                    66.0_f64,
                    false,
                    3u32, // opaque box pill behind text
                    16u32,
                    0u32,
                    0.81_f64,
                    brand.captions.active_word_color.as_str(),
                ),
                "minimal-clean" | "minimal" | "clean" => (
                    5usize,
                    56.0_f64,
                    false,
                    1u32,
                    3u32,
                    2u32,
                    0.84_f64,
                    "#E2E8F0",
                ),
                "editorial-thin" | "thin" | "stacked-editorial" => (
                    1usize,
                    54.0_f64,
                    false,
                    1u32,
                    2u32,
                    0u32,
                    // Chest height: below the chin in a medium shot, above the Reels buttons.
                    0.70_f64,
                    "#FFFFFF",
                ),
                "editorial-sub" | "editorial" | "cinema" => (
                    6usize,
                    46.0_f64,
                    false,
                    3u32,
                    10u32,
                    0u32,
                    0.88_f64,
                    "#F8FAFC",
                ),
                _ => (
                    // "karaoke-read" / default reading highlight
                    max_words_per_cue.clamp(3, 5),
                    70.0_f64,
                    false,
                    1u32,
                    6u32,
                    2u32,
                    brand.captions.position_y_ratio.clamp(0.72, 0.86),
                    brand.captions.active_word_color.as_str(),
                ),
            };

        let mut cues = self.build_captions(eff_max_words, 750);
        // Bridge small gaps (<= 450ms) and guarantee minimum cue visibility (>= 260ms) so captions NEVER blink out!
        for i in 0..cues.len() {
            if cues[i].end_ms < cues[i].start_ms + 260 {
                cues[i].end_ms = cues[i].start_ms + 260;
            }
            if i + 1 < cues.len() {
                let next_start = cues[i + 1].start_ms;
                if next_start > cues[i].end_ms && next_start - cues[i].end_ms <= 450 {
                    cues[i].end_ms = next_start;
                } else if cues[i].end_ms > next_start {
                    cues[i].end_ms = next_start;
                }
            }
        }

        let word_map: HashMap<&str, &WordToken> = self
            .words
            .iter()
            .map(|w| (w.id.as_str(), w))
            .collect();

        // Scale off the SHORTER edge (`min(w, h) / 1080`) so 9:16 portrait (1080x1920) NEVER blows up 1.78x!
        let short_edge = width.min(height) as f64;
        let scale = (short_edge / 1080.0).max(0.45);
        let base_fs = (base_fs_1080 * scale).round() as u32;
        let primary_ass = hex_to_ass_bgr(&brand.captions.base_color);
        let accent_ass = hex_to_ass_bgr(accent_hex);
        let is_thin = matches!(preset.as_str(), "editorial-thin" | "thin" | "stacked-editorial");
        let outline_ass = if is_thin {
            // Barely-there dark halo (blurred) so thin type stays readable on bright skies
            "&HC8000000".to_string()
        } else if border_style == 3 {
            "&H550A0E17".to_string()
        } else {
            hex_to_ass_bgr(&brand.captions.outline_color)
        };
        let back_ass = if border_style == 3 {
            "&H400A0E17".to_string()
        } else {
            "&H90000000".to_string()
        };
        let margin_x = ((width as f64) * 0.075).round() as u32; // generous safe left/right margins
        let safe_width = (width as f64) - (margin_x as f64 * 2.0);
        // On a phone the app's own text and buttons cover the bottom, so no style starts below them.
        let floor = match brand.safe_zones.get("9:16") {
            Some(zone) if height as f64 > width as f64 * 1.5 => 1.0 - zone.bottom,
            _ => 1.0,
        };
        let pos_y_ratio = caption_y.map(|y| y.clamp(0.08, 0.95)).unwrap_or(pos_y_ratio.min(floor));
        let margin_v = ((1.0 - pos_y_ratio) * height as f64).round() as u32;
        let font_name = if is_thin {
            // Shipped in assets/fonts/stack (compositor passes it to libass via fontsdir)
            "Inter Display Light"
        } else if uppercase {
            "Arial Black"
        } else {
            "Segoe UI"
        };
        let bold_flag = if is_thin { 0 } else { -1 };

        let mut out = format!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: {width}\nPlayResY: {height}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
             [V4+ Styles]\n\
             Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
             Style: Default,{font_name},{base_fs},{primary_ass},{accent_ass},{outline_ass},{back_ass},{bold_flag},0,0,0,100,100,0,0,{border_style},{outline_w},{shadow_d},2,{margin_x},{margin_x},{margin_v},1\n\n\
             [Events]\n\
             Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
        );

        let is_pop = matches!(preset.as_str(), "hormozi-pop" | "pop" | "popping");
        let is_bounce = matches!(preset.as_str(), "viral-bounce" | "bounce");
        let is_minimal = matches!(preset.as_str(), "minimal-clean" | "minimal" | "clean");

        for cue in &cues {
            let tokens: Vec<&WordToken> = cue
                .word_ids
                .iter()
                .filter_map(|id| word_map.get(id.as_str()).copied())
                .collect();
            if tokens.is_empty() {
                continue;
            }

            // Compute auto-fit font size so even long URLs ("yourbusiness.com") NEVER clip off-screen!
            let disp_texts: Vec<String> = tokens
                .iter()
                .map(|t| {
                    let s = escape_ass_text(&t.text);
                    if uppercase { s.to_uppercase() } else { s }
                })
                .collect();
            let longest_word = disp_texts.iter().map(|s| s.chars().count()).max().unwrap_or(1);
            let total_chars: usize = disp_texts.iter().map(|s| s.chars().count() + 1).sum();
            let char_width_factor = if uppercase { 0.66 } else { 0.56 };
            // Must fit single longest word on 1 line AND full cue in <= 2 lines!
            let max_fs_single = (safe_width / (longest_word as f64 * char_width_factor)).floor() as u32;
            let max_fs_two_line = ((safe_width * 1.85) / (total_chars.max(1) as f64 * char_width_factor)).floor() as u32;
            let fit_fs = base_fs.min(max_fs_single).min(max_fs_two_line).max(34);
            let fs_tag = if fit_fs < base_fs {
                format!("\\fs{fit_fs}")
            } else {
                String::new()
            };

            if is_thin {
                // One thin word, soft halo, gentle settle-in (no box, no stroke)
                out.push_str(&format!(
                    "Dialogue: 0,{},{},Default,,0,0,0,,{{{fs_tag}\\blur4\\fscx94\\fscy94\\t(0,160,\\fscx100\\fscy100)\\fad(90,60)}}{}\n",
                    format_ass_time(cue.start_ms),
                    format_ass_time(cue.end_ms),
                    disp_texts.join(" ")
                ));
                continue;
            }

            if is_minimal {
                // Clean single line per cue with soft fade-in
                out.push_str(&format!(
                    "Dialogue: 0,{},{},Default,,0,0,0,,{{{fs_tag}\\fad(80,60)}}{}\n",
                    format_ass_time(cue.start_ms),
                    format_ass_time(cue.end_ms),
                    disp_texts.join(" ")
                ));
                continue;
            }

            // CapCut-authentic per-word active highlight (0% flicker, exact active word lighting & pop!)
            for (idx, tok) in tokens.iter().enumerate() {
                let seg_start = if idx == 0 {
                    cue.start_ms
                } else {
                    tok.start_ms.max(cue.start_ms)
                };
                let seg_end = if idx + 1 == tokens.len() {
                    cue.end_ms
                } else {
                    tokens[idx + 1].start_ms.max(seg_start + 40).min(cue.end_ms)
                };
                if seg_end <= seg_start {
                    continue;
                }

                let mut line = String::new();
                if is_bounce && idx == 0 {
                    line.push_str(&format!(
                        "{{{fs_tag}\\fscx84\\fscy84\\t(0,75,\\fscx108\\fscy108)\\t(75,150,\\fscx100\\fscy100)}}"
                    ));
                } else if !fs_tag.is_empty() {
                    line.push_str(&format!("{{{fs_tag}}}"));
                }

                for (j, word_txt) in disp_texts.iter().enumerate() {
                    if j > 0 {
                        line.push(' ');
                    }
                    if j == idx {
                        if is_pop {
                            // Active word pops larger + bright accent color!
                            let pop_fs = ((fit_fs as f64) * 1.13).round() as u32;
                            line.push_str(&format!(
                                "{{\\c{accent_ass}\\fs{pop_fs}}}{word_txt}{{\\c{primary_ass}\\fs{fit_fs}}}"
                            ));
                        } else {
                            line.push_str(&format!(
                                "{{\\c{accent_ass}}}{word_txt}{{\\c{primary_ass}}}"
                            ));
                        }
                    } else {
                        line.push_str(word_txt);
                    }
                }

                out.push_str(&format!(
                    "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
                    format_ass_time(seg_start),
                    format_ass_time(seg_end),
                    line
                ));
            }
        }

        out
    }

    /// Import an existing .srt file and synthesize word-level timestamps by proportional distribution.
    pub fn from_srt(srt_text: &str, source_media: impl Into<String>) -> VhResult<Self> {
        let mut words = Vec::new();
        let mut word_idx = 1usize;
        let mut max_end = 0u64;

        for block in srt_text.replace("\r\n", "\n").split("\n\n") {
            let lines: Vec<&str> = block
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if lines.len() < 3 {
                continue;
            }
            let timing_line = lines.iter().find(|l| l.contains("-->"));
            let Some(timing) = timing_line else {
                continue;
            };
            let parts: Vec<&str> = timing.split("-->").map(str::trim).collect();
            if parts.len() != 2 {
                continue;
            }
            let start_ms = parse_srt_time(parts[0])?;
            let end_ms = parse_srt_time(parts[1])?;
            if end_ms > max_end {
                max_end = end_ms;
            }

            let timing_pos = lines.iter().position(|l| *l == *timing).unwrap_or(1);
            let text = lines[timing_pos + 1..].join(" ");
            let tokens: Vec<&str> = text.split_whitespace().collect();
            if tokens.is_empty() {
                continue;
            }

            let total_chars: usize = tokens.iter().map(|t| t.chars().count().max(1)).sum();
            let span = end_ms.saturating_sub(start_ms).max(1);
            let mut cursor = start_ms;

            for (i, tok) in tokens.iter().enumerate() {
                let weight = tok.chars().count().max(1) as f64 / total_chars as f64;
                let w_end = if i + 1 == tokens.len() {
                    end_ms
                } else {
                    (cursor + (span as f64 * weight).round() as u64).min(end_ms)
                };
                words.push(WordToken {
                    id: format!("w{word_idx:04}"),
                    text: (*tok).to_string(),
                    start_ms: cursor,
                    end_ms: w_end.max(cursor + 1),
                    confidence: 1.0,
                    speaker: None,
                    is_filler: false,
                    cut: false,
                });
                word_idx += 1;
                cursor = w_end;
            }
        }

        let mut t = Self {
            source_media: source_media.into(),
            provider: "srt-import".to_string(),
            language: "en".to_string(),
            duration_ms: max_end,
            words,
            silences: Vec::new(),
        };
        t.annotate_fillers_and_silences(700);
        Ok(t)
    }

    pub fn word_time_range(&self, start_word_id: &str, end_word_id: &str) -> Option<(u64, u64)> {
        let start = self.words.iter().find(|w| w.id == start_word_id)?;
        let end = self.words.iter().find(|w| w.id == end_word_id)?;
        Some((start.start_ms, end.end_ms.max(start.end_ms)))
    }
}

pub fn format_srt_time(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let mins = (ms % 3_600_000) / 60_000;
    let secs = (ms % 60_000) / 1_000;
    let millis = ms % 1_000;
    format!("{hours:02}:{mins:02}:{secs:02},{millis:03}")
}

pub fn format_ass_time(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let mins = (ms % 3_600_000) / 60_000;
    let secs = (ms % 60_000) / 1_000;
    let cs = (ms % 1_000) / 10;
    format!("{hours}:{mins:02}:{secs:02}.{cs:02}")
}

fn parse_srt_time(s: &str) -> VhResult<u64> {
    let normalized = s.replace('.', ",");
    let parts: Vec<&str> = normalized.split(',').collect();
    if parts.len() != 2 {
        return Err(VhError::Validation(format!("Invalid SRT timestamp: {s}")));
    }
    let hms: Vec<&str> = parts[0].split(':').collect();
    if hms.len() != 3 {
        return Err(VhError::Validation(format!("Invalid SRT HMS: {s}")));
    }
    let h: u64 = hms[0]
        .parse()
        .map_err(|_| VhError::Validation(format!("Invalid hour in {s}")))?;
    let m: u64 = hms[1]
        .parse()
        .map_err(|_| VhError::Validation(format!("Invalid minute in {s}")))?;
    let sec: u64 = hms[2]
        .parse()
        .map_err(|_| VhError::Validation(format!("Invalid second in {s}")))?;
    let ms: u64 = parts[1]
        .parse()
        .map_err(|_| VhError::Validation(format!("Invalid ms in {s}")))?;
    Ok(h * 3_600_000 + m * 60_000 + sec * 1_000 + ms)
}

fn escape_ass_text(s: &str) -> String {
    s.replace('{', "(").replace('}', ")").replace('\n', " ")
}

/// Convert "#RRGGBB" into ASS "&H00BBGGRR".
fn hex_to_ass_bgr(hex: &str) -> String {
    let clean = hex.trim_start_matches('#');
    if clean.len() == 6 {
        let r = &clean[0..2];
        let g = &clean[2..4];
        let b = &clean[4..6];
        format!("&H00{b}{g}{r}").to_uppercase()
    } else {
        "&H00FFFFFF".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_roundtrip_and_fillers() {
        let srt = "1\n00:00:00,000 --> 00:00:02,000\nUm hello world today\n\n2\n00:00:03,200 --> 00:00:05,000\nThis is VideoHarness.\n";
        let t = Transcript::from_srt(srt, "raw/demo.mp4").unwrap();
        assert_eq!(t.words.len(), 7);
        assert!(t.words[0].is_filler);
        assert_eq!(t.silences.len(), 1);
        assert!(t.to_srt(4).contains("VideoHarness."));
        let ass = t.to_ass_styled(&BrandConfig::default(), 1080, 1920, 4, "hormozi-pop");
        assert!(ass.contains("[V4+ Styles]"));
        assert!(ass.contains("VIDEOHARNESS."));
        assert!(ass.contains("\\c&H"));

        // Suppressing 3000..5500ms omits "This is VideoHarness." so kinetic typography never doubles up
        let filtered = t.to_ass_styled_filtered(
            &BrandConfig::default(),
            1920,
            1080,
            6,
            "editorial-sub",
            &[(3000, 5500)],
            Some(0.75),
        );
        assert!(!filtered.contains("VideoHarness."));
        // caption_y moves them: 25% of 1080 up from the bottom, also when words are suppressed.
        assert!(filtered.contains(",2,144,144,270,1\n"), "{filtered}");
        assert!(filtered.contains("hello"));
    }
}
