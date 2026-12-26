//! A chart changed in the part its file has for it. The engine writes a
//! chart whole, from the little it knows of one, and the sizes of its
//! letters, its numbers' formats and the workbook its numbers are in would
//! be gone. What was done to the chart is put into its own XML here
//! (`patched`), and its workbook is given the same numbers (`book`), or
//! PowerPoint would put the old ones back as its data is edited there.

use deckcraft_model::chart::ChartType;
use deckcraft_model::Chart;
use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_model::Workbook;

use super::xml::{self, local, Doc, El, Node};

const NS: [(&str, &str); 2] = [("xmlns:c", "http://schemas.openxmlformats.org/drawingml/2006/chart"), ("xmlns:a", "http://schemas.openxmlformats.org/drawingml/2006/main")];

/// The chart without the XML it was read from.
fn bare(c: &Chart) -> Chart {
    Chart { raw: None, ..c.clone() }
}

/// Whether two are one chart, whatever XML each was read from.
pub fn alike(a: &Chart, b: &Chart) -> bool {
    bare(a) == bare(b)
}

/// The part `own` of the chart `was`, with what makes it `now` done to it.
/// None where the part is not one that can be changed so.
pub fn patched(own: &str, was: &Chart, now: &Chart) -> Option<String> {
    if alike(was, now) {
        return Some(own.to_string());
    }
    let mut doc = xml::parse(own.as_bytes())?;
    // What is put in is written with these prefixes.
    if doc.root.name != "c:chartSpace" {
        return None;
    }
    for (name, uri) in NS {
        match doc.root.attr(name) {
            Some(u) if u == uri => {}
            None => doc.root.set(name, uri),
            _ => return None,
        }
    }
    let made = xml::parse(&deckcraft_pptx::write_chart(&bare(now)))?.root;
    if was.categories != now.categories || !same_numbers(was, now) {
        numbers(&mut doc.root, was, now, &made)?;
    }
    if was.kind != now.kind {
        kind(&mut doc.root, now, &made)?;
    }
    looks(&mut doc.root, was, now, &made)?;
    let text = doc.text();
    let back = deckcraft_pptx::read_chart(text.as_bytes())?;
    let same = back.kind == now.kind && back.title == now.title && back.legend == now.legend && (back.gridlines == now.gridlines || !plot(&doc.root)?.els().any(|e| e.is("valAx"))) && back.data_labels == now.data_labels && (back.axis_titles == now.axis_titles || !plot(&doc.root)?.els().any(|e| e.is("valAx"))) && (back.categories == now.categories || pointed(now.kind)) && same_numbers(&back, now);
    same.then_some(text)
}

/// The chart whole as the engine writes it, still tied to the workbook its
/// part has: what is left where the part could not be changed.
pub fn anew(own: &str, now: &Chart) -> Option<String> {
    let mut doc = xml::parse(&deckcraft_pptx::write_chart(&bare(now)))?;
    if let Some(book) = xml::parse(own.as_bytes()).and_then(|d| d.root.child("externalData").cloned()) {
        doc.root.children.push(Node::El(book));
    }
    Some(doc.text())
}

fn pointed(kind: ChartType) -> bool {
    matches!(kind, ChartType::Scatter | ChartType::Bubble)
}

fn same_numbers(a: &Chart, b: &Chart) -> bool {
    a.series.len() == b.series.len() && a.series.iter().zip(&b.series).all(|(x, y)| x.name == y.name && x.values == y.values)
}

// -- the numbers ----------------------------------------------------------------

fn is_group(e: &El) -> bool {
    local(&e.name).ends_with("Chart")
}

fn plot(root: &El) -> Option<&El> {
    root.child("chart")?.child("plotArea")
}

fn plot_mut(root: &mut El) -> Option<&mut El> {
    root.child_mut("chart")?.child_mut("plotArea")
}

