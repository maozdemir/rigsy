use serde::{Deserialize, Serialize};

use crate::ShellColour;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PictureColour {
    Black,
    Blue,
    Grey,
    Pink,
    Red,
    White,
}

impl PictureColour {
    pub fn label(self) -> &'static str {
        match self {
            Self::Black => "Black",
            Self::Blue => "Blue",
            Self::Grey => "Grey",
            Self::Pink => "Pink",
            Self::Red => "Red",
            Self::White => "White",
        }
    }
}

pub struct PictureSet {
    folder: &'static str,
    pub colours: &'static [PictureColour],
}

pub fn for_model(slug: &str) -> Option<PictureSet> {
    use PictureColour::*;
    let (folder, colours): (_, &'static [_]) = match slug {
        "cloud-iii-s-wireless" => ("Cloud3SWireless", &[Black, Red, White]),
        "cloud-iii-wireless" => ("Cloud3Wireless", &[Black, Red]),
        "cloud-iii" => ("Cloud3", &[Black, Blue, Grey, Pink, Red, White]),
        _ => return None,
    };
    Some(PictureSet { folder, colours })
}

impl PictureSet {
    pub fn path(&self, choice: Option<PictureColour>, reported: Option<ShellColour>) -> String {
        let colour = choice
            .filter(|c| self.colours.contains(c))
            .unwrap_or_else(|| {
                let by_shell = match reported {
                    Some(ShellColour::White) => PictureColour::White,
                    Some(ShellColour::BlackRed) => PictureColour::Red,
                    Some(
                        ShellColour::BlackBlue | ShellColour::WhiteBlue | ShellColour::BlueBlack,
                    ) => PictureColour::Blue,
                    Some(ShellColour::WhitePink) => PictureColour::Pink,
                    Some(ShellColour::Grey) => PictureColour::Grey,
                    _ => PictureColour::Black,
                };
                if self.colours.contains(&by_shell) {
                    by_shell
                } else {
                    PictureColour::Black
                }
            });
        let file = if colour == PictureColour::Grey {
            "Gray"
        } else {
            colour.label()
        };
        format!("/Assets/Headsets/{}/{file}.png", self.folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_iii_s_has_only_its_three_pictures() {
        use PictureColour::*;
        let set = for_model("cloud-iii-s-wireless").unwrap();
        assert_eq!(set.colours, &[Black, Red, White]);
        for code in 0..=255 {
            let colour = match code {
                1 => "White",
                2 => "Red",
                _ => "Black",
            };
            assert_eq!(
                set.path(None, Some(code.into())),
                format!("/Assets/Headsets/Cloud3SWireless/{colour}.png")
            );
        }
        assert!(set
            .path(Some(White), Some(ShellColour::Black))
            .ends_with("/White.png"));
        assert!(set.path(Some(Pink), None).ends_with("/Black.png"));
    }

    #[test]
    fn wired_and_wireless_have_their_own_choices() {
        use PictureColour::*;
        let wired = for_model("cloud-iii").unwrap();
        assert_eq!(wired.colours, &[Black, Blue, Grey, Pink, Red, White]);
        assert_eq!(
            wired.path(Some(Grey), None),
            "/Assets/Headsets/Cloud3/Gray.png"
        );
        let wireless = for_model("cloud-iii-wireless").unwrap();
        assert_eq!(wireless.colours, &[Black, Red]);
        assert_eq!(
            wireless.path(None, None),
            "/Assets/Headsets/Cloud3Wireless/Black.png"
        );
        assert!(for_model("cloud-ii-wireless").is_none());
    }
}
