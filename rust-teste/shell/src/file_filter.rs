pub fn normalize(spec: &str) -> String {
    spec.split(|c: char| c == ';' || c == ',' || c.is_whitespace())
        .map(|part| part.trim_matches(['"', '\'']))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn audio_filter_from_import_dialog() {
        assert_eq!(normalize("*.mp3 *.ogg *.wav"), "*.mp3;*.ogg;*.wav");
    }

    #[test]
    fn existing_and_mixed_separators() {
        assert_eq!(normalize("*.png;*.jpg"), "*.png;*.jpg");
        assert_eq!(normalize("*.png, *.jpg;\t*.webp"), "*.png;*.jpg;*.webp");
        assert_eq!(normalize("*.*"), "*.*");
        assert_eq!(normalize("*"), "*");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn quoted_patterns() {
        assert_eq!(normalize("\"*.mp3\" '*.ogg' *.wav"), "*.mp3;*.ogg;*.wav");
    }
}