/// Every series, in the order the engine reads them.
fn all_series(root: &El) -> Vec<&El> {
    plot(root).map(|p| p.els().filter(|e| is_group(e)).flat_map(|g| g.els().filter(|e| e.is("ser"))).collect()).unwrap_or_default()
}

fn each_series(root: &mut El, f: &mut dyn FnMut(usize, &mut El)) {
    let Some(plot) = plot_mut(root) else { return };
    for (n, s) in plot.els_mut().filter(|e| is_group(e)).flat_map(|g| g.els_mut()).filter(|e| e.is("ser")).enumerate() {
        f(n, s);
    }
}

fn numbers(root: &mut El, was: &Chart, now: &Chart, made: &El) -> Option<()> {
    let have = all_series(root).len();
    if have != was.series.len() || now.series.is_empty() {
        return None;
    }
    let long = |c: &Chart| c.series.iter().map(|s| s.values.len()).chain([c.categories.len()]).max().unwrap_or(0);
    let shape = |c: &Chart| (c.series.len(), long(c));
    let fresh: Vec<El> = all_series(made).into_iter().cloned().collect();

    // Those past the last are taken out, and new ones stand after it.
    if have > now.series.len() {
        let mut n = 0;
        for g in plot_mut(root)?.els_mut().filter(|e| is_group(e)) {
            g.children.retain(|c| match c {
                Node::El(e) if e.is("ser") => {
                    n += 1;
                    n <= now.series.len()
                }
                _ => true,
            });
        }
        // A way of drawing with nothing left to draw.
        plot_mut(root)?.children.retain(|c| !matches!(c, Node::El(e) if is_group(e) && e.child("ser").is_none()));
    }
    if now.series.len() > have {
        let most = |tag: &str| all_series(root).iter().filter_map(|s| s.child(tag)?.attr("val")?.parse::<u32>().ok()).max().unwrap_or(0);
        let (mut idx, mut order) = (most("idx"), most("order"));
        let group = plot_mut(root)?.els_mut().filter(|e| is_group(e) && e.child("ser").is_some()).last()?;
        let mut at = group.children.iter().rposition(|c| matches!(c, Node::El(e) if e.is("ser")))? + 1;
        for s in fresh.get(have..)? {
            let mut s = s.clone();
            (idx, order) = (idx + 1, order + 1);
            s.child_mut("idx")?.set("val", idx.to_string());
            s.child_mut("order")?.set("val", order.to_string());
            group.children.insert(at, Node::El(s));
            at += 1;
        }
    }

    let mut fits = true;
    each_series(root, &mut |n, s| {
        let (Some(to), Some(new)) = (now.series.get(n), fresh.get(n)) else { return fits = false };
        let from = was.series.get(n);
        if from.is_none_or(|f| f.name != to.name) {
            put(s, new, &["tx"], &[Some(to.name.clone())]);
        }
        if from.is_none_or(|f| f.values != to.values) {
            let list: Vec<Option<String>> = to.values.iter().map(|v| v.map(|v| v.to_string())).collect();
            fits &= put(s, new, &["val", "yVal"], &list);
        }
        if was.categories != now.categories && s.child("xVal").is_none() {
            let list: Vec<Option<String>> = now.categories.iter().map(|c| Some(c.clone())).collect();
            fits &= put(s, new, &["cat"], &list);
        }
    });
    if !fits {
        return None;
    }
    if shape(was) != shape(now) {
        places(root, long(now));
    }
    Some(())
}

