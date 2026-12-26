//! Ink to Text: a drawing read as handwriting by the system, Apple's Vision on a Mac, on this machine and nowhere else. It reads a picture, so the strokes are drawn for it, black on white and as large as it reads best.

use super::paint;
use super::stroke::{Brush, Effect, Frame, Stroke};

/// What was read, and where it stood.
#[derive(Clone, PartialEq, Debug)]
pub struct Words {
    /// Lines with `\n` between them.
    pub text: String,
    /// The box the ink of it filled.
    pub frame: Frame,
    /// The color of most of it, and about how large its letters are, in points.
    pub color: u32,
    pub size: f64,
}

/// How tall a line of writing is in the picture that is read, in pixels.
const TALL: f64 = 96.;
/// How many times as long as it is tall a line is that is read as writing, and the most times a short one is said over to be that long.
const FULL: f64 = 14.;
const MOST: f64 = 8.;

/// Whether this system reads handwriting at all.
pub fn reads() -> bool {
    cfg!(target_os = "macos")
}

/// The reader made ready, off the main thread, once while the app runs. The system builds it for each app the first time it is asked, which was half a minute, and keeps it from then on.
pub fn ready(languages: Vec<String>, cx: &gpui::App) {
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if reads() && !ASKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        let blank = paint::png(&image::RgbaImage::from_pixel(64, 64, image::Rgba([255; 4])));
        cx.background_executor().spawn(async move { drop(std::panic::catch_unwind(|| seen(&blank, &languages))) }).detach();
    }
}

/// The words these strokes are, none where they are none to it. Slow, a tenth of a second and more, so never on the main thread. `languages` are the window's codes, the likeliest first.
pub fn read(strokes: &[Stroke], languages: &[String]) -> Option<Words> {
    let strokes: Vec<Stroke> = strokes.iter().filter(|s| !s.dots.is_empty()).cloned().collect();
    let frame = strokes.iter().map(Stroke::inked).reduce(Frame::and)?;
    let lines = lines(&strokes);
    let line = frame.tall() / lines as f64;
    // Every pen as one of a middling width: a thin one is lost in the picture and a marker fills its letters.
    let wide = (line * 0.055).max(0.2);
    let plain = std::sync::Arc::new(Brush { wide, tall: wide, steady: true, ..Brush::default() });
    let drawn: Vec<Stroke> = strokes.iter().map(|s| Stroke { brush: plain.clone(), ..s.clone() }).collect();
    // A short word alone in a picture is not seen at all, or read upside down. Said over and over in one line it is read as writing is.
    let ways = frame.wide() / line.max(1.);
    let copies = if lines == 1 { (FULL / ways.max(0.2)).ceil().clamp(1., MOST) as usize } else { 1 };
    let apart = frame.wide() + line * 0.6;
    let drawn: Vec<Stroke> = (0..copies).flat_map(|n| drawn.iter().map(move |s| s.moved([n as f64 * apart, 0.]))).collect();
    let (ink, _) = paint::picture(&drawn, TALL / line.max(1.))?;
    let edge = (TALL * 0.5) as u32;
    let mut page = image::RgbaImage::from_pixel(ink.width() + 2 * edge, ink.height() + 2 * edge, image::Rgba([255; 4]));
    image::imageops::overlay(&mut page, &ink, edge as i64, edge as i64);
    let all = seen(&paint::png(&page), languages);
    let text = if copies > 1 { said_most(&all.join(" "), copies) } else { all.join("\n").trim().to_string() };
    if text.is_empty() {
        return None;
    }
    let longest = strokes.iter().max_by(|a, b| a.long().total_cmp(&b.long()))?;
    let color = if longest.brush.effect == Effect::None { longest.brush.color } else { longest.brush.effect.plain().unwrap_or(longest.brush.color) };
    // A line of a hand's writing, from its highest to its lowest, is about as tall as a face's own.
    let size = (line * 0.8).clamp(8., 96.).round();
    Some(Words { text, frame, color, size })
}

/// What was said so many times over, out of all that was read of it: the words dealt out to the times in their order, and what most of them have.
fn said_most(read: &str, copies: usize) -> String {
    // One letter over and over is read as one long word.
    let one = |w: &str| {
        let letters: Vec<char> = w.chars().collect();
        let long = letters.len();
        let again = (1..=long / 3).find(|n| long.is_multiple_of(*n) && letters.chunks(*n).all(|c| *c == letters[..*n]));
        again.map_or_else(|| w.to_string(), |n| letters[..n].iter().collect())
    };
    let words: Vec<String> = read.split_whitespace().map(one).collect();
    let mut told: Vec<(usize, String)> = Vec::new();
    let mut tell = |s: String| match told.iter_mut().find(|t| t.1 == s) {
        Some(t) => t.0 += 1,
        None => told.push((1, s)),
    };
    // As many words each time where they come out even, and else each word is a time of its own.
    let each = if words.len().is_multiple_of(copies) { (words.len() / copies).max(1) } else { 1 };
    words.chunks(each).for_each(|c| tell(c.join(" ")));
    let most = told.iter().map(|t| t.0).max().unwrap_or(0);
    told.into_iter().find(|t| t.0 == most).map(|t| t.1).unwrap_or_default()
}

