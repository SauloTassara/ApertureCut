//! Port of Palmier Pro's WordCutPlanner (last-gpl-source, 8805801f).
//! Frame-based edit planning only: it does not mutate the FilmCraft timeline.
//! Additional validation rejects unsorted, overlapping or out-of-bounds words.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct Word {
    pub start_frame: i64,
    pub end_frame: i64,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRange {
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Aggressiveness { Tight, Balanced, Loose }

impl Aggressiveness {
    pub fn kept_gap_ms(self) -> u64 {
        match self { Self::Tight => 60, Self::Balanced => 150, Self::Loose => 320 }
    }
    pub fn kept_gap_frames(self, fps_num: u32, fps_den: u32) -> Result<i64, &'static str> {
        if fps_num == 0 || fps_den == 0 || fps_num as u64 > 240 * fps_den as u64 {
            return Err("invalid frame rate");
        }
        let numerator = self.kept_gap_ms() * fps_num as u64;
        let denominator = 1000 * fps_den as u64;
        Ok(((numerator + denominator / 2) / denominator) as i64)
    }
}

pub fn cut_ranges(
    words: &[Word], clip_start: i64, clip_end: i64, keep_gap_frames: i64,
) -> Result<Vec<FrameRange>, &'static str> {
    if clip_start < 0 || clip_end <= clip_start || keep_gap_frames < 0 || words.len() > 100_000 {
        return Err("invalid clip bounds or word count");
    }
    let mut prev = clip_start;
    for word in words {
        if word.start_frame < prev || word.end_frame <= word.start_frame || word.end_frame > clip_end {
            return Err("words must be sorted, non-overlapping and inside the clip");
        }
        prev = word.end_frame;
    }
    let half = keep_gap_frames / 2;
    let mut ranges: Vec<FrameRange> = Vec::new();
    let mut k = 0;
    while k < words.len() {
        if !words[k].selected { k += 1; continue; }
        let mut l = k;
        while l + 1 < words.len() && words[l + 1].selected { l += 1; }
        let left = if k > 0 { words[k - 1].end_frame } else { clip_start };
        let right = if l + 1 < words.len() { words[l + 1].start_frame } else { clip_end };
        let run_start = words[k].start_frame;
        let run_end = words[l].end_frame;
        let keep_before = (run_start - left).max(0).min(half);
        let keep_after = (right - run_end).max(0).min(half);
        let start = clip_start.max((left + keep_before).min(run_start));
        let end = clip_end.min(run_end.max(right - keep_after));
        if end > start {
            if let Some(last) = ranges.last_mut().filter(|last| last.end >= start) {
                last.end = last.end.max(end);
            } else {
                ranges.push(FrameRange { start, end });
            }
        }
        k = l + 1;
    }
    Ok(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(start_frame:i64,end_frame:i64,selected:bool)->Word{Word{start_frame,end_frame,selected}}
    #[test]
    fn preserves_neighbouring_words_and_uses_palmier_padding() {
        let words=[w(10,20,false),w(30,40,true),w(50,60,true),w(75,90,false)];
        assert_eq!(cut_ranges(&words,0,100,6).unwrap(), vec![FrameRange{start:23,end:72}]);
    }
    #[test]
    fn selected_at_both_edges_never_cuts_unselected_word() {
        let words=[w(5,10,true),w(20,30,false),w(40,45,true)];
        assert_eq!(cut_ranges(&words,0,50,4).unwrap(),vec![FrameRange{start:2,end:18},FrameRange{start:32,end:48}]);
    }
    #[test]
    fn validates_temporal_input() {
        assert!(cut_ranges(&[w(10,20,false),w(19,30,true)],0,50,0).is_err());
        assert!(cut_ranges(&[w(1,51,true)],0,50,0).is_err());
        assert_eq!(cut_ranges(&[],0,100,4).unwrap(),vec![]);
    }
    #[test]
    fn integer_frame_rate_conversion() {
        assert_eq!(Aggressiveness::Balanced.kept_gap_frames(30_000,1001).unwrap(),4);
        assert_eq!(Aggressiveness::Loose.kept_gap_frames(60,1).unwrap(),19);
        assert!(Aggressiveness::Tight.kept_gap_frames(0,1).is_err());
    }
}