/// A list of names or numbers put in a series' own place for it. A list of
/// numbers that is given a word becomes one of words. Whether it could be.
fn put(s: &mut El, new: &El, tags: &[&str], list: &[Option<String>]) -> bool {
    let Some(fresh) = tags.iter().find_map(|t| new.child(t)) else { return false };
    let tag = local(&fresh.name).to_string();
    let Some(own) = s.child_mut(&tag) else {
        // As it stands among the engine's own: a name after the order, the rest before what ends a series.
        let after: &[&str] = if tag == "tx" { &["idx", "order"] } else { &["idx", "order", "tx", "spPr", "invertIfNegative", "pictureOptions", "marker", "explosion", "dPt", "dLbls", "trendline", "errBars", "cat"] };
        let at = s.children.iter().rposition(|c| matches!(c, Node::El(e) if after.contains(&local(&e.name)))).map_or(0, |i| i + 1);
        s.children.insert(at, Node::El(fresh.clone()));
        return true;
    };
    let whole = || list.iter().flatten().all(|v| v.trim().parse::<f64>().is_ok());
    let kept = ["strRef", "numRef", "strLit", "numLit"].iter().find(|n| own.child(n).is_some());
    let cache = match kept {
        Some(n @ (&"numRef" | &"numLit")) if whole() => own.child_mut(n).and_then(|r| if r.is("numRef") { r.child_mut("numCache") } else { Some(r) }),
        Some(n @ (&"strRef" | &"strLit")) => own.child_mut(n).and_then(|r| if r.is("strRef") { r.child_mut("strCache") } else { Some(r) }),
        _ => None,
    };
    let Some(cache) = cache else {
        // Said another way: the engine's, at the place this one names.
        let place = own.find("f").cloned();
        *own = fresh.clone();
        if let (Some(place), Some(f)) = (place, own.els_mut().next().and_then(|r| r.child_mut("f"))) {
            *f = place;
        }
        return true;
    };
    let same: Vec<bool> = list.iter().enumerate().map(|(i, v)| cache.els().find(|e| e.is("pt") && e.attr("idx") == Some(i.to_string().as_str())).and_then(|p| Some(text(p.child("v")?))) == *v).collect();
    let was: Vec<El> = cache.els().filter(|e| e.is("pt")).cloned().collect();
    cache.children.retain(|c| !matches!(c, Node::El(e) if e.is("pt") || e.is("ptCount")));
    let mut at = cache.children.iter().position(|c| matches!(c, Node::El(e) if e.is("formatCode"))).map_or(0, |i| i + 1);
    cache.children.insert(at, Node::El(El::new("c:ptCount").with("val", list.len().to_string())));
    for (i, v) in list.iter().enumerate() {
        let Some(v) = v else { continue };
        at += 1;
        let idx = i.to_string();
        let old = was.iter().find(|p| same[i] && p.attr("idx") == Some(idx.as_str())).cloned();
        cache.children.insert(at, Node::El(old.unwrap_or_else(|| El { children: vec![Node::El(said("c:v", v))], ..El::new("c:pt").with("idx", idx) })));
    }
    true
}

fn said(name: &str, words: &str) -> El {
    El { children: vec![Node::Raw(xml::escape(words))], ..El::new(name) }
}

/// The words in an element, as a person reads them.
fn text(e: &El) -> String {
    let mut out = String::new();
    for c in &e.children {
        match c {
            Node::Raw(t) if t.starts_with("<![CDATA[") => out.push_str(t.trim_start_matches("<![CDATA[").trim_end_matches("]]>")),
            Node::Raw(t) if !t.starts_with('<') => out.push_str(&xml::unescape(t)),
            Node::Raw(_) => {}
            Node::El(e) => out.push_str(&text(e)),
        }
    }
    out
}

/// Every place in the workbook named anew, as a chart's sheet is laid out:
/// the names down the first column, and a series a column.
fn places(root: &mut El, long: usize) {
    let sheet = root.find("f").map(text).and_then(|f| f.rsplit_once('!').map(|(s, _)| s.to_string())).unwrap_or_else(|| "Sheet1".into());
    let last = long + 1;
    each_series(root, &mut |n, s| {
        let sized = s.child("bubbleSize").is_some();
        let col = |k: usize| gridcraft_core::col_to_letters((if sized { n * 2 + 1 + k } else { n + 1 }) as u32);
        for (tag, place) in [("tx", format!("${}$1", col(0))), ("cat", format!("$A$2:$A${last}")), ("xVal", format!("$A$2:$A${last}")), ("val", format!("${0}$2:${0}${last}", col(0))), ("yVal", format!("${0}$2:${0}${last}", col(0))), ("bubbleSize", format!("${0}$2:${0}${last}", col(1)))] {
            if let Some(f) = s.child_mut(tag).and_then(|t| t.els_mut().find_map(|r| r.child_mut("f"))) {
                f.children = vec![Node::Raw(xml::escape(&format!("{sheet}!{place}")))];
            }
        }
    });
}

