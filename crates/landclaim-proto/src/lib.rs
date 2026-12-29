#![allow(clippy::doc_markdown)]

pub mod api {
    pub mod v1 {
        include!("generated/landclaim.api.v1.rs");
    }
}

pub use api::v1::*;
pub use prost::Message;

pub const PLUGIN_NAME: &str = "landclaim";

pub const SPEC_VERSION: Version = Version {
    major: parse_u32(env!("CARGO_PKG_VERSION_MAJOR")),
    minor: parse_u32(env!("CARGO_PKG_VERSION_MINOR")),
    patch: parse_u32(env!("CARGO_PKG_VERSION_PATCH")),
};

const fn parse_u32(s: &str) -> u32 {
    let bytes = s.as_bytes();
    let mut value = 0u32;
    let mut i = 0;
    while i < bytes.len() {
        assert!(
            bytes[i].is_ascii_digit(),
            "version component must be numeric"
        );
        value = value * 10 + (bytes[i] - b'0') as u32;
        i += 1;
    }
    value
}

impl Version {
    #[must_use]
    pub const fn is_compatible_with(&self, other: &Self) -> bool {
        self.major == other.major
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl Error {
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code: code as i32,
            message: message.into(),
            available: 0,
        }
    }
}

impl Request {
    #[must_use]
    pub fn new(body: request::Body) -> Self {
        Self {
            version: Some(SPEC_VERSION),
            body: Some(body),
        }
    }
}

impl Response {
    #[must_use]
    pub fn new(body: response::Body) -> Self {
        Self {
            version: Some(SPEC_VERSION),
            body: Some(body),
        }
    }

    #[must_use]
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::new(response::Body::Error(Error::new(code, message)))
    }
}

#[must_use]
pub fn uuid_string(bytes: &[u8]) -> Option<String> {
    let b: [u8; 16] = bytes.try_into().ok()?;
    Some(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15],
    ))
}

#[must_use]
pub fn uuid_bytes(s: &str) -> Option<[u8; 16]> {
    let hex: Vec<u8> = s.bytes().filter(|&c| c != b'-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        let hi = (hex[i * 2] as char).to_digit(16)?;
        let lo = (hex[i * 2 + 1] as char).to_digit(16)?;
        *byte = (hi * 16 + lo) as u8;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_version_matches_crate_version() {
        assert_eq!(SPEC_VERSION.to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn round_trips_a_request() {
        let request = Request::new(request::Body::AddBlocks(AddBlocks {
            player: vec![7; 16],
            amount: 250,
            reason: "sold 3 diamonds".into(),
        }));

        let decoded = Request::decode(request.encode_to_vec().as_slice()).unwrap();
        assert_eq!(decoded, request);
    }

    #[test]
    fn new_helpers_stamp_the_spec_version() {
        assert_eq!(
            Request::new(request::Body::GetClaim(GetClaim { id: 1 })).version,
            Some(SPEC_VERSION)
        );
        assert_eq!(
            Response::error(ErrorCode::NotFound, "nope").version,
            Some(SPEC_VERSION)
        );
    }

    #[test]
    fn only_major_version_gates_compatibility() {
        let ours = Version {
            major: 1,
            minor: 4,
            patch: 0,
        };
        assert!(ours.is_compatible_with(&Version {
            major: 1,
            minor: 0,
            patch: 9
        }));
        assert!(!ours.is_compatible_with(&Version {
            major: 2,
            minor: 4,
            patch: 0
        }));
    }

    #[test]
    fn uuid_string_matches_display_form() {
        let bytes = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        assert_eq!(
            uuid_string(&bytes).unwrap(),
            "00112233-4455-6677-8899-aabbccddeeff"
        );
    }

    #[test]
    fn uuid_conversions_round_trip() {
        let bytes = [
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54,
            0x32, 0x10,
        ];
        let s = uuid_string(&bytes).unwrap();
        assert_eq!(uuid_bytes(&s).unwrap(), bytes);
    }

    #[test]
    fn uuid_string_rejects_wrong_length() {
        assert!(uuid_string(&[0u8; 15]).is_none());
        assert!(uuid_string(&[0u8; 17]).is_none());
        assert!(uuid_bytes("not-a-uuid").is_none());
    }
}
