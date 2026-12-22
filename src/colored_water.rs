//! Implementation for the colored water that goes into [KnownBottle](crate::bottle::KnownBottle)
use crossterm::style::Color;
use serde::{Deserialize, Serialize};

mod iteration;
pub use iteration::{
    ColoredWaterIter, PartialColoredWaterIter, RevColoredWaterIter, RevPartialColoredWaterIter
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// A group of consecutive [ColoredWaterUnit]s that are all the same color
pub struct ColoredWaterRun {
    pub color: ColoredWaterUnit,
    pub size: usize
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
/// One unit of colored water, with a specific color
pub enum ColoredWaterUnit {
    Red = 0,
    Maroon = 1,
    Lime = 2,
    Green = 3,
    Aqua = 4,
    Blue = 5,
    Yellow = 6,
    Orange = 7,
    Pink = 8,
    Purple = 9,
    Tan = 10,
    Brown = 11
}

impl ColoredWaterUnit {
    /// An array of colors in their specified order, laid out such that
    /// each color is at the position corresponding with its discriminant.
    ///
    /// This is used to simplify conversion between some numeric value and the corresponding color,
    /// and to simplify finding the 'next' and 'previous' colors
    const UNIT_MAP: [Self; 12] = [
        Self::Red,
        Self::Maroon,
        Self::Lime,
        Self::Green,
        Self::Aqua,
        Self::Blue,
        Self::Yellow,
        Self::Orange,
        Self::Pink,
        Self::Purple,
        Self::Tan,
        Self::Brown
    ];

    /// Return the 'next' variant, or [None] if there is no next variant
    pub const fn next(&self) -> Option<ColoredWaterUnit> {
        let new_idx = *self as usize + 1;
        if new_idx >= Self::UNIT_MAP.len() {
            None
        } else {
            Some(Self::UNIT_MAP[new_idx])
        }
    }

    /// Return the 'previous' variant, or [None] if there is no previous variant
    pub const fn prev(&self) -> Option<ColoredWaterUnit> {
        if let Some(new_idx) = (*self as usize).checked_sub(1) {
            Some(Self::UNIT_MAP[new_idx])
        } else {
            None
        }
    }

    /// Return the 'first' variant
    pub const fn first() -> ColoredWaterUnit {
        Self::Red
    }

    /// Return the 'last' variant
    pub const fn last() -> ColoredWaterUnit {
        Self::Brown
    }

    /// Return the number of variants
    pub const fn count() -> usize {
        Self::UNIT_MAP.len()
    }

    /// Return the variant corresponding to the given `index` or None if no such variant exists
    pub const fn try_from_index(index: usize) -> Option<ColoredWaterUnit> {
        if index < Self::UNIT_MAP.len() {
            Some(Self::UNIT_MAP[index])
        } else {
            None
        }
    }
}

impl From<ColoredWaterRun> for Vec<ColoredWaterUnit> {
    fn from(value: ColoredWaterRun) -> Self {
        let mut out = Vec::with_capacity(value.size);
        for _ in 0..value.size {
            out.push(value.color);
        }
        out
    }
}

impl From<&ColoredWaterUnit> for crossterm::style::Color {
    fn from(value: &ColoredWaterUnit) -> Self {
        match value {
            ColoredWaterUnit::Red => Color::Rgb {
                r: 0xFF,
                g: 0x00,
                b: 0x00
            },
            ColoredWaterUnit::Maroon => Color::Rgb {
                r: 0x80,
                g: 0x00,
                b: 0x00
            },
            ColoredWaterUnit::Lime => Color::Rgb {
                r: 0x00,
                g: 0xFF,
                b: 0x00
            },
            ColoredWaterUnit::Green => Color::Rgb {
                r: 0x00,
                g: 0x80,
                b: 0x00
            },
            ColoredWaterUnit::Aqua => Color::Rgb {
                r: 0x00,
                g: 0xFF,
                b: 0xFF
            },
            ColoredWaterUnit::Blue => Color::Rgb {
                r: 0x00,
                g: 0x00,
                b: 0xFF
            },
            ColoredWaterUnit::Yellow => Color::Rgb {
                r: 0xFF,
                g: 0xD7,
                b: 0x00
            },
            ColoredWaterUnit::Orange => Color::Rgb {
                r: 0xFE,
                g: 0x8A,
                b: 0x18
            },
            ColoredWaterUnit::Pink => Color::Rgb {
                r: 0xFF,
                g: 0x69,
                b: 0xB4
            },
            ColoredWaterUnit::Purple => Color::Rgb {
                r: 70,
                g: 20,
                b: 101
            },
            ColoredWaterUnit::Tan => Color::Rgb {
                r: 0xD2,
                g: 0xB4,
                b: 0x8C
            },
            ColoredWaterUnit::Brown => Color::Rgb {
                r: 0x8B,
                g: 0x45,
                b: 0x13
            }
        }
    }
}

impl From<ColoredWaterUnit> for crossterm::style::Color {
    fn from(value: ColoredWaterUnit) -> Self {
        (&value).into()
    }
}

/// Reasons converting from a `&[ColoredWaterUnit]` may fail
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColoredWaterRunError {
    /// The source is empty and it is therefore impossible to know what color to use
    Empty,

    /// The given source has multiple colors
    MismatchedColors
}

impl<const N: usize> TryFrom<[ColoredWaterUnit; N]> for ColoredWaterRun {
    type Error = ColoredWaterRunError;
    fn try_from(value: [ColoredWaterUnit; N]) -> Result<Self, Self::Error> {
        ColoredWaterRun::try_from(&value)
    }
}

impl<const N: usize> TryFrom<&[ColoredWaterUnit; N]> for ColoredWaterRun {
    type Error = ColoredWaterRunError;
    fn try_from(value: &[ColoredWaterUnit; N]) -> Result<Self, Self::Error> {
        ColoredWaterRun::try_from(value.as_ref())
    }
}

impl<const MAX_CAP: usize> TryFrom<&heapless::Vec<ColoredWaterUnit, MAX_CAP>> for ColoredWaterRun {
    type Error = ColoredWaterRunError;
    fn try_from(value: &heapless::Vec<ColoredWaterUnit, MAX_CAP>) -> Result<Self, Self::Error> {
        ColoredWaterRun::try_from(value as &[ColoredWaterUnit])
    }
}

impl TryFrom<&[ColoredWaterUnit]> for ColoredWaterRun {
    type Error = ColoredWaterRunError;
    fn try_from(value: &[ColoredWaterUnit]) -> Result<Self, Self::Error> {
        let mut encountered_color = None;
        for &color_unit in value {
            match encountered_color {
                None => {
                    encountered_color = Some(color_unit);
                }
                Some(encountered_color) if encountered_color != color_unit => {
                    return Err(ColoredWaterRunError::MismatchedColors);
                }
                _ => ()
            }
        }
        if let Some(color) = encountered_color {
            Ok(ColoredWaterRun {
                color,
                size: value.len()
            })
        } else {
            Err(ColoredWaterRunError::Empty)
        }
    }
}

/// A [ColoredWaterUnit] that may be unknown, used with [PartialBottle](crate::bottle::PartialBottle)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartialColoredWaterUnit {
    /// This unit has a known color (includes the specific color)
    Color(ColoredWaterUnit),
    /// This unit has a color, but which color specifically is not known
    UnknownColor
}

impl PartialColoredWaterUnit {
    /// Return the 'next' variant, or [None] if there is no next variant
    pub fn next(&self) -> Option<PartialColoredWaterUnit> {
        match self {
            Self::Color(c) => {
                if let Some(next_c) = c.next() {
                    Some(Self::Color(next_c))
                } else {
                    Some(Self::UnknownColor)
                }
            }
            Self::UnknownColor => None
        }
    }

    /// Return the 'previous' variant, or [None] if there is no previous variant
    pub fn prev(&self) -> Option<PartialColoredWaterUnit> {
        match self {
            Self::Color(color) => color.prev().map(Self::Color),
            Self::UnknownColor => Some(Self::Color(ColoredWaterUnit::last()))
        }
    }

    /// Return the 'first' variant
    pub fn first() -> PartialColoredWaterUnit {
        Self::Color(ColoredWaterUnit::first())
    }

    /// Return the 'last' variant
    pub fn last() -> PartialColoredWaterUnit {
        Self::UnknownColor
    }
}

impl From<ColoredWaterUnit> for PartialColoredWaterUnit {
    fn from(value: ColoredWaterUnit) -> Self {
        PartialColoredWaterUnit::Color(value)
    }
}

impl TryFrom<PartialColoredWaterUnit> for ColoredWaterUnit {
    type Error = PartialColorConversionError;
    fn try_from(value: PartialColoredWaterUnit) -> Result<Self, Self::Error> {
        match value {
            PartialColoredWaterUnit::Color(v) => Ok(v),
            PartialColoredWaterUnit::UnknownColor => Err(PartialColorConversionError::UnknownColor)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// A group of consecutive [PartialColoredWaterUnit]s that are all the same color
/// or all unknown
pub struct PartialColoredWaterRun {
    pub color: PartialColoredWaterUnit,
    pub size: usize
}

impl From<ColoredWaterRun> for PartialColoredWaterRun {
    fn from(value: ColoredWaterRun) -> Self {
        PartialColoredWaterRun {
            color: PartialColoredWaterUnit::Color(value.color),
            size: value.size
        }
    }
}

impl TryFrom<PartialColoredWaterRun> for ColoredWaterRun {
    type Error = PartialColorConversionError;
    fn try_from(value: PartialColoredWaterRun) -> Result<Self, Self::Error> {
        match value {
            PartialColoredWaterRun {
                color: PartialColoredWaterUnit::Color(color),
                size
            } => Ok(ColoredWaterRun { color, size }),
            PartialColoredWaterRun {
                color: PartialColoredWaterUnit::UnknownColor,
                ..
            } => Err(PartialColorConversionError::UnknownColor)
        }
    }
}

/// Reasons converting from a [PartialColoredWaterUnit] to a [ColoredWaterUnit]
/// or from a [PartialColoredWaterRun] to a [ColoredWaterRun] may fail
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartialColorConversionError {
    /// The [PartialColoredWaterUnit] is unknown
    UnknownColor
}