// -- the kind and the looks -------------------------------------------------------

/// Another kind of chart: the engine's way of drawing it, at the places in
/// the workbook the old one named, on the axes there are where it can stand
/// on them.
fn kind(root: &mut El, now: &Chart, made: &El) -> Option<()> {
    let refs: Vec<Vec<El>> = all_series(root).iter().map(|s| [["tx", "tx"], ["cat", "xVal"], ["val", "yVal"]].iter().map(|tags| tags.iter().find_map(|t| s.child(t)?.find("f").cloned()).unwrap_or_default()).collect()).collect();
    let words = root.child("txPr").is_some();
    let mut new = plot(made)?.clone();
    let of = |p: &El, what: &dyn Fn(&El) -> bool| p.els().filter(|e| what(e)).cloned().collect::<Vec<El>>();
    let ax = |e: &El| local(&e.name).ends_with("Ax");
    let own = plot_mut(root)?;
    let (groups, axes, new_axes) = (of(own, &is_group), of(own, &ax), of(&new, &ax));
    let names = |l: &[El]| l.iter().map(|e| local(&e.name).to_string()).collect::<Vec<_>>();
    if groups.len() == 1 && axes.len() == 2 && names(&axes) == names(&new_axes) && !pointed(now.kind) {
        let mut group = of(&new, &is_group).into_iter().next()?;
        let ids: Vec<String> = groups[0].els().filter(|e| e.is("axId")).filter_map(|e| e.attr("val").map(str::to_string)).collect();
        for (e, id) in group.els_mut().filter(|e| e.is("axId")).zip(ids) {
            e.set("val", id);
        }
        for e in own.els_mut() {
            if is_group(e) {
                *e = group.clone();
            } else if ax(e) {
                // A bar's names stand at its side, and a column's under it.
                if let (Some(to), Some(pos)) = (new_axes.iter().find(|n| n.is(local(&e.name))).and_then(|n| n.child("axPos")), e.child_mut("axPos")) {
                    *pos = to.clone();
                }
            }
        }
    } else {
        // Its letters are the chart's own, where the chart says its own.
        if words {
            for e in new.els_mut().filter(|e| local(&e.name).ends_with("Ax")) {
                e.children.retain(|c| !matches!(c, Node::El(e) if e.is("txPr")));
            }
        }
        *own = new;
    }
    each_series(root, &mut |n, s| {
        for (f, tags) in refs.get(n).into_iter().flatten().zip([["tx", "tx"], ["cat", "xVal"], ["val", "yVal"]]) {
            for t in tags {
                if let Some(own) = s.child_mut(t).filter(|_| !f.name.is_empty()).and_then(|t| t.els_mut().find_map(|r| r.child_mut("f"))) {
                    *own = f.clone();
                }
            }
        }
    });
    Some(())
}

