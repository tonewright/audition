//! Test files at the versions Stave reads, as constants, so a new version edits no test.

pub const fn len(key: &str, version: u32, rest: &str) -> usize {
    key.len() + version.ilog10() as usize + 1 + rest.len()
}

pub const fn bytes<const N: usize>(key: &str, version: u32, rest: &str) -> [u8; N] {
    let mut out = [0; N];
    let mut at = 0;
    while at < key.len() {
        out[at] = key.as_bytes()[at];
        at += 1;
    }
    let mut end = N - rest.len();
    let mut left = version;
    while end > at {
        end -= 1;
        out[end] = b'0' + (left % 10) as u8;
        left /= 10;
    }
    at = N - rest.len();
    while at < N {
        out[at] = rest.as_bytes()[at + rest.len() - N];
        at += 1;
    }
    out
}

macro_rules! stated {
    ($key:literal, $version:expr, $rest:expr) => {{
        const LEN: usize = $crate::headers::len($key, $version, $rest);
        const BYTES: [u8; LEN] = $crate::headers::bytes($key, $version, $rest);
        const TEXT: &str = match std::str::from_utf8(&BYTES) {
            Ok(text) => text,
            Err(_) => panic!(),
        };
        TEXT
    }};
}

macro_rules! described {
    ($rest:literal) => {
        stated!("format=", stave_schema::FORMAT, concat!("\n", $rest))
    };
}

macro_rules! exported {
    ($rest:literal) => {
        stated!(
            "export=",
            stave_records::Kind::Export.versions().1.version(),
            concat!("\n", $rest)
        )
    };
}
