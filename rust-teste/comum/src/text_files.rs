//! Quick Look text detection shared by Finder and Shell. In Golden Gate, Finder hands Quick Look to the Shell, which had a
//! much smaller list, so files such as pyproject.toml, poetry.lock, shell scripts and .json3 showed an icon.
//! `is_text_name` never touches the disk (it is called while painting). Unknown types are classified from the start of
//! the file (`open_if_text`, at most 8 KiB), always on the thread that loads the preview. Types with a dedicated preview
//! (`has_dedicated_preview`) never go through content detection.
use std::io::Read;
use std::os::windows::fs::MetadataExt;

use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN};

/// How much of an unknown file is read to decide whether it is text.
pub const SAMPLE_LEN: usize = 8 * 1024;

/// Text extensions (lowercase, without the dot).
const TEXT_EXTENSIONS: &[&str] = &[
    // the lists Finder and Shell already had
    "txt", "md", "markdown", "log", "json", "xml", "csv", "tsv", "ini", "cfg", "inc", "yaml", "yml", "toml", "cpp", "c", "h",
    "hpp", "cs", "py", "js", "ts", "tsx", "jsx", "html", "htm", "css", "cmd", "bat", "ps1", "ps1xml", "sh", "rs", "go",
    "java", "kt", "lua", "sql", "reg", "srt", "vtt", "ass", "env", "lock", "diff", "patch", "gitignore", "dockerfile",
    "makefile",
    // developer and configuration files
    "json3", "jsonl", "ndjson", "jsonc", "mjs", "cjs", "bash", "zsh", "fish", "conf", "properties", "less", "scss", "sass",
    "vue", "svelte", "pyi", "rb", "php", "psm1", "psd1", "mod", "sum", "gradle", "tf", "tfvars", "graphql", "proto", "rst",
    "asc",
];

/// Whole file names (lowercase) that are text without a text extension.
const TEXT_NAMES: &[&str] = &[
    "dockerfile", "makefile", "gnumakefile", "procfile", "readme", "license", "licence", "copying", "authors",
    "changelog", "notice", "gemfile", "rakefile", "jenkinsfile", "vagrantfile", ".gitignore", ".gitattributes",
    ".gitmodules", ".gitconfig", ".dockerignore", ".editorconfig", ".bashrc", ".bash_profile", ".bash_aliases",
    ".bash_logout", ".zshrc", ".zprofile", ".zshenv", ".profile", ".npmrc", ".nvmrc", ".env", ".env.local",
    ".env.example", ".env.development", ".env.production", ".env.test",
];

/// Types with a dedicated preview in Finder or Shell (images, video, audio, PDF, SVG, Office, fonts, archives, the hex
/// view, shortcuts): their content is never sniffed. `is_text_name` still wins (.ts stays TypeScript, as before).
const DEDICATED_PREVIEW_EXTENSIONS: &[&str] = &[
    // images
    "jpg", "jpeg", "jpe", "jfif", "png", "bmp", "gif", "webp", "heic", "heif", "avif", "tif", "tiff", "jxr", "wdp", "ico",
    "dds", "svg", "svgz",
    // video and audio
    "mp4", "m4v", "mov", "mkv", "avi", "wmv", "webm", "3gp", "mts", "m2ts", "ts", "mp3", "m4a", "aac", "wav", "flac", "wma",
    "ogg", "opus", "aiff", "aif", "alac",
    // PDF, Office (the Windows preview handler) and fonts
    "pdf", "doc", "docx", "docm", "dot", "dotx", "odt", "rtf", "ppt", "pptx", "pptm", "pps", "ppsx", "odp", "xls", "xlsx",
    "xlsm", "ods", "vsd", "vsdx", "pub", "ttf", "otf", "ttc", "woff", "woff2",
    // archives and binaries (Finder's ZIP summary and hex view)
    "zip", "7z", "rar", "tar", "gz", "tgz", "xz", "bz2", "cab", "iso", "bin", "dat", "db", "sqlite", "sqlite3", "exe",
    "dll", "sys", "obj", "lib", "wasm", "res", "msi",
    // shortcuts: the preview is the target's icon
    "lnk", "url", "website", "appref-ms", "pif", "scf", "library-ms", "search-ms",
];