/// The title, the legend, the lines behind it and the numbers over it.
fn looks(root: &mut El, was: &Chart, now: &Chart, made: &El) -> Option<()> {
    let fresh = made.child("chart")?;
    if was.title != now.title {
        let chart = root.child_mut("chart")?;
        let first = |chart: &El| chart.children.iter().position(|c| matches!(c, Node::El(e) if !e.is("title")));
        match (&now.title, chart.child_mut("title")) {
            (Some(words), Some(own)) if own.find("r").is_some() => retitle(own, words)?,
            (Some(_), Some(own)) => *own = fresh.child("title")?.clone(),
            (Some(_), None) => {
                let at = first(chart).unwrap_or(0);
                chart.children.insert(at, Node::El(fresh.child("title")?.clone()));
            }
            (None, _) => chart.children.retain(|c| !matches!(c, Node::El(e) if e.is("title"))),
        }
        let gone = if now.title.is_some() { "0" } else { "1" };
        match chart.child_mut("autoTitleDeleted") {
            Some(e) => e.set("val", gone),
            None => {
                let at = chart.children.iter().position(|c| matches!(c, Node::El(e) if e.is("title"))).map_or(first(chart).unwrap_or(0), |i| i + 1);
                chart.children.insert(at, Node::El(El::new("c:autoTitleDeleted").with("val", gone)));
            }
        }
    }
    if was.legend != now.legend {
        let chart = root.child_mut("chart")?;
        match (&now.legend, chart.child_mut("legend")) {
            (Some(at), Some(own)) => {
                match own.child_mut("legendPos") {
                    Some(p) => p.set("val", at.as_str()),
                    None => own.children.insert(0, Node::El(El::new("c:legendPos").with("val", at.as_str()))),
                }
                // A place it was dragged to is no longer its place.
                own.children.retain(|c| !matches!(c, Node::El(e) if e.is("layout")));
            }
            (Some(_), None) => {
                let at = chart.children.iter().position(|c| matches!(c, Node::El(e) if e.is("plotArea")))? + 1;
                chart.children.insert(at, Node::El(fresh.child("legend")?.clone()));
            }
            (None, _) => chart.children.retain(|c| !matches!(c, Node::El(e) if e.is("legend"))),
        }
    }
    for (n, (a, b)) in [(&was.axis_titles.0, &now.axis_titles.0), (&was.axis_titles.1, &now.axis_titles.1)].into_iter().enumerate() {
        if a == b {
            continue;
        }
        let new = axis_at(plot(made)?, n == 1).and_then(|i| plot(made)?.els().nth(i)?.child("title").cloned());
        let Some(at) = axis_at(plot(root)?, n == 1) else { continue };
        let axis = plot_mut(root)?.els_mut().nth(at)?;
        match (b, axis.child_mut("title")) {
            (Some(words), Some(own)) if own.find("r").is_some() => retitle(own, words)?,
            (Some(_), Some(own)) => *own = new?,
            (Some(_), None) => {
                let at = axis.children.iter().rposition(|c| matches!(c, Node::El(e) if ["axId", "scaling", "delete", "axPos", "majorGridlines", "minorGridlines"].iter().any(|t| e.is(t)))).map_or(0, |i| i + 1);
                axis.children.insert(at, Node::El(new?));
            }
            (None, _) => axis.children.retain(|c| !matches!(c, Node::El(e) if e.is("title"))),
        }
    }
    let fresh: Vec<El> = all_series(made).into_iter().cloned().collect();
    each_series(root, &mut |n, s| {
        let (Some(from), Some(to), Some(new)) = (was.series.get(n), now.series.get(n), fresh.get(n)) else { return };
        colored(s, new, from.fill != to.fill, from.line != to.line);
        if from.point_fills != to.point_fills {
            for dot in new.els().filter(|e| e.is("dPt")) {
                let idx = dot.child("idx").and_then(|i| i.attr("val")).map(String::from);
                let has = s.els().position(|e| e.is("dPt") && e.child("idx").and_then(|i| i.attr("val")).map(String::from) == idx);
                match has.and_then(|i| s.els_mut().nth(i)) {
                    Some(own) => colored(own, dot, true, false),
                    None => stand_after(s, &["idx", "order", "tx", "spPr", "invertIfNegative", "pictureOptions", "marker", "explosion", "dPt"], dot.clone()),
                }
            }
        }
    });
    let own = plot_mut(root)?;
    if own.els().any(|e| e.is("valAx")) && own.els().filter(|e| e.is("valAx")).any(|a| a.child("majorGridlines").is_some()) != now.gridlines {
        let upright = |a: &El| matches!(a.child("axPos").and_then(|p| p.attr("val")), Some("l" | "r"));
        if now.gridlines {
            let lines = plot(made)?.els().filter(|e| e.is("valAx")).find_map(|a| a.child("majorGridlines"))?.clone();
            let which = own.els().filter(|e| e.is("valAx")).position(upright).or(own.els().filter(|e| e.is("valAx")).count().checked_sub(1))?;
            let axis = own.els_mut().filter(|e| e.is("valAx")).nth(which)?;
            let at = axis.children.iter().position(|c| matches!(c, Node::El(e) if e.is("axPos"))).map_or(0, |i| i + 1);
            axis.children.insert(at, Node::El(lines));
        } else {
            for a in own.els_mut().filter(|e| e.is("valAx")) {
                a.children.retain(|c| !matches!(c, Node::El(e) if e.is("majorGridlines") || e.is("minorGridlines")));
            }
        }
    }
    let labeled = |g: &El| g.child("dLbls").and_then(|d| d.child("showVal")).and_then(|v| v.attr("val")).is_some_and(|v| v == "1" || v == "true");
    if own.els().filter(|e| is_group(e)).any(labeled) != now.data_labels {
        let labels = plot(made)?.els().filter(|e| is_group(e)).find_map(|g| g.child("dLbls")).cloned();
        for g in own.els_mut().filter(|e| is_group(e)) {
            g.children.retain(|c| !matches!(c, Node::El(e) if e.is("dLbls")));
            if now.data_labels {
                let at = g.children.iter().rposition(|c| matches!(c, Node::El(e) if e.is("ser")))? + 1;
                g.children.insert(at, Node::El(labels.clone()?));
            }
        }
    }
    each_series(root, &mut |n, s| {
        if was.series.get(n).is_some_and(|w| w.data_labels.is_some()) && now.series.get(n).is_some_and(|s| s.data_labels.is_none()) {
            s.children.retain(|c| !matches!(c, Node::El(e) if e.is("dLbls")));
        }
    });
    Some(())
}

