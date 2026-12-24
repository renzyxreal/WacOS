//! Texto dentro de aspas simples num comando do PowerShell.

/// Dobra tudo o que o PowerShell aceita como aspa simples: a reta e as curvas (’ ‘ ‚ ‛). Só a reta não basta: um nome de
/// arquivo com ’ fechava o texto e o resto virava comando.
pub fn aspas(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        r.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            r.push(c);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::aspas;

    #[test]
    fn dobra_as_aspas_do_powershell() {
        assert_eq!(aspas("O'Brien"), "O''Brien");
        assert_eq!(aspas("a\u{2019}; x \u{2018}b\u{201A}\u{201B}"), "a\u{2019}\u{2019}; x \u{2018}\u{2018}b\u{201A}\u{201A}\u{201B}\u{201B}");
        assert_eq!(aspas("C:\\Users\\Ana\\foto.jpg"), "C:\\Users\\Ana\\foto.jpg");
    }
}
