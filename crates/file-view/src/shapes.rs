//! The shapes every Office file can have, in Office's own order and groups, and the gallery they are chosen in, one for Word, Excel and PowerPoint. A shape is known by its name in the file (`prstGeom`), and drawn small by the same geometry as on a page.

use std::rc::Rc;

use gpui::*;
use wordcraft_doc::drawn::Preset;
use wordcraft_layout::display::preset_geometry;
use wordcraft_layout::preset::Category;

use crate::i18n::{phrase, t};
use crate::office_ui::{Card, Cell, Face, Groups};

/// Office's shapes in Office's order: a heading, then the name in the file and its name in words.
pub const ALL: [(&str, &[(&str, &str)]); 8] = [
    (phrase("Lines|shapes"), &[
        ("line", phrase("Line|shape")),
        ("straightConnector1", phrase("Arrow")),
        ("bentConnector3", phrase("Elbow Connector")),
        ("curvedConnector3", phrase("Curved Connector")),
    ]),
    (phrase("Rectangles"), &[
        ("rect", phrase("Rectangle")),
        ("roundRect", phrase("Rounded Rectangle")),
        ("snip1Rect", phrase("Snip Single Corner Rectangle")),
        ("snip2SameRect", phrase("Snip Same Side Corner Rectangle")),
        ("snip2DiagRect", phrase("Snip Diagonal Corner Rectangle")),
        ("snipRoundRect", phrase("Snip and Round Single Corner Rectangle")),
        ("round1Rect", phrase("Round Single Corner Rectangle")),
        ("round2SameRect", phrase("Round Same Side Corner Rectangle")),
        ("round2DiagRect", phrase("Round Diagonal Corner Rectangle")),
    ]),
    (phrase("Basic Shapes"), &[
        ("ellipse", phrase("Oval")),
        ("triangle", phrase("Isosceles Triangle")),
        ("rtTriangle", phrase("Right Triangle")),
        ("parallelogram", phrase("Parallelogram")),
        ("trapezoid", phrase("Trapezoid")),
        ("diamond", phrase("Diamond")),
        ("pentagon", phrase("Regular Pentagon")),
        ("hexagon", phrase("Hexagon")),
        ("heptagon", phrase("Heptagon")),
        ("octagon", phrase("Octagon")),
        ("decagon", phrase("Decagon")),
        ("dodecagon", phrase("Dodecagon")),
        ("pie", phrase("Pie|shape")),
        ("chord", phrase("Chord|shape")),
        ("teardrop", phrase("Teardrop|shape")),
        ("frame", phrase("Frame|shape")),
        ("halfFrame", phrase("Half Frame")),
        ("corner", phrase("L-Shape")),
        ("diagStripe", phrase("Diagonal Stripe")),
        ("plus", phrase("Cross|shape")),
        ("plaque", phrase("Plaque|shape")),
        ("can", phrase("Can|shape")),
        ("cube", phrase("Cube|shape")),
        ("bevel", phrase("Bevel|shape")),
        ("donut", phrase("Donut|shape")),
        ("blockArc", phrase("Block Arc")),
        ("foldedCorner", phrase("Folded Corner")),
        ("smileyFace", phrase("Smiley Face")),
        ("heart", phrase("Heart")),
        ("lightningBolt", phrase("Lightning Bolt")),
        ("sun", phrase("Sun|shape")),
        ("moon", phrase("Moon|shape")),
        ("cloud", phrase("Cloud|shape")),
        ("arc", phrase("Arc")),
        ("bracketPair", phrase("Double Bracket")),
        ("bracePair", phrase("Double Brace")),
        ("leftBracket", phrase("Left Bracket")),
        ("rightBracket", phrase("Right Bracket")),
        ("leftBrace", phrase("Left Brace")),
        ("rightBrace", phrase("Right Brace")),
    ]),
    (phrase("Block Arrows"), &[
        ("rightArrow", phrase("Right Arrow")),
        ("leftArrow", phrase("Left Arrow")),
        ("upArrow", phrase("Up Arrow")),
        ("downArrow", phrase("Down Arrow")),
        ("leftRightArrow", phrase("Left-Right Arrow")),
        ("upDownArrow", phrase("Up-Down Arrow")),
        ("quadArrow", phrase("Quad Arrow")),
        ("leftRightUpArrow", phrase("Left-Right-Up Arrow")),
        ("bentArrow", phrase("Bent Arrow")),
        ("uturnArrow", phrase("U-Turn Arrow")),
        ("curvedRightArrow", phrase("Curved Right Arrow")),
        ("curvedLeftArrow", phrase("Curved Left Arrow")),
        ("curvedUpArrow", phrase("Curved Up Arrow")),
        ("curvedDownArrow", phrase("Curved Down Arrow")),
        ("leftUpArrow", phrase("Left-Up Arrow")),
        ("bentUpArrow", phrase("Bent-Up Arrow")),
        ("stripedRightArrow", phrase("Striped Right Arrow")),
        ("notchedRightArrow", phrase("Notched Right Arrow")),
        ("homePlate", phrase("Pentagon|shape")),
        ("chevron", phrase("Chevron|shape")),
        ("circularArrow", phrase("Circular Arrow")),
        ("rightArrowCallout", phrase("Right Arrow Callout")),
        ("downArrowCallout", phrase("Down Arrow Callout")),
        ("leftArrowCallout", phrase("Left Arrow Callout")),
        ("upArrowCallout", phrase("Up Arrow Callout")),
        ("leftRightArrowCallout", phrase("Left-Right Arrow Callout")),
        ("upDownArrowCallout", phrase("Up-Down Arrow Callout")),
        ("quadArrowCallout", phrase("Quad Arrow Callout")),
    ]),
    (phrase("Equation Shapes"), &[
        ("mathPlus", phrase("Plus Sign")),
        ("mathMinus", phrase("Minus Sign")),
        ("mathMultiply", phrase("Multiplication Sign")),
        ("mathDivide", phrase("Division Sign")),
        ("mathEqual", phrase("Equal Sign")),
        ("mathNotEqual", phrase("Not Equal")),
    ]),
    (phrase("Flowchart|shapes"), &[
        ("flowChartProcess", phrase("Flowchart: Process")),
        ("flowChartAlternateProcess", phrase("Flowchart: Alternate Process")),
        ("flowChartDecision", phrase("Flowchart: Decision")),
        ("flowChartInputOutput", phrase("Flowchart: Data")),
        ("flowChartPredefinedProcess", phrase("Flowchart: Predefined Process")),
        ("flowChartInternalStorage", phrase("Flowchart: Internal Storage")),
        ("flowChartDocument", phrase("Flowchart: Document")),
        ("flowChartMultidocument", phrase("Flowchart: Multidocument")),
        ("flowChartTerminator", phrase("Flowchart: Terminator")),
        ("flowChartPreparation", phrase("Flowchart: Preparation")),
        ("flowChartManualInput", phrase("Flowchart: Manual Input")),
        ("flowChartManualOperation", phrase("Flowchart: Manual Operation")),
        ("flowChartConnector", phrase("Flowchart: Connector")),
        ("flowChartOffpageConnector", phrase("Flowchart: Off-page Connector")),
        ("flowChartPunchedCard", phrase("Flowchart: Card")),
        ("flowChartPunchedTape", phrase("Flowchart: Punched Tape")),
        ("flowChartSummingJunction", phrase("Flowchart: Summing Junction")),
        ("flowChartOr", phrase("Flowchart: Or")),
        ("flowChartCollate", phrase("Flowchart: Collate")),
        ("flowChartSort", phrase("Flowchart: Sort")),
        ("flowChartExtract", phrase("Flowchart: Extract")),
        ("flowChartMerge", phrase("Flowchart: Merge")),
        ("flowChartOnlineStorage", phrase("Flowchart: Stored Data")),
        ("flowChartDelay", phrase("Flowchart: Delay")),
        ("flowChartMagneticTape", phrase("Flowchart: Sequential Access Storage")),
        ("flowChartMagneticDisk", phrase("Flowchart: Magnetic Disk")),
        ("flowChartMagneticDrum", phrase("Flowchart: Direct Access Storage")),
        ("flowChartDisplay", phrase("Flowchart: Display")),
    ]),
    (phrase("Stars and Banners"), &[
        ("irregularSeal1", phrase("Explosion 1")),
        ("irregularSeal2", phrase("Explosion 2")),
        ("star4", phrase("4-Point Star")),
        ("star5", phrase("5-Point Star")),
        ("star6", phrase("6-Point Star")),
        ("star7", phrase("7-Point Star")),
        ("star8", phrase("8-Point Star")),
        ("star10", phrase("10-Point Star")),
        ("star12", phrase("12-Point Star")),
        ("star16", phrase("16-Point Star")),
        ("star24", phrase("24-Point Star")),
        ("star32", phrase("32-Point Star")),
        ("ribbon2", phrase("Up Ribbon")),
        ("ribbon", phrase("Down Ribbon")),
        ("ellipseRibbon2", phrase("Curved Up Ribbon")),
        ("ellipseRibbon", phrase("Curved Down Ribbon")),
        ("verticalScroll", phrase("Vertical Scroll")),
        ("horizontalScroll", phrase("Horizontal Scroll")),
        ("wave", phrase("Wave|shape")),
        ("doubleWave", phrase("Double Wave")),
    ]),
    (phrase("Callouts"), &[
        ("wedgeRectCallout", phrase("Rectangular Callout")),
        ("wedgeRoundRectCallout", phrase("Rounded Rectangular Callout")),
        ("wedgeEllipseCallout", phrase("Oval Callout")),
        ("cloudCallout", phrase("Cloud Callout")),
        ("borderCallout1", phrase("Line Callout 1")),
        ("borderCallout2", phrase("Line Callout 2")),
        ("borderCallout3", phrase("Line Callout 3")),
        ("accentCallout1", phrase("Line Callout 1 (Accent Bar)")),
        ("accentCallout2", phrase("Line Callout 2 (Accent Bar)")),
        ("accentCallout3", phrase("Line Callout 3 (Accent Bar)")),
        ("callout1", phrase("Line Callout 1 (No Border)")),
        ("callout2", phrase("Line Callout 2 (No Border)")),
        ("callout3", phrase("Line Callout 3 (No Border)")),
        ("accentBorderCallout1", phrase("Line Callout 1 (Border and Accent Bar)")),
        ("accentBorderCallout2", phrase("Line Callout 2 (Border and Accent Bar)")),
    ]),
];