/// Which of a plot's parts is the axis its numbers are along, or the other, as the engine tells them.
fn axis_at(plot: &El, numbers: bool) -> Option<usize> {
    let upright = |a: &El| matches!(a.child("axPos").and_then(|p| p.attr("val")), Some("l" | "r"));
    let all = || plot.els().enumerate();
    if numbers {
        all().find(|(_, e)| e.is("valAx") && upright(e)).or(all().filter(|(_, e)| e.is("valAx")).last())
    } else {
        all().find(|(_, e)| e.is("catAx") || e.is("dateAx")).or(all().find(|(_, e)| e.is("valAx") && !upright(e)))
    }
    .map(|a| a.0)
}

/// A part put in after the last of those that go before it.
fn stand_after(e: &mut El, before: &[&str], part: El) {
    let at = e.children.iter().rposition(|c| matches!(c, Node::El(e) if before.contains(&local(&e.name)))).map_or(0, |i| i + 1);
    e.children.insert(at, Node::El(part));
}

/// A series' or a part's color as the engine's has it: its fill, its line, and its dots with either. The rest of its look stays.
fn colored(own: &mut El, new: &El, fill: bool, line: bool) {
    const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
    let ink = |e: &El| e.els().find(|c| FILLS.contains(&local(&c.name))).cloned();
    fn put(e: &mut El, ink: El) {
        let has = e.els().position(|c| FILLS.contains(&local(&c.name)));
        match has.and_then(|i| e.els_mut().nth(i)) {
            Some(was) => *was = ink,
            None => stand_after(e, &["xfrm", "custGeom", "prstGeom"], ink),
        }
    }
    let Some(look) = new.child("spPr") else { return };
    if own.child("spPr").is_none() {
        stand_after(own, &["idx", "order", "tx", "invertIfNegative", "bubble3D", "explosion"], El::new("c:spPr"));
    }
    let Some(has) = own.child_mut("spPr") else { return };
    let mut dots = None;
    if let Some(ink) = ink(look).filter(|_| fill) {
        dots = Some(ink.clone());
        put(has, ink);
    }
    if let Some(edge) = look.child("ln").filter(|_| line) {
        dots = dots.or(ink(edge));
        match (has.child_mut("ln"), ink(edge)) {
            (Some(ln), Some(ink)) => put(ln, ink),
            _ => stand_after(has, &["xfrm", "custGeom", "prstGeom", "noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"], edge.clone()),
        }
    }
    if let (Some(ink), Some(dot)) = (dots, own.child_mut("marker").and_then(|m| m.child_mut("spPr"))) {
        put(dot, ink.clone());
        if let Some(ln) = dot.child_mut("ln") {
            put(ln, ink);
        }
    }
}