/// How many lines of writing there are: the bands strokes stand in one under another, a stroke of no height (a dot, a dash) being nobody's line.
fn lines(strokes: &[Stroke]) -> usize {
    let mut tall: Vec<Frame> = strokes.iter().map(Stroke::frame).collect();
    let mut heights: Vec<f64> = tall.iter().map(Frame::tall).filter(|h| *h > 1.).collect();
    if heights.is_empty() {
        return 1;
    }
    heights.sort_by(f64::total_cmp);
    let middling = heights[heights.len() / 2];
    tall.retain(|f| f.tall() > middling * 0.4);
    tall.sort_by(|a, b| a.middle()[1].total_cmp(&b.middle()[1]));
    let mut count = 1;
    let mut last = tall.first().map_or(0., |f| f.middle()[1]);
    let mut foot = tall.first().map_or(0., |f| f.y1);
    for f in &tall {
        if f.middle()[1] > foot && f.middle()[1] - last > middling * 0.8 {
            (count, foot) = (count + 1, f.y1);
        }
        last = f.middle()[1];
        foot = foot.max(f.y1.min(f.middle()[1] + middling));
    }
    count
}

/// The code Vision has for a language of the window's.
#[cfg(any(target_os = "macos", test))]
fn code(language: &str) -> &'static str {
    match language {
        "zh-Hans" => "zh-Hans",
        "zh-Hant" => "zh-Hant",
        l if l.starts_with("ja") => "ja-JP",
        l if l.starts_with("ko") => "ko-KR",
        l if l.starts_with("fr") => "fr-FR",
        l if l.starts_with("de") => "de-DE",
        l if l.starts_with("es") => "es-ES",
        _ => "en-US",
    }
}

#[cfg(target_os = "macos")]
#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

/// The lines Vision reads in a picture, from the top down.
#[cfg(target_os = "macos")]
fn seen(png: &[u8], languages: &[String]) -> Vec<String> {
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSRect, NSString};
    let mut codes: Vec<&str> = Vec::new();
    for l in languages.iter().map(|l| code(l)).chain(["en-US"]) {
        if !codes.contains(&l) {
            codes.push(l);
        }
    }
    autoreleasepool(|_| {
        // SAFETY: Vision's own classes, there since macOS 10.15 and each message one they answer; all of it is made, used and let go on this one thread.
        unsafe {
            let request: Retained<AnyObject> = msg_send![class!(VNRecognizeTextRequest), new];
            // `VNRequestTextRecognitionLevelAccurate`: the one that reads a hand.
            let _: () = msg_send![&*request, setRecognitionLevel: 0isize];
            let _: () = msg_send![&*request, setUsesLanguageCorrection: true];
            let codes = NSArray::from_retained_slice(&codes.iter().map(|c| NSString::from_str(c)).collect::<Vec<_>>());
            let _: () = msg_send![&*request, setRecognitionLanguages: &*codes];
            let data = NSData::with_bytes(png);
            let none = NSDictionary::<NSString, AnyObject>::new();
            let handler: objc2::rc::Allocated<AnyObject> = msg_send![class!(VNImageRequestHandler), alloc];
            let handler: Retained<AnyObject> = msg_send![handler, initWithData: &*data, options: &*none];
            let all = NSArray::from_retained_slice(std::slice::from_ref(&request));
            let done: bool = msg_send![&*handler, performRequests: &*all, error: std::ptr::null_mut::<*mut AnyObject>()];
            let results: Option<Retained<NSArray<AnyObject>>> = msg_send![&*request, results];
            let Some(results) = results.filter(|_| done) else { return Vec::new() };
            let mut lines: Vec<(NSRect, String)> = Vec::new();
            for one in results.iter() {
                let best: Retained<NSArray<AnyObject>> = msg_send![&*one, topCandidates: 1usize];
                let Some(best) = best.firstObject() else { continue };
                let words: Retained<NSString> = msg_send![&*best, string];
                let at: NSRect = msg_send![&*one, boundingBox];
                lines.push((at, words.to_string()));
            }
            in_rows(lines.into_iter().map(|(r, w)| ([r.origin.x, 1. - r.origin.y - r.size.height, r.size.width, r.size.height], w)).collect())
        }
    })
}

/// Nothing here reads a hand off a Mac.
#[cfg(not(target_os = "macos"))]
fn seen(_png: &[u8], _languages: &[String]) -> Vec<String> {
    Vec::new()
}

