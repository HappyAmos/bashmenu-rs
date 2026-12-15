//! Pure-Rust unit & text-encoding conversion engine for [`super::CalculatorModal`].
//!
//! Supports:
//! - **Text Encoding:** UTF-8/ASCII text <-> Hex, Binary, Octal, Decimal bytes, Base64
//! - **Length:** `mm`, `cm`, `m`, `km`, `in`, `ft`, `yd`, `mi`
//! - **Weight:** `mg`, `g`, `kg`, `oz`, `lb`
//! - **Temperature:** `°C`, `°F`, `K`
//! - **Volume:** `mL`, `L`, `fl oz`, `cup`, `pt`, `qt`, `gal`
//! - **Data Storage:** `B`, `KB`, `MB`, `GB`, `TB`, `KiB`, `MiB`, `GiB`, `TiB`
//! - **Speed:** `m/s`, `km/h`, `mph`, `knots`

/// Converter category tabs inside `CalcMode::Convert`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvertCategory {
    /// Text <-> Hex / Bin / Oct / Dec / Base64.
    Text,
    /// Metric & Imperial length units.
    Length,
    /// Metric & Imperial mass/weight units.
    Weight,
    /// Celsius, Fahrenheit, Kelvin.
    Temperature,
    /// Metric & US customary volume units.
    Volume,
    /// Decimal (SI) and binary (IEC) byte storage units.
    Data,
    /// Speed / velocity units.
    Speed,
    /// Proportion / ratio solver (`A : B = C : D`, supports fractions like `1/4`).
    Ratio,
}

impl ConvertCategory {
    /// All categories in cycle order.
    pub const ALL: [Self; 8] = [
        Self::Text,
        Self::Length,
        Self::Weight,
        Self::Temperature,
        Self::Volume,
        Self::Data,
        Self::Speed,
        Self::Ratio,
    ];

    /// Short display label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Length => "Length",
            Self::Weight => "Weight",
            Self::Temperature => "Temp",
            Self::Volume => "Volume",
            Self::Data => "Data",
            Self::Speed => "Speed",
            Self::Ratio => "Ratio",
        }
    }

    /// Next category in cycle order.
    pub const fn next(self) -> Self {
        match self {
            Self::Text => Self::Length,
            Self::Length => Self::Weight,
            Self::Weight => Self::Temperature,
            Self::Temperature => Self::Volume,
            Self::Volume => Self::Data,
            Self::Data => Self::Speed,
            Self::Speed => Self::Ratio,
            Self::Ratio => Self::Text,
        }
    }

    /// Previous category in cycle order.
    pub const fn prev(self) -> Self {
        match self {
            Self::Text => Self::Ratio,
            Self::Length => Self::Text,
            Self::Weight => Self::Length,
            Self::Temperature => Self::Weight,
            Self::Volume => Self::Temperature,
            Self::Data => Self::Volume,
            Self::Speed => Self::Data,
            Self::Ratio => Self::Speed,
        }
    }

    /// Default `(from_idx, to_idx)` pair for this category.
    pub const fn default_unit_pair(self) -> (usize, usize) {
        match self {
            Self::Text | Self::Ratio => (0, 0),
            Self::Length => (7, 3),      // mi -> km
            Self::Weight => (4, 2),      // lb -> kg
            Self::Temperature => (1, 0), // °F -> °C
            Self::Volume => (6, 1),      // gal -> L
            Self::Data => (7, 3),        // GiB -> GB
            Self::Speed => (2, 1),       // mph -> km/h
        }
    }

    /// Returns the unit list for numeric categories (empty for `Text` and `Ratio`).
    pub const fn units(self) -> &'static [UnitDef] {
        match self {
            Self::Text | Self::Ratio => &[],
            Self::Length => LENGTH_UNITS,
            Self::Weight => WEIGHT_UNITS,
            Self::Temperature => TEMP_UNITS,
            Self::Volume => VOLUME_UNITS,
            Self::Data => DATA_UNITS,
            Self::Speed => SPEED_UNITS,
        }
    }
}