/// The words of a title changed, a line a paragraph, in the look its first
/// letters have.
fn retitle(own: &mut El, words: &str) -> Option<()> {
    let rich = own.child_mut("tx")?.child_mut("rich")?;
    let like = rich.els().find(|e| e.is("p") && e.child("r").is_some())?.clone();
    rich.children.retain(|c| !matches!(c, Node::El(e) if e.is("p")));
    for line in words.split('\n') {
        let mut p = like.clone();
        let mut run = p.child("r")?.clone();
        run.child_mut("t")?.children = vec![Node::Raw(xml::escape(line))];
        p.children.retain(|c| matches!(c, Node::El(e) if e.is("pPr") || e.is("endParaRPr")));
        let at = usize::from(p.child("pPr").is_some());
        p.children.insert(at, Node::El(run));
        rich.children.push(Node::El(p));
    }
    Some(())
}

// -- the workbook -----------------------------------------------------------------

/// A name or a number and the cell it stands in.
type Placed = (String, CellRef, Value);

/// What every place a chart names holds: its sheet, its cell and the value,
/// with none where the chart has a gap. None where a place is not one
/// stretch of one sheet.
fn placed(root: &El) -> Option<Vec<Placed>> {
    let mut out = Vec::new();
    for s in all_series(root) {
        for tag in ["tx", "cat", "xVal", "val", "yVal", "bubbleSize"] {
            let Some(refs) = s.child(tag).and_then(|t| t.els().find(|r| r.child("f").is_some())) else { continue };
            // Names of several levels are left as they are.
            if refs.is("multiLvlStrRef") {
                continue;
            }
            let (sheet, range) = spot(&text(refs.child("f")?))?;
            let cache = refs.child("strCache").or(refs.child("numCache"));
            let points: Vec<(usize, String)> = cache.map(|c| c.els().filter(|e| e.is("pt")).filter_map(|p| Some((p.attr("idx")?.parse().ok()?, text(p.child("v")?)))).collect()).unwrap_or_default();
            let words = refs.is("strRef");
            for (i, at) in range.iter().take(100_000).enumerate() {
                let value = points.iter().find(|(n, _)| *n == i).map(|(_, v)| match v.trim().parse::<f64>() {
                    Ok(n) if !words => Value::number(n),
                    _ => Value::Text(v.as_str().into()),
                });
                out.push((sheet.clone(), at, value.unwrap_or(Value::Empty)));
            }
        }
    }
    Some(out)
}

/// `'My Sheet'!$A$2:$A$5` as its sheet and its cells.
fn spot(f: &str) -> Option<(String, RangeRef)> {
    let (sheet, cells) = f.rsplit_once('!')?;
    let sheet = sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).map_or(sheet.to_string(), |s| s.replace("''", "'"));
    let range = RangeRef::parse(cells)?;
    // One row or one column: its points are counted along it.
    (!sheet.contains('[') && !range.is_full_rows() && !range.is_full_cols() && (range.start.row == range.end.row || range.start.col == range.end.col)).then_some((sheet, range))
}