/// How large one is put in: as Word draws it for a press with no drag, those as wide as tall so.
pub fn size_of(name: &str) -> (f32, f32) {
    let of = wordcraft_layout::preset::info(name).map(|i| i.category);
    match (name, of) {
        ("straightConnector1", _) => (108., 0.),
        ("bentConnector3" | "curvedConnector3", _) => (72., 72.),
        ("leftBrace" | "rightBrace" | "leftBracket" | "rightBracket", _) => (12., 72.),
        ("upArrow" | "downArrow" | "upDownArrow" | "curvedLeftArrow" | "curvedRightArrow", _) => (48., 90.),
        ("rightArrow" | "leftArrow" | "leftRightArrow" | "curvedUpArrow" | "curvedDownArrow" | "stripedRightArrow" | "notchedRightArrow" | "homePlate", _) => (90., 48.),
        ("ellipse" | "triangle" | "rtTriangle" | "diamond" | "pentagon" | "octagon" | "heptagon" | "decagon" | "dodecagon" | "pie" | "chord" | "teardrop" | "donut" | "blockArc" | "smileyFace" | "heart" | "sun" | "moon" | "noSmoking" | "cube" | "can" | "plus" | "lightningBolt" | "arc" | "flowChartConnector" | "flowChartSummingJunction" | "flowChartOr", _) => (72., 72.),
        (_, Some(Category::EquationShapes | Category::BlockArrows)) => (72., 72.),
        (n, Some(Category::StarsAndBanners)) if n.starts_with("star") || n.starts_with("irregular") => (72., 72.),
        _ => (108., 72.),
    }
}