/// Direction / format mode for the `Text` converter category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncodingMode {
    /// Encode plain UTF-8 text into Hex, Binary, Octal, Decimal bytes, and Base64.
    TextToEnc,
    /// Decode space-separated or raw hex bytes back into UTF-8 text.
    HexToText,
    /// Decode space-separated or raw 8-bit binary bytes back into UTF-8 text.
    BinToText,
    /// Decode Base64 back into UTF-8 text.
    Base64ToText,
}

impl TextEncodingMode {
    /// All text encoding modes in order.
    pub const ALL: [Self; 4] = [
        Self::TextToEnc,
        Self::HexToText,
        Self::BinToText,
        Self::Base64ToText,
    ];

    /// Short button label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::TextToEnc => "TXT->ENC",
            Self::HexToText => "HEX->TXT",
            Self::BinToText => "BIN->TXT",
            Self::Base64ToText => "B64->TXT",
        }
    }

    /// Input prompt hint.
    pub const fn input_hint(self) -> &'static str {
        match self {
            Self::TextToEnc => "Text",
            Self::HexToText => "Hex",
            Self::BinToText => "Binary",
            Self::Base64ToText => "Base64",
        }
    }

    /// Cycles to the next text encoding mode.
    pub const fn next(self) -> Self {
        match self {
            Self::TextToEnc => Self::HexToText,
            Self::HexToText => Self::BinToText,
            Self::BinToText => Self::Base64ToText,
            Self::Base64ToText => Self::TextToEnc,
        }
    }

    /// Cycles to the previous text encoding mode.
    pub const fn prev(self) -> Self {
        match self {
            Self::TextToEnc => Self::Base64ToText,
            Self::HexToText => Self::TextToEnc,
            Self::BinToText => Self::HexToText,
            Self::Base64ToText => Self::BinToText,
        }
    }
}

/// One linear unit definition (base-unit multiplier; Temperature uses special formulas).
#[derive(Debug, Clone, Copy)]
pub struct UnitDef {
    /// Short symbol (e.g. `"km"`, `"mi"`, `"°C"`).
    pub symbol: &'static str,
    /// Human-readable unit name.
    pub name: &'static str,
    /// Factor to convert 1 of this unit into the category's base unit.
    pub to_base: f64,
}

const LENGTH_UNITS: &[UnitDef] = &[
    UnitDef {
        symbol: "mm",
        name: "Millimeter",
        to_base: 0.001,
    },
    UnitDef {
        symbol: "cm",
        name: "Centimeter",
        to_base: 0.01,
    },
    UnitDef {
        symbol: "m",
        name: "Meter",
        to_base: 1.0,
    },
    UnitDef {
        symbol: "km",
        name: "Kilometer",
        to_base: 1000.0,
    },
    UnitDef {
        symbol: "in",
        name: "Inch",
        to_base: 0.0254,
    },
    UnitDef {
        symbol: "ft",
        name: "Foot",
        to_base: 0.3048,
    },
    UnitDef {
        symbol: "yd",
        name: "Yard",
        to_base: 0.9144,
    },
    UnitDef {
        symbol: "mi",
        name: "Mile",
        to_base: 1609.344,
    },
];

const WEIGHT_UNITS: &[UnitDef] = &[
    UnitDef {
        symbol: "mg",
        name: "Milligram",
        to_base: 0.000_001,
    },
    UnitDef {
        symbol: "g",
        name: "Gram",
        to_base: 0.001,
    },
    UnitDef {
        symbol: "kg",
        name: "Kilogram",
        to_base: 1.0,
    },
    UnitDef {
        symbol: "oz",
        name: "Ounce",
        to_base: 0.028_349_523_125,
    },
    UnitDef {
        symbol: "lb",
        name: "Pound",
        to_base: 0.453_592_37,
    },
];

const TEMP_UNITS: &[UnitDef] = &[
    UnitDef {
        symbol: "C",
        name: "Celsius",
        to_base: 1.0,
    },
    UnitDef {
        symbol: "F",
        name: "Fahrenheit",
        to_base: 1.0,
    },
    UnitDef {
        symbol: "K",
        name: "Kelvin",
        to_base: 1.0,
    },
];

