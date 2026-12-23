use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// A version of the app: three plain numbers, as the release's tag has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version(pub u32, pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl FromStr for Version {
    type Err = &'static str;

    /// Only the one way to write a version is read, so that two texts never
    /// mean the same version. A test version (`1.0.0-rc.1`) is none.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut parts = text.split('.').map(|part| part.parse().ok());
        let version = match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(Some(a)), Some(Some(b)), Some(Some(c)), None) => Version(a, b, c),
            _ => return Err("not a version"),
        };
        match version.to_string() == text {
            true => Ok(version),
            false => Err("not a version"),
        }
    }
}

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_one_way_and_ordered_by_number() {
        let read = |text: &str| text.parse::<Version>();
        assert_eq!(read("0.1.0"), Ok(Version(0, 1, 0)));
        assert_eq!(read("12.0.345").unwrap().to_string(), "12.0.345");
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.3-rc.1",
            "v1.2.3",
            "01.2.3",
            "+1.2.3",
            " 1.2.3",
            "1.2.3\n",
            "1.2.99999999999",
        ] {
            assert!(read(text).is_err(), "{text:?} is read");
        }
        assert!(read("0.10.0") > read("0.9.9"));
        assert!(read("1.0.0") > read("0.99.99"));
        assert!(read("0.1.1") > read("0.1.0"));
    }
}