/// The gallery, a heading over each group. `lines` are left out where a shape is changed for another.
pub fn gallery(chosen: Option<SharedString>, lines: bool, window: &Window) -> Card {
    let groups = ALL
        .iter()
        .filter(|(of, _)| lines || *of != phrase("Lines|shapes"))
        .map(|(of, all)| (SharedString::from(t(of)), all.iter().map(|(name, words)| Cell { key: (*name).into(), words: t(words).into(), face: Face::Draw(face(name)) }).collect()))
        .collect();
    Card::Groups(Groups { groups, across: crate::office_ui::side_by_side(12, 30., window), size: (30., 28.), chosen })
}

/// One drawn in a cell, in the window's ink.
fn face(name: &'static str) -> crate::office_ui::Draw {
    use wordcraft_layout::kurbo::{PathEl, Point as At};
    Rc::new(move |b, ink, window| {
        let (room_w, room_h) = (f64::from(b.size.width) - 3., f64::from(b.size.height) - 3.);
        let (w, h) = size_of(name);
        let (w, h) = if name == "line" { (72., 72.) } else { (f64::from(w), f64::from(h).max(1.)) };
        // As it stands in a page, whole in the cell; what points out of it (a callout's tail) too.
        let Some(g) = preset_geometry(&Preset::new(name), w as f32, h as f32) else { return };
        let flat: Vec<Vec<At>> = g.paths.iter().flat_map(|p| {
            let mut lines: Vec<Vec<At>> = Vec::new();
            wordcraft_layout::preset_flatten(&p.path, &mut |e| match e {
                PathEl::MoveTo(p) => lines.push(vec![p]),
                PathEl::LineTo(p) => { if let Some(l) = lines.last_mut() { l.push(p) } }
                PathEl::ClosePath => { if let Some(l) = lines.last_mut() { if let Some(first) = l.first().copied() { l.push(first) } } }
                _ => {}
            });
            lines
        }).filter(|l| l.len() > 1).collect();
        let mut flat = flat;
        if name == "straightConnector1" {
            // The one whose head is no part of its outline.
            flat = vec![vec![At::new(0., 0.), At::new(60., 60.)], vec![At::new(38., 60.), At::new(60., 60.), At::new(60., 38.)]];
        }
        let all = || flat.iter().flatten();
        let (x0, x1) = all().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        let (y0, y1) = all().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        let k = (room_w / (x1 - x0).max(1.)).min(room_h / (y1 - y0).max(1.));
        let (dx, dy) = ((f64::from(b.size.width) - (x1 - x0) * k) / 2. - x0 * k, (f64::from(b.size.height) - (y1 - y0) * k) / 2. - y0 * k);
        for line in &flat {
            let mut path = gpui::PathBuilder::stroke(px(1.1));
            let at = |p: &At| b.origin + point(px((p.x * k + dx) as f32), px((p.y * k + dy) as f32));
            path.move_to(at(&line[0]));
            line[1..].iter().for_each(|p| path.line_to(at(p)));
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        }
    })
}