const VOLUME_UNITS: &[UnitDef] = &[
    UnitDef {
        symbol: "mL",
        name: "Milliliter",
        to_base: 0.001,
    },
    UnitDef {
        symbol: "L",
        name: "Liter",
        to_base: 1.0,
    },
    UnitDef {
        symbol: "fl oz",
        name: "US Fluid Ounce",
        to_base: 0.029_573_529_562_5,
    },
    UnitDef {
        symbol: "cup",
        name: "US Cup",
        to_base: 0.236_588_236_5,
    },
    UnitDef {
        symbol: "pt",
        name: "US Pint",
        to_base: 0.473_176_473,
    },
    UnitDef {
        symbol: "qt",
        name: "US Quart",
        to_base: 0.946_352_946,
    },
    UnitDef {
        symbol: "gal",
        name: "US Gallon",
        to_base: 3.785_411_784,
    },
];

const DATA_UNITS: &[UnitDef] = &[
    UnitDef {
        symbol: "B",
        name: "Byte",
        to_base: 1.0,
    },
    UnitDef {
        symbol: "KB",
        name: "Kilobyte (10^3)",
        to_base: 1e3,
    },
    UnitDef {
        symbol: "MB",
        name: "Megabyte (10^6)",
        to_base: 1e6,
    },
    UnitDef {
        symbol: "GB",
        name: "Gigabyte (10^9)",
        to_base: 1e9,
    },
    UnitDef {
        symbol: "TB",
        name: "Terabyte (10^12)",
        to_base: 1e12,
    },
    UnitDef {
        symbol: "KiB",
        name: "Kibibyte (2^10)",
        to_base: 1024.0,
    },
    UnitDef {
        symbol: "MiB",
        name: "Mebibyte (2^20)",
        to_base: 1_048_576.0,
    },
    UnitDef {
        symbol: "GiB",
        name: "Gibibyte (2^30)",
        to_base: 1_073_741_824.0,
    },
    UnitDef {
        symbol: "TiB",
        name: "Tebibyte (2^40)",
        to_base: 1_099_511_627_776.0,
    },
];

const SPEED_UNITS: &[UnitDef] = &[
    UnitDef {
        symbol: "m/s",
        name: "Meters/sec",
        to_base: 1.0,
    },
    UnitDef {
        symbol: "km/h",
        name: "Kilometers/hr",
        to_base: 1.0 / 3.6,
    },
    UnitDef {
        symbol: "mph",
        name: "Miles/hr",
        to_base: 0.447_04,
    },
    UnitDef {
        symbol: "kn",
        name: "Knots",
        to_base: 0.514_444_444_444_444_5,
    },
];

/// Converts `value` from `from_idx` to `to_idx` within `category`.
pub fn convert_unit(
    category: ConvertCategory,
    value: f64,
    from_idx: usize,
    to_idx: usize,
) -> Option<f64> {
    let units = category.units();
    if units.is_empty() || from_idx >= units.len() || to_idx >= units.len() {
        return None;
    }
    if category == ConvertCategory::Temperature {
        let celsius = match from_idx {
            0 => value,
            1 => (value - 32.0) * 5.0 / 9.0,
            2 => value - 273.15,
            _ => return None,
        };
        let out = match to_idx {
            0 => celsius,
            1 => celsius * 9.0 / 5.0 + 32.0,
            2 => celsius + 273.15,
            _ => return None,
        };
        return Some(out);
    }
    let base = value * units[from_idx].to_base;
    Some(base / units[to_idx].to_base)
}

/// Encoded representations of a UTF-8 text string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEncodedView {
    /// Space-separated uppercase hex bytes (e.g. `"48 65 6C 6C 6F"`).
    pub hex: String,
    /// Space-separated 8-bit binary bytes.
    pub bin: String,
    /// Space-separated 3-digit octal bytes.
    pub oct: String,
    /// Space-separated decimal byte values.
    pub dec: String,
    /// Standard RFC 4648 Base64 encoding.
    pub base64: String,
}