/// The file name at the end of a path (a bare name works too).
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
fn has_extension_in(name: &str, list: &[&str]) -> bool {
    name.rfind('.').is_some_and(|i| list.iter().any(|e| name[i + 1..].eq_ignore_ascii_case(e)))
}

/// Text by name: a text extension or a well-known file name (Dockerfile, .env.local...), case-insensitive.
/// Never touches the disk.
pub fn is_text_name(path: &str) -> bool {
    let name = file_name(path);
    TEXT_NAMES.iter().any(|n| name.eq_ignore_ascii_case(n)) || has_extension_in(name, TEXT_EXTENSIONS)
}

/// A type with its own preview (image, video, PDF, Office...): Quick Look never sniffs its content. Never touches the disk.
pub fn has_dedicated_preview(path: &str) -> bool {
    has_extension_in(file_name(path), DEDICATED_PREVIEW_EXTENSIONS)
}

/// Does the start of a file (at most `SAMPLE_LEN` bytes) look like text? `truncated`: the file goes on after the sample.
/// Accepts UTF-8 (with or without BOM) and UTF-16 LE with BOM, which the Finder and Shell readers decode. Rejects empty
/// samples, NUL, invalid UTF-8 (legacy code pages are left out: they cannot be told apart from binary) and more than 1%
/// control characters.
pub fn looks_like_text(sample: &[u8], truncated: bool) -> bool {
    if let Some(rest) = sample.strip_prefix(&[0xFF, 0xFE]) {
        let mut units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        if truncated && units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
            units.pop(); // a surrogate pair cut at the end of the sample
        }
        let mut chars = Vec::with_capacity(units.len());
        for c in char::decode_utf16(units) {
            let Ok(c) = c else { return false };
            chars.push(c);
        }
        return few_control_chars(chars.into_iter());
    }
    if sample.starts_with(&[0xFE, 0xFF]) {
        return false; // UTF-16 BE: neither reader decodes it
    }
    let bytes = sample.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(sample);
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t,
        // a UTF-8 character cut at the end of the sample (the file goes on): judge what came before it
        Err(e) if truncated && e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default(),
        Err(_) => return false,
    };
    few_control_chars(text.chars())
}
fn few_control_chars(chars: impl Iterator<Item = char>) -> bool {
    let (mut total, mut control) = (0usize, 0usize);
    for c in chars {
        if c == '\0' {
            return false;
        }
        total += 1;
        if c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0C') {
            control += 1;
        }
    }
    total > 0 && control * 100 <= total
}

