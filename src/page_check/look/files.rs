//! Hands the project's files to the browser, which can't read them itself where it is locked in.

use std::path::Path;

/// A larger one would take too long on its way through the pipe.
pub const MOST_BYTES: u64 = 48 * 1024 * 1024;

const KINDS: [(&str, &str); 27] = [
    ("html", "text/html"), ("htm", "text/html"), ("css", "text/css"), ("js", "text/javascript"),
    ("mjs", "text/javascript"),
    ("json", "application/json"), ("svg", "image/svg+xml"), ("png", "image/png"), ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"), ("gif", "image/gif"), ("webp", "image/webp"), ("bmp", "image/bmp"), ("ico", "image/x-icon"),
    ("avif", "image/avif"), ("woff", "font/woff"), ("woff2", "font/woff2"), ("ttf", "font/ttf"), ("otf", "font/otf"),
    ("mp3", "audio/mpeg"), ("wav", "audio/wav"), ("ogg", "audio/ogg"), ("mp4", "video/mp4"), ("webm", "video/webm"),
    ("wasm", "application/wasm"), ("txt", "text/plain"), ("glsl", "text/plain"),
];

pub enum File {
    Here(Vec<u8>),
    TooLarge,
    Unreadable,
}

pub fn read(file: &Path) -> File {
    match std::fs::metadata(file) {
        Ok(about) if about.is_file() && about.len() > MOST_BYTES => File::TooLarge,
        Ok(about) if about.is_file() => std::fs::read(file).map_or(File::Unreadable, File::Here),
        _ => File::Unreadable,
    }
}

pub fn kind(file: &Path) -> &'static str {
    let ending = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    KINDS.iter().find(|(known, _)| *known == ending).map_or("application/octet-stream", |(_, kind)| kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_file_is_told_apart_from_a_missing_one() {
        let file = std::env::temp_dir().join(format!("anvillm-large-{}.mp4", std::process::id()));
        // Its bytes are not written to the drive.
        std::fs::File::create(&file).unwrap().set_len(MOST_BYTES + 1).unwrap();
        assert!(matches!(read(&file), File::TooLarge));
        std::fs::write(&file, "small").unwrap();
        assert!(matches!(read(&file), File::Here(bytes) if bytes == b"small"));
        std::fs::remove_file(&file).unwrap();
        assert!(matches!(read(&file), File::Unreadable));
    }
}