/// Pieces of writing as lines: those side by side are one, from left to right.
#[cfg(any(target_os = "macos", test))]
fn in_rows(mut all: Vec<([f64; 4], String)>) -> Vec<String> {
    let middle = |r: &[f64; 4]| r[1] + r[3] / 2.;
    all.sort_by(|a, b| middle(&a.0).total_cmp(&middle(&b.0)));
    let mut rows: Vec<Vec<([f64; 4], String)>> = Vec::new();
    for one in all {
        match rows.last_mut() {
            Some(row) if (middle(&one.0) - middle(&row[0].0)).abs() < row[0].0[3].min(one.0[3]) * 0.5 => row.push(one),
            _ => rows.push(vec![one]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
            row.into_iter().map(|r| r.1).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::stroke::Dot;
    use super::*;

    fn line(all: &[[f64; 2]]) -> Stroke {
        Stroke::new(Arc::new(Brush::default()), all.iter().map(|p| Dot::new(*p, 0.5)).collect())
    }

    #[test]
    fn pieces_side_by_side_are_one_line() {
        let rows = in_rows(vec![([0.6, 0.1, 0.3, 0.2], "there".into()), ([0., 0.6, 0.3, 0.2], "you".into()), ([0., 0.12, 0.3, 0.2], "hello".into())]);
        assert_eq!(rows, ["hello there", "you"]);
    }

    #[test]
    fn a_word_said_over_is_what_most_of_the_times_were_read_as() {
        assert_eq!(said_most("night right night night night", 5), "night");
        assert_eq!(said_most("in time in time in tine", 3), "in time");
        assert_eq!(said_most("aaaaaaaa", 8), "a");
        assert_eq!(said_most("", 4), "");
    }

    #[test]
    fn lines_are_counted_by_where_strokes_stand() {
        let row = |y: f64| (0..6).map(move |n| line(&[[n as f64 * 20., y], [n as f64 * 20. + 9., y + 24.]]));
        assert_eq!(lines(&row(0.).collect::<Vec<_>>()), 1);
        assert_eq!(lines(&row(0.).chain(row(40.)).chain(row(80.)).collect::<Vec<_>>()), 3);
        assert_eq!(lines(&[line(&[[0., 0.], [9., 0.]])]), 1);
    }

    /// Block letters, which any reader of a hand must know.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_word_is_read() {
        let at = |x: f64, all: &[[f64; 2]]| line(&all.iter().map(|p| [p[0] + x, p[1]]).collect::<Vec<_>>());
        let all = [
            at(0., &[[0., 0.], [0., 40.]]), at(0., &[[20., 0.], [20., 40.]]), at(0., &[[0., 20.], [20., 20.]]), // H
            at(32., &[[18., 0.], [0., 0.], [0., 40.], [18., 40.]]), at(32., &[[0., 20.], [14., 20.]]), // E
            at(62., &[[0., 0.], [0., 40.], [18., 40.]]), // L
            at(92., &[[0., 0.], [0., 40.], [18., 40.]]),
            at(122., &(0..=24).map(|n| n as f64 / 24. * 6.283).map(|a| [13. - 13. * a.sin(), 20. - 20. * a.cos()]).collect::<Vec<_>>()), // O
        ];
        let read = read(&all, &["en".into()]).expect("something is read");
        assert_eq!(read.text.to_uppercase(), "HELLO");
        assert!(read.frame.wide() > 140.);
    }

    /// How well words written by hand are read, where they are given: `INK_WRITTEN`, a folder of InkML whose `textField` says what each is.
    #[test]
    #[ignore = "wants a folder of writing"]
    fn writing_of_people() {
        let folder = std::path::PathBuf::from(std::env::var("INK_WRITTEN").unwrap());
        let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        let (mut all, mut right, mut letters, mut off, mut spent) = (0, 0, 0, 0, std::time::Duration::ZERO);
        for file in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()) {
            let text = std::fs::read_to_string(&file).unwrap();
            let Some(said) = text.split("textField\">").nth(1).and_then(|t| t.split('<').next()) else { continue };
            let Some((strokes, _)) = super::super::inkml::read(&text, None) else { continue };
            let want = plain(said);
            if want.is_empty() {
                continue;
            }
            let from = std::time::Instant::now();
            let got = read(&strokes, &["en".into()]).map(|w| w.text).unwrap_or_default();
            spent += from.elapsed();
            let have = plain(&got);
            let (a, b): (Vec<char>, Vec<char>) = (want.chars().collect(), have.chars().collect());
            let mut row: Vec<usize> = (0..=b.len()).collect();
            for (i, x) in a.iter().enumerate() {
                let mut last = std::mem::replace(&mut row[0], i + 1);
                for (j, y) in b.iter().enumerate() {
                    let new = (row[j + 1] + 1).min(row[j] + 1).min(last + (x != y) as usize);
                    last = std::mem::replace(&mut row[j + 1], new);
                }
            }
            (all, letters, off) = (all + 1, letters + a.len(), off + row[b.len()]);
            if have == want { right += 1 } else { println!("{said} | {got}") }
        }
        println!("{right} of {all} words right, {off} of {letters} letters wrong, {:?} each", spent / all.max(1));
    }
}