/// Opens the file and reads only the sample. When it looks like text, returns the sample and the file positioned right
/// after it, so the caller can keep reading where it stopped (`Cursor::new(sample).chain(file)`) without reading the
/// start twice. None: not a regular file, cannot be opened or read, not text, or cloud-only (reading would download it).
/// Call it off the UI thread.
pub fn open_if_text(path: &str) -> Option<(Vec<u8>, std::fs::File)> {
    let meta = std::fs::metadata(path).ok()?;
    let cloud_only = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN;
    if !meta.is_file() || meta.file_attributes() & cloud_only.0 != 0 {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut sample = Vec::with_capacity(SAMPLE_LEN);
    file.by_ref().take(SAMPLE_LEN as u64).read_to_end(&mut sample).ok()?;
    let truncated = (sample.len() as u64) < meta.len();
    looks_like_text(&sample, truncated).then_some((sample, file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn tmp_file(name: &str, data: &[u8]) -> std::path::PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!("wacos-text-files-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, data).unwrap();
        p
    }
    fn cleanup(p: &std::path::Path) {
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn developer_files_are_text_by_name() {
        for n in ["pyproject.toml", "poetry.lock", "example.json3", "install.sh", "Dockerfile", ".env.local", ".env", ".env.example", "Makefile", "Procfile", "README", "LICENSE", ".gitignore", ".dockerignore", ".editorconfig", ".bashrc", ".zshrc", ".profile"] {
            assert!(is_text_name(n), "{n}");
            assert!(is_text_name(&format!("C:\\Users\\dev\\project\\{n}")), "{n} with a path");
        }
        for e in ["json3", "jsonl", "ndjson", "toml", "lock", "sh", "bash", "zsh", "fish", "conf", "env", "properties", "less", "scss", "sass", "vue", "svelte", "pyi", "rb", "php", "sql", "mod", "sum", "gradle", "tf", "tfvars", "graphql", "proto", "rst", "asc", "patch", "diff"] {
            assert!(is_text_name(&format!("file.{e}")), "{e}");
        }
        assert!(is_text_name("go.mod") && is_text_name("go.sum") && is_text_name("D:/repo/schema.graphql"));
    }

    #[test]
    fn keeps_every_extension_finder_and_shell_had() {
        let finder = ["txt", "md", "log", "json", "xml", "csv", "ini", "cfg", "yaml", "yml", "cpp", "c", "h", "hpp", "cs", "py", "js", "ts", "tsx", "jsx", "html", "htm", "css", "cmd", "bat", "ps1", "sh", "toml", "rs", "go", "java", "kt", "lua", "sql", "gitignore", "reg", "srt"];
        let finder_rich = ["csv", "tsv", "json", "md", "markdown", "env", "lock", "diff", "patch", "vtt", "ass", "ps1xml", "dockerfile", "makefile", "toml", "yaml", "yml"];
        let shell = ["txt", "md", "log", "csv", "json", "xml", "ini", "cfg", "yml", "yaml", "cpp", "h", "c", "hpp", "py", "js", "ts", "ps1", "cmd", "bat", "html", "htm", "css", "reg", "inc"];
        for e in finder.iter().chain(&finder_rich).chain(&shell) {
            assert!(is_text_name(&format!("a.{e}")), "{e}");
        }
    }

    #[test]
    fn extensions_and_names_ignore_case() {
        for n in ["NOTES.TXT", "Config.TOML", "SETUP.Sh", "Data.JSON3", "DOCKERFILE", ".ENV.LOCAL", "C:\\X\\README", "Main.RS"] {
            assert!(is_text_name(n), "{n}");
        }
        assert!(has_dedicated_preview("PHOTO.PNG") && has_dedicated_preview("Report.PDF") && !is_text_name("PHOTO.PNG"));
    }

    #[test]
    fn unknown_names_and_specialized_formats_are_not_text_by_name() {
        for n in ["file", "foo.xyz", "foo.", "folder\\", "Dockerfile.png", ".env.gpg", "readme.docx"] {
            assert!(!is_text_name(n), "{n}");
        }
        for n in ["a.png", "a.jpg", "a.heic", "a.mp4", "a.mkv", "a.mp3", "a.flac", "a.pdf", "a.svg", "a.docx", "a.xlsx", "a.pptx", "a.rtf", "a.ttf", "a.otf", "a.zip", "a.7z", "a.exe", "a.dll", "a.bin", "a.lnk", "a.url"] {
            assert!(has_dedicated_preview(n), "{n}");
            assert!(!is_text_name(n), "{n}");
        }
        assert!(!has_dedicated_preview("a.txt") && !has_dedicated_preview("a.xyz") && !has_dedicated_preview("Dockerfile"));
    }

    #[test]
    fn content_accepts_utf8_greek_and_boms() {
        assert!(looks_like_text(b"[tool.poetry]\nname = \"x\"\n", false));
        assert!(looks_like_text("Γειά σου κόσμε! Καλημέρα.\n\tΑυτό είναι ελληνικό κείμενο.\r\n".as_bytes(), false));
        assert!(looks_like_text(b"\xEF\xBB\xBFwith a UTF-8 BOM\n", false));
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Hello, UTF-16 Ελληνικά\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert!(looks_like_text(&utf16, false));
        let be: Vec<u8> = [0xFE, 0xFF].into_iter().chain("text".encode_utf16().flat_map(u16::to_be_bytes)).collect();
        assert!(!looks_like_text(&be, false), "UTF-16 BE: the readers do not decode it");
    }

    #[test]
    fn content_rejects_empty_binary_and_control_heavy_samples() {
        assert!(!looks_like_text(b"", false));
        assert!(!looks_like_text(b"\xEF\xBB\xBF", false), "only a BOM");
        assert!(!looks_like_text(b"text\0with NUL", false));
        assert!(!looks_like_text(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", true));
        assert!(!looks_like_text(b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xFF\xFF", true));
        assert!(!looks_like_text(b"caf\xE9 in code page 1252", false), "not UTF-8");
        assert!(!looks_like_text(b"\x01\x02\x03\x04abc", false));
        let mut almost = vec![b'a'; 200];
        almost[10] = 0x1B; // one ESC in 200: accepted
        assert!(looks_like_text(&almost, false));
        almost[20] = 0x07;
        almost[30] = 0x08; // three in 200: rejected
        assert!(!looks_like_text(&almost, false));
    }

    #[test]
    fn content_handles_multibyte_cut_at_sample_boundary() {
        let mut b = vec![b'a'; SAMPLE_LEN - 1];
        b.push(0xCE); // first byte of "α"
        assert!(looks_like_text(&b, true), "the character goes on after the sample");
        assert!(!looks_like_text(&b, false), "the file ends in the middle of the character");
        let mut b = vec![b'a'; SAMPLE_LEN - 3];
        b.extend_from_slice(&[0xF0, 0x9F, 0x98]); // "😀" without its last byte
        assert!(looks_like_text(&b, true));
        let mut b = vec![b'a'; SAMPLE_LEN - 2];
        b.extend_from_slice(&[0xCE, b'a']); // invalid in the middle, not at the end
        assert!(!looks_like_text(&b, true));
        // UTF-16: the first half of a surrogate pair at the end
        let mut u: Vec<u8> = vec![0xFF, 0xFE];
        u.extend("x".repeat(10).encode_utf16().flat_map(u16::to_le_bytes));
        u.extend_from_slice(&0xD83Du16.to_le_bytes());
        assert!(looks_like_text(&u, true));
        assert!(!looks_like_text(&u, false));
    }

    #[test]
    fn sample_reads_at_most_8_kib_and_continues_where_it_stopped() {
        let mut data = Vec::new();
        while data.len() < 3 * SAMPLE_LEN {
            data.extend_from_slice("a line with ελληνικά and àccénts\n".as_bytes());
        }
        let p = tmp_file("notes.unknownext", &data);
        let (sample, mut file) = open_if_text(p.to_str().unwrap()).expect("UTF-8 text with an unknown extension");
        assert_eq!(sample.len(), SAMPLE_LEN);
        let mut rest = Vec::new();
        file.read_to_end(&mut rest).unwrap();
        assert_eq!([sample, rest].concat(), data);
        cleanup(&p);
    }

    #[test]
    fn opening_unknown_files_is_safe() {
        let p = tmp_file("empty", b"");
        assert!(open_if_text(p.to_str().unwrap()).is_none(), "empty: the icon stays");
        cleanup(&p);
        let p = tmp_file("data.xyz", &[0u8, 1, 2, 3, 0xFF, 0xD8, 0xFF, 0xE0]);
        assert!(open_if_text(p.to_str().unwrap()).is_none(), "binary");
        assert!(open_if_text(p.parent().unwrap().to_str().unwrap()).is_none(), "folder");
        cleanup(&p);
        assert!(open_if_text("Z:\\does\\not\\exist\\file.xyz").is_none());
        let p = tmp_file("CODEOWNERS", "* @team\n# Ελληνικά\n".as_bytes());
        assert!(open_if_text(p.to_str().unwrap()).is_some());
        cleanup(&p);
    }
}
