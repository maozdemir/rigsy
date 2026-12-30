use serde::{Deserialize, Serialize};

use crate::ShellColour;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PictureColour {
    Black,
    BlackWhite,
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
            Self::BlackWhite => "Black and white",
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
    prefix: &'static str,
    lowercase_black: bool,
    pub colours: &'static [PictureColour],
}

pub fn for_model(slug: &str) -> Option<PictureSet> {
    use PictureColour::*;
    let (folder, prefix, colours): (_, _, &'static [_]) = match slug {
        "cloud-iii-s-wireless" => ("Headsets/Cloud3SWireless", "", &[Black, Red, White]),
        "cloud-iii-wireless" | "cloud-iii-wireless-0fcc" => ("Headsets/Cloud3Wireless", "", &[Black, Red]),
        "cloud-iii" => ("Headsets/Cloud3", "", &[Black, Blue, Grey, Pink, Red, White]),
        "cloud-stinger-3-wireless" | "cloud-stinger-3-wireless-xbox" | "cloud-stinger-3-wireless-ps" =>
            ("Headsets/CloudStinger3Wireless", "", &[Black, BlackWhite, White]),
        "cloud-alpha-2-wireless" => ("Headsets/CloudAlpha2Wireless", "Audio_", &[Black]),
        "cloud-flight-2" | "cloudx-flight-2" => ("Headsets/CloudFlight2", "Audios_", &[Black, White]),
        "solocast-2" => ("Microphones/SoloCast2", "Audios_", &[Black]),
        "solocast-2-pro" => ("Microphones/SoloCast2Pro", "Audios_", &[Black]),
        "flipcast" => ("Microphones/FlipCast", "Audios_", &[Black]),
        "quadcast-2-s" => ("Microphones/QuadCast2S", "Audios_", &[Black]),
        _ => return None,
    };
    Some(PictureSet { folder, prefix, colours, lowercase_black: slug == "quadcast-2-s" })
}

impl PictureSet {
    pub fn path(&self, choice: Option<PictureColour>, reported: Option<ShellColour>) -> String {
        let colour = choice
            .filter(|c| self.colours.contains(c))
            .unwrap_or_else(|| {
                let by_shell = match reported {
                    Some(ShellColour::White) => PictureColour::White,
                    Some(ShellColour::BlackWhite) => PictureColour::BlackWhite,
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
        let file = match colour {
            PictureColour::Grey => "Gray",
            PictureColour::BlackWhite => "BlackWhite",
            PictureColour::Black if self.lowercase_black => "black",
            _ => colour.label(),
        };
        format!("/Assets/{}/{}{file}.png", self.folder, self.prefix)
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
    #[test]
    fn newer_audio_uses_the_correct_picture_names() {
        for (slug, path) in [
            ("cloud-stinger-3-wireless", "Headsets/CloudStinger3Wireless/Black.png"),
            ("cloud-alpha-2-wireless", "Headsets/CloudAlpha2Wireless/Audio_Black.png"),
            ("cloud-flight-2", "Headsets/CloudFlight2/Audios_Black.png"),
            ("cloudx-flight-2", "Headsets/CloudFlight2/Audios_Black.png"),
            ("solocast-2", "Microphones/SoloCast2/Audios_Black.png"),
            ("solocast-2-pro", "Microphones/SoloCast2Pro/Audios_Black.png"),
            ("flipcast", "Microphones/FlipCast/Audios_Black.png"),
            ("quadcast-2-s", "Microphones/QuadCast2S/Audios_black.png"),
        ] {
            assert_eq!(for_model(slug).unwrap().path(None, None), format!("/Assets/{path}"));
        }
        assert!(for_model("cloud-stinger-3-wireless-ps").unwrap()
            .path(None, Some(ShellColour::BlackWhite)).ends_with("/BlackWhite.png"));
        assert!(for_model("cloud-flight-2").unwrap()
            .path(None, Some(ShellColour::White)).ends_with("/Audios_White.png"));
    }

}