/// Encodes `input` into Hex, Binary, Octal, Decimal bytes, and Base64.
pub fn encode_text_all(input: &str) -> TextEncodedView {
    let bytes = input.as_bytes();
    let hex = bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ");
    let bin = bytes
        .iter()
        .map(|b| format!("{:08b}", b))
        .collect::<Vec<_>>()
        .join(" ");
    let oct = bytes
        .iter()
        .map(|b| format!("{:03o}", b))
        .collect::<Vec<_>>()
        .join(" ");
    let dec = bytes
        .iter()
        .map(|b| format!("{}", b))
        .collect::<Vec<_>>()
        .join(" ");
    let base64 = crate::clipboard::base64_encode(bytes);
    TextEncodedView {
        hex,
        bin,
        oct,
        dec,
        base64,
    }
}

/// Decodes Hex, Binary, or Base64 text back into a UTF-8 string.
pub fn decode_text(mode: TextEncodingMode, input: &str) -> Result<String, &'static str> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let bytes = match mode {
        TextEncodingMode::TextToEnc => return Ok(input.to_string()),
        TextEncodingMode::HexToText => {
            let cleaned: String = trimmed
                .split_whitespace()
                .map(|tok| {
                    tok.strip_prefix("0x")
                        .or_else(|| tok.strip_prefix("0X"))
                        .unwrap_or(tok)
                })
                .collect();
            if !cleaned.len().is_multiple_of(2) {
                return Err("Hex needs even digits");
            }
            let mut out = Vec::with_capacity(cleaned.len() / 2);
            for i in (0..cleaned.len()).step_by(2) {
                let byte =
                    u8::from_str_radix(&cleaned[i..i + 2], 16).map_err(|_| "Invalid hex byte")?;
                out.push(byte);
            }
            out
        }
        TextEncodingMode::BinToText => {
            let cleaned: String = trimmed
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .collect();
            if !cleaned.len().is_multiple_of(8) {
                return Err("Binary needs 8-bit groups");
            }
            let mut out = Vec::with_capacity(cleaned.len() / 8);
            for i in (0..cleaned.len()).step_by(8) {
                let byte =
                    u8::from_str_radix(&cleaned[i..i + 8], 2).map_err(|_| "Invalid binary byte")?;
                out.push(byte);
            }
            out
        }
        TextEncodingMode::Base64ToText => {
            crate::kitty_fb_console::base64_decode(trimmed.as_bytes())
                .map_err(|_| "Invalid Base64")?
        }
    };
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Result of solving a 4-term proportion `A : B = C : D`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RatioSolution {
    /// Index of the solved term (`0 = A`, `1 = B`, `2 = C`, `3 = D`).
    pub solved_idx: usize,
    /// Solved value.
    pub value: f64,
}

/// Solves `A : B = C : D` given any 3 populated values (with 1 `None` target).
pub fn solve_ratio(
    a: Option<f64>,
    b: Option<f64>,
    c: Option<f64>,
    d: Option<f64>,
) -> Result<RatioSolution, &'static str> {
    match (a, b, c, d) {
        (Some(a), Some(b), Some(c), None) => {
            if a == 0.0 {
                return Err("Divide by zero");
            }
            Ok(RatioSolution {
                solved_idx: 3,
                value: (b * c) / a,
            })
        }
        (Some(a), Some(b), None, Some(d)) => {
            if b == 0.0 {
                return Err("Divide by zero");
            }
            Ok(RatioSolution {
                solved_idx: 2,
                value: (a * d) / b,
            })
        }
        (Some(a), None, Some(c), Some(d)) => {
            if c == 0.0 {
                return Err("Divide by zero");
            }
            Ok(RatioSolution {
                solved_idx: 1,
                value: (a * d) / c,
            })
        }
        (None, Some(b), Some(c), Some(d)) => {
            if d == 0.0 {
                return Err("Divide by zero");
            }
            Ok(RatioSolution {
                solved_idx: 0,
                value: (b * c) / d,
            })
        }
        (Some(_), Some(_), Some(_), Some(_)) => Err("Leave 1 field blank"),
        _ => Err("Enter any 3 values"),
    }
}

