//! The font and colours of the file lists: ready-made schemes, the person's
//! own colours, and what follows from them so that everything stays readable.

use serde::{Deserialize, Serialize};

/// As it is kept in the settings. Colours are written "#rrggbb".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Empty for the colours of the system, the name of a scheme, or "own".
    pub scheme: String,
    /// Empty for the font of the system
    pub font: String,
    /// In points; 0 for the size of the system
    pub size: u32,
    /// Only with the scheme "own"
    pub colours: Colours,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colours {
    pub text: String,
    pub back: String,
    /// The background of every other row
    pub band: String,
    /// The names of selected files
    pub marked: String,
    /// The bar under the current file
    pub cursor: String,
}
pub const OWN: &str = "own";
pub const SIZES: std::ops::RangeInclusive<u32> = 8..=24;

pub struct Scheme {
    pub name: &'static str,
    /// In English
    pub title: &'static str,
    colours: [&'static str; 5],
}
pub const SCHEMES: &[Scheme] = &[
    Scheme { name: "night", title: "Dark blue and orange", colours: ["#ffa53a", "#0a1a3c", "#0f2148", "#fff27a", "#2a4a8c"] },
    Scheme { name: "terminal", title: "Black and green", colours: ["#6fdc7c", "#0b0f0c", "#121812", "#ffd75e", "#1f4a2a"] },
    Scheme { name: "grey", title: "Dark grey", colours: ["#e2e2e2", "#1f2023", "#26272b", "#ffb45c", "#3c4c69"] },
    Scheme { name: "paper", title: "Warm paper", colours: ["#43331f", "#fbf3e0", "#f5ead0", "#b3261e", "#e6d2a4"] },
    Scheme { name: "contrast", title: "High contrast", colours: ["#ffffff", "#000000", "#000000", "#ffff00", "#0040c0"] },
];
impl Scheme {
    pub fn colours(&self) -> Colours {
        let [text, back, band, marked, cursor] = self.colours.map(String::from);
        Colours { text, back, band, marked, cursor }
    }
}

/// Red, green and blue
pub type Rgb = [u8; 3];
/// "#0a1a3c", also without the sign and in capitals
pub fn parse(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    let n = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
pub fn write(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn light(c: Rgb) -> f64 {
    let [r, g, b] = c.map(|v| {
        let v = v as f64 / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
/// From 1, the same, to 21, black on white
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn mix(a: Rgb, b: Rgb, part: f64) -> Rgb {
    std::array::from_fn(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * part).round() as u8)
}
/// `c`, brought nearer to white or black until it can be read on `back`.
fn readable(c: Rgb, back: Rgb, enough: f64) -> Rgb {
    let end = if contrast([255; 3], back) > contrast([0; 3], back) { [255; 3] } else { [0; 3] };
    (0..=20).map(|i| mix(c, end, i as f64 / 20.0)).find(|c| contrast(*c, back) >= enough).unwrap_or(end)
}

/// Every colour that a list needs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "std::collections::BTreeMap<&'static str, String>")]
pub struct Shown {
    pub text: Rgb,
    pub back: Rgb,
    pub band: Rgb,
    pub marked: Rgb,
    pub cursor: Rgb,
    /// Names on the cursor's bar
    pub on_cursor: Rgb,
    pub marked_on_cursor: Rgb,
    /// The bar in the panel without the keyboard, and names on it
    pub idle: Rgb,
    pub on_idle: Rgb,
    pub marked_on_idle: Rgb,
    /// Hidden files
    pub faint: Rgb,
    /// Misleading names
    pub odd: Rgb,
    /// Encrypted entries
    pub locked: Rgb,
}
impl From<Shown> for std::collections::BTreeMap<&'static str, String> {
    fn from(s: Shown) -> Self {
        [
            ("text", s.text), ("back", s.back), ("band", s.band), ("marked", s.marked), ("cursor", s.cursor), ("on_cursor", s.on_cursor), ("marked_on_cursor", s.marked_on_cursor),
            ("idle", s.idle), ("on_idle", s.on_idle), ("marked_on_idle", s.marked_on_idle), ("faint", s.faint), ("odd", s.odd), ("locked", s.locked),
        ].map(|(n, c)| (n, write(c))).into()
    }
}
impl Look {
    /// The five colours that were chosen; `None` for those of the system.
    pub fn colours(&self) -> Option<Colours> {
        if self.scheme == OWN { Some(self.colours.clone()) } else { SCHEMES.iter().find(|s| s.name == self.scheme).map(Scheme::colours) }
    }
    /// `None`: the system's. Also when a colour of the person's own is not one.
    pub fn shown(&self) -> Option<Shown> {
        let c = self.colours()?;
        let (text, back) = (parse(&c.text)?, parse(&c.back)?);
        let band = parse(&c.band).unwrap_or(back);
        let marked = parse(&c.marked).unwrap_or(text);
        let cursor = parse(&c.cursor).unwrap_or(mix(back, text, 0.3));
        let idle = mix(back, cursor, 0.45);
        Some(Shown {
            text, back, band, marked, cursor,
            on_cursor: readable(text, cursor, 4.5), marked_on_cursor: readable(marked, cursor, 4.5),
            idle, on_idle: readable(text, idle, 4.5), marked_on_idle: readable(marked, idle, 4.5),
            faint: readable(mix(text, back, 0.4), back, 3.0), odd: readable([224, 32, 32], back, 4.5), locked: readable([0, 140, 80], back, 4.5),
        })
    }
    /// Text that is almost the colour of its background cannot be read.
    pub fn hard_to_read(&self) -> bool {
        self.shown().is_some_and(|s| contrast(s.text, s.back).min(contrast(s.text, s.band)) < 2.5)
    }
    pub fn points(&self) -> Option<u32> {
        (self.size > 0).then(|| self.size.clamp(*SIZES.start(), *SIZES.end()))
    }
    /// Whether every colour is one
    pub fn valid(&self) -> bool {
        self.colours().is_none_or(|c| [c.text, c.back, c.band, c.marked, c.cursor].iter().all(|c| parse(c).is_some()))
    }
    /// What a dialog shows at first: the scheme's colours, or black on white.
    pub fn offered(&self) -> Colours {
        self.colours().unwrap_or_else(|| Colours { text: "#000000".into(), back: "#ffffff".into(), band: "#f5f5f5".into(), marked: "#b02020".into(), cursor: "#cce4ff".into() })
    }
    /// What the answers of a dialog mean that began with this look. Whoever
    /// changes a colour wants their own, whatever the scheme says.
    pub fn answered(&self, scheme: &str, colours: Colours) -> Look {
        let tidy = |s: String| parse(&s).map_or(s, write);
        let colours = Colours { text: tidy(colours.text), back: tidy(colours.back), band: tidy(colours.band), marked: tidy(colours.marked), cursor: tidy(colours.cursor) };
        let own = scheme == OWN || colours != self.offered() && colours != Look { scheme: scheme.into(), ..Look::default() }.offered();
        Look { scheme: if own { OWN } else { scheme }.into(), colours: if own { colours } else { self.colours.clone() }, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(scheme: &str) -> Look {
        Look { scheme: scheme.into(), ..Look::default() }
    }
    #[test]
    fn colours_are_read_and_written() {
        assert_eq!(parse(" #0A1a3C "), Some([10, 26, 60]));
        assert_eq!(parse("ffffff").map(write).as_deref(), Some("#ffffff"));
        for bad in ["", "#", "#fff", "#12345g", "#1234567", "red", "+12345", "#éa1a3"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert!((contrast([0; 3], [255; 3]) - 21.0).abs() < 0.01);
    }
    #[test]
    fn every_scheme_can_be_read() {
        assert_eq!(look("").shown(), None);
        assert_eq!(look("gone").shown(), None);
        for s in SCHEMES {
            let l = look(s.name);
            let c = l.shown().unwrap();
            assert!(!l.hard_to_read(), "{}", s.name);
            for (a, b) in [(c.text, c.back), (c.text, c.band), (c.marked, c.back), (c.marked, c.band), (c.on_cursor, c.cursor), (c.marked_on_cursor, c.cursor), (c.on_idle, c.idle), (c.marked_on_idle, c.idle), (c.odd, c.back), (c.locked, c.back)] {
                assert!(contrast(a, b) >= 4.4, "{}: {} on {}", s.name, write(a), write(b));
            }
            assert!(contrast(c.cursor, c.back) > 1.2, "{}: the cursor cannot be seen", s.name);
        }
    }
    #[test]
    fn own_colours() {
        let start = look("night");
        let same = start.answered("night", start.offered());
        assert_eq!(same, start);
        assert_eq!(start.answered("paper", start.offered()).scheme, "paper");
        assert_eq!(start.answered("paper", look("paper").offered()).scheme, "paper");
        assert_eq!(start.answered("", look("").offered()).scheme, "");
        assert_eq!(start.answered("night", Colours { text: " FFA53A".into(), ..start.offered() }), start);
        // Taking a scheme as the beginning of one's own
        let own = start.answered(OWN, start.offered());
        assert_eq!(own.shown(), start.shown());
        let blue = Colours { back: "#000040".into(), ..start.offered() };
        let own = start.answered("night", blue);
        assert_eq!((own.scheme.as_str(), own.shown().unwrap().back), (OWN, [0, 0, 64]));
        // They are remembered while a scheme is used.
        let away = own.answered("paper", own.offered());
        assert_eq!((away.scheme.as_str(), away.colours.back.as_str()), ("paper", "#000040"));
        let grey = Look { colours: Colours { text: "#777777".into(), back: "#808080".into(), ..Colours::default() }, ..look(OWN) };
        assert!(grey.hard_to_read() && grey.shown().is_some());
        assert_eq!(look(OWN).shown(), None);
        assert_eq!(Look { size: 99, ..Look::default() }.points(), Some(24));
        assert_eq!(Look::default().points(), None);
    }
}