/// A chart's workbook with the names and the numbers the chart has now:
/// `old` with those of its cells changed, or a new one. None where it could
/// not be, and then the chart is better with none than with one that would
/// put other numbers in it.
pub fn book(was: Option<&str>, now: &str, old: Option<&[u8]>) -> Option<Vec<u8>> {
    let cells = placed(&xml::parse(now.as_bytes())?.root)?;
    let gone = was.and_then(|w| xml::parse(w.as_bytes())).and_then(|d| placed(&d.root)).unwrap_or_default();
    let mut wb = match old {
        Some(bytes) => gridcraft_engine::io::open_bytes("a.xlsx", bytes).ok()?.0,
        None => {
            let mut wb = Workbook::new();
            wb.sheet_mut(0)?.name = cells.first()?.0.clone();
            wb
        }
    };
    let values = |list: &[Placed]| list.iter().map(|(s, at, _)| (s.clone(), *at)).collect::<std::collections::HashSet<_>>();
    let (here, before) = (values(&cells), values(&gone));
    let moved = here != before;
    for (sheet, at, value) in gone.iter().filter(|(s, at, _)| !here.contains(&(s.clone(), *at))).map(|(s, at, _)| (s, at, &Value::Empty)).chain(cells.iter().map(|(s, at, v)| (s, at, v))) {
        let ix = wb.sheet_index(sheet)?;
        let sheet = wb.sheet_mut(ix)?;
        // A formula there is still right while it says the same.
        if sheet.value(*at) != *value {
            sheet.set_value(*at, value.clone());
        }
    }
    // A table over them ends where they do now, and its columns are named
    // by its first row, or Excel takes the workbook for a broken one.
    for name in cells.iter().map(|(s, ..)| s.clone()).collect::<std::collections::BTreeSet<_>>() {
        let ix = wb.sheet_index(&name)?;
        let all = cells.iter().filter(|(s, ..)| *s == name).map(|(_, at, _)| RangeRef::cell(*at)).reduce(|a, b| a.union(&b))?;
        let sheet = wb.sheet_mut(ix)?;
        let mut tables = std::mem::take(&mut sheet.tables);
        tables.retain_mut(|t| {
            if !t.range.intersects(&all) {
                return true;
            }
            if moved {
                t.range.end = all.end;
                t.columns.resize_with((all.end.col.saturating_sub(t.range.start.col) + 1) as usize, || gridcraft_model::TableColumn { name: String::new(), totals: Default::default(), totals_label: None, formula: None });
            }
            if !t.header_row {
                return true;
            }
            for (i, c) in t.columns.iter_mut().enumerate() {
                let head = sheet.value(CellRef::new(t.range.start.row, t.range.start.col + i as u32));
                if let Value::Text(words) = head {
                    c.name = words.to_string();
                }
            }
            let names: std::collections::HashSet<String> = t.columns.iter().map(|c| c.name.to_lowercase()).collect();
            names.len() == t.columns.len() && !names.contains("")
        });
        sheet.tables = tables;
    }
    gridcraft_engine::io::save_bytes(&wb, "a.xlsx").ok()
}

/// The chart's part tied to a workbook by a relation of this id, or to none.
pub fn tied(part: &str, id: Option<&str>) -> Option<String> {
    let mut doc: Doc = xml::parse(part.as_bytes())?;
    doc.root.children.retain(|c| !matches!(c, Node::El(e) if e.is("externalData")));
    if let Some(id) = id {
        doc.root.set("xmlns:r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships");
        let at = doc.root.children.iter().position(|c| matches!(c, Node::El(e) if e.is("userShapes") || e.is("extLst"))).unwrap_or(doc.root.children.len());
        let auto = Node::El(El::new("c:autoUpdate").with("val", "0"));
        doc.root.children.insert(at, Node::El(El { children: vec![auto], ..El::new("c:externalData").with("r:id", id) }));
    }
    Some(doc.text())
}
