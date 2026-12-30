/// Headset shell colour codes. Unrecognised codes have the same meaning as 255.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ShellColour {
    Black = 0,
    White = 1,
    BlackRed = 2,
    BlackBlue = 3,
    BlackGreen = 4,
    WhitePink = 5,
    WhiteBlue = 6,
    WhiteGreen = 7,
    GreyGreen = 8,
    BlackWhite = 9,
    SilverBlack = 10,
    BlueBlack = 11,
    Grey = 13,
    Unknown = 255,
}

impl From<u8> for ShellColour {
    fn from(code: u8) -> Self {
        use ShellColour::*;
        match code {
            0 => Black,
            1 => White,
            2 => BlackRed,
            3 => BlackBlue,
            4 => BlackGreen,
            5 => WhitePink,
            6 => WhiteBlue,
            7 => WhiteGreen,
            8 => GreyGreen,
            9 => BlackWhite,
            10 => SilverBlack,
            11 => BlueBlack,
            13 => Grey,
            _ => Unknown,
        }
    }
}
