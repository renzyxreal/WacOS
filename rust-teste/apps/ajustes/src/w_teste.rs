//! WacOSSettings.exe --teste-ajustes=<arquivo>: confere os ajustes trazidos do Configurações do Windows lendo o valor
//! real antes, mudando pelo mesmo código das páginas, relendo e devolvendo exatamente o que foi lido (os bytes do
//! registro). Só o que dá para desfazer sem deixar rastro.
use comum::windows::Win32::Globalization::{LOCALE_SSHORTTIME, LOCALE_STIMEFORMAT};
use comum::windows::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::w_comum as wc;
use crate::w_tela::NL_KEY;


pub fn rodar(out: &str) -> i32 {
    if let Some(o) = out.strip_prefix("mac=") {
        return crate::w_mac::teste(o); // o lote do Mac (w_mac.rs)
    }
    if out == "desligar-luz" {
        return !crate::w_tela::set_luz_noturna(false) as i32; // só deixa a Luz Noturna desligada
    }
    let mut r = String::new();
    let mut falhas = 0;
    // Night Shift
    if let Some(antes) = wc::binary(HKEY_CURRENT_USER, NL_KEY, "Data") {
        let settings_antes = wc::binary(HKEY_CURRENT_USER, win_nightlight_lib::SETTINGS_KEY_PATH, "Data");
        let ligada = crate::w_tela::luz_noturna();
        r += &format!("luz noturna antes: {ligada:?} ({} bytes)\n", antes.len());
        let quer = !ligada.unwrap_or(false);
        let ok = crate::w_tela::set_luz_noturna(quer);
        std::thread::sleep(std::time::Duration::from_secs(3));
        let depois = crate::w_tela::luz_noturna();
        r += &format!("  mudou para {quer}: gravou={ok} leu={depois:?}\n");
        if depois != Some(quer) {
            falhas += 1;
        }
        let volta = crate::w_tela::set_luz_noturna(ligada.unwrap_or(false));
        std::thread::sleep(std::time::Duration::from_secs(1));
        let agora = wc::binary(HKEY_CURRENT_USER, NL_KEY, "Data").unwrap_or_default();
        let igual = wc::binary(HKEY_CURRENT_USER, win_nightlight_lib::SETTINGS_KEY_PATH, "Data") == settings_antes;
        r += &format!("  devolvido: gravou={volta} ajustes preservados={igual} estado={:?} bytes={}\n", crate::w_tela::luz_noturna(), agora.len());
        if !igual {
            falhas += 1;
        }
    }
    // 24 horas
    let (a1, a2) = (crate::w_hora::loc(LOCALE_SSHORTTIME), crate::w_hora::loc(LOCALE_STIMEFORMAT));
    let h = crate::w_hora::h24();
    r += &format!("24h antes: {h} ({a1:?}, {a2:?})\n");
    crate::w_hora::set_h24(!h);
    let (b1, b2) = (crate::w_hora::loc(LOCALE_SSHORTTIME), crate::w_hora::loc(LOCALE_STIMEFORMAT));
    r += &format!("  mudou: {} ({b1:?}, {b2:?})\n", crate::w_hora::h24());
    if crate::w_hora::h24() == h {
        falhas += 1;
    }
    crate::w_hora::set_loc(LOCALE_SSHORTTIME, &a1);
    crate::w_hora::set_loc(LOCALE_STIMEFORMAT, &a2);
    let (c1, c2) = (crate::w_hora::loc(LOCALE_SSHORTTIME), crate::w_hora::loc(LOCALE_STIMEFORMAT));
    r += &format!("  devolvido: igual={}\n", c1 == a1 && c2 == a2);
    // só leitura
    r += &format!("escala: {:?}\nhdr: {:?}\nrotação: {}\n", crate::w_tela::escala(), crate::w_tela::hdr(), crate::w_tela::rotacao());
    r += &format!("sessões de som: {:?}\n", crate::w_som::sessoes().iter().map(|s| s.nome.clone()).collect::<Vec<_>>());
    r += &format!("fuso: {}\nfontes de entrada: {:?}\n", crate::w_hora::fuso_atual(), crate::w_hora::fontes_entrada());
    r += &format!("falhas: {falhas}\n");
    let _ = std::fs::write(out, r);
    falhas
}