/// Simplifies a positive ratio `a : b` to lowest integer terms when both values
/// can be represented cleanly with up to 4 decimal places (e.g. `1920 : 1080 -> (16, 9)`,
/// `0.25 : 1 -> (1, 4)`).
pub fn simplify_ratio(a: f64, b: f64) -> Option<(u64, u64)> {
    if !a.is_finite() || !b.is_finite() || a <= 0.0 || b <= 0.0 {
        return None;
    }
    let scale = 10_000.0;
    let ia = (a * scale).round() as u64;
    let ib = (b * scale).round() as u64;
    if ia == 0 || ib == 0 {
        return None;
    }
    let g = gcd_u64(ia, ib);
    Some((ia / g, ib / g))
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_encode_and_decode_roundtrip() {
        let enc = encode_text_all("Hi!");
        assert_eq!(enc.hex, "48 69 21");
        assert_eq!(enc.bin, "01001000 01101001 00100001");
        assert_eq!(enc.oct, "110 151 041");
        assert_eq!(enc.dec, "72 105 33");
        assert_eq!(enc.base64, "SGkh");

        assert_eq!(
            decode_text(TextEncodingMode::HexToText, "48 69 21"),
            Ok("Hi!".to_string())
        );
        assert_eq!(
            decode_text(TextEncodingMode::BinToText, "01001000 01101001 00100001"),
            Ok("Hi!".to_string())
        );
        assert_eq!(
            decode_text(TextEncodingMode::Base64ToText, "SGkh"),
            Ok("Hi!".to_string())
        );
    }

    #[test]
    fn test_unit_conversions() {
        // 1 mile = 1.609344 km
        let km = convert_unit(ConvertCategory::Length, 1.0, 7, 3).unwrap();
        assert!((km - 1.609344).abs() < 1e-9);

        // 0 C = 32 F; 100 C = 212 F; 273.15 K = 0 C
        assert!(
            (convert_unit(ConvertCategory::Temperature, 0.0, 0, 1).unwrap() - 32.0).abs() < 1e-9
        );
        assert!(
            (convert_unit(ConvertCategory::Temperature, 100.0, 0, 1).unwrap() - 212.0).abs() < 1e-9
        );
        assert!(
            convert_unit(ConvertCategory::Temperature, 273.15, 2, 0)
                .unwrap()
                .abs()
                < 1e-9
        );

        // 1 KiB = 1024 B; 1 GB = 1000 MB
        assert!((convert_unit(ConvertCategory::Data, 1.0, 5, 0).unwrap() - 1024.0).abs() < 1e-9);
        assert!((convert_unit(ConvertCategory::Data, 1.0, 3, 2).unwrap() - 1000.0).abs() < 1e-9);

        // 1 lb = 0.45359237 kg
        assert!(
            (convert_unit(ConvertCategory::Weight, 1.0, 4, 2).unwrap() - 0.45359237).abs() < 1e-9
        );

        // 1 gal = 3.785411784 L
        assert!(
            (convert_unit(ConvertCategory::Volume, 1.0, 6, 1).unwrap() - 3.785411784).abs() < 1e-9
        );

        // 60 mph = 96.56064 km/h
        assert!(
            (convert_unit(ConvertCategory::Speed, 60.0, 2, 1).unwrap() - 96.56064).abs() < 1e-6
        );
    }

    #[test]
    fn test_ratio_solver_and_simplify() {
        // 1/4 pint oil : 1 gal gas = ? pints oil : 2.5 gal gas -> 0.625
        let sol = solve_ratio(Some(0.25), Some(1.0), None, Some(2.5)).unwrap();
        assert_eq!(sol.solved_idx, 2);
        assert!((sol.value - 0.625).abs() < 1e-9);

        // 1920 : 1080 = 1280 : ? -> 720
        let sol2 = solve_ratio(Some(1920.0), Some(1080.0), Some(1280.0), None).unwrap();
        assert_eq!(sol2.solved_idx, 3);
        assert!((sol2.value - 720.0).abs() < 1e-9);

        assert_eq!(simplify_ratio(1920.0, 1080.0), Some((16, 9)));
        assert_eq!(simplify_ratio(0.25, 1.0), Some((1, 4)));
    }
}
