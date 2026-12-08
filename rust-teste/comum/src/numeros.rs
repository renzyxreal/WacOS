//! Os apps sem o número vermelho no Dock (pedido no Discord, Ren!): como os "Avisos" de cada app no iPhone. A notificação
//! chega igual; só o número não é desenhado. `dock_sem_numero` no ajustes.txt, separado por '|'; o Shell e os Ajustes usam.

pub const AJUSTE: &str = "dock_sem_numero";

/// como o app entra na lista. O nome do .exe, e não o caminho: a pasta do Discord muda a cada versão. App da Loja, e o
/// que divide o .exe com outros (os apps do Chrome), pelo AUMID.
pub fn chave(id: &str, exe: &str) -> String {
    const DIVIDIDOS: [&str; 14] = [
        "chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "chromium.exe", "thorium.exe", "arc.exe", "applicationframehost.exe", "wwahost.exe", "explorer.exe", "javaw.exe", "java.exe",
        "electron.exe",
    ];
    let (id, exe) = (id.to_lowercase(), exe.to_lowercase());
    let nome = exe.rsplit('\\').next().unwrap_or("");
    let r = if nome.is_empty() || (id.starts_with("aumid:") && (id.contains('!') || DIVIDIDOS.contains(&nome))) { id } else { nome.to_string() };
    r.replace('|', "")
}
pub fn lista(valor: &str) -> Vec<String> {
    valor.split('|').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect()
}
/// a lista com o app dentro (`mostra` falso) ou fora dela
pub fn com(valor: &str, chave: &str, mostra: bool) -> String {
    let mut l = lista(valor);
    l.retain(|x| x != chave);
    if !mostra {
        l.push(chave.to_string());
    }
    l.join("|")
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn discord_de_duas_versoes_e_o_mesmo() {
        let a = chave("c:\\d\\app-1.0.9271\\discord.exe", "c:\\d\\app-1.0.9271\\discord.exe");
        assert_eq!(a, "discord.exe");
        assert_eq!(a, chave("aumid:com.squirrel.discord.discord", "C:\\d\\app-1.0.9300\\Discord.exe"));
    }
    #[test]
    fn loja_e_apps_do_chrome_pelo_aumid() {
        assert_eq!(chave("aumid:x.whatsapp_1!App", "c:\\w\\whatsapp.root.exe"), "aumid:x.whatsapp_1!app");
        assert_ne!(chave("aumid:chrome", "c:\\g\\chrome.exe"), chave("aumid:chrome._crx_abc", "c:\\g\\chrome.exe"));
    }
    #[test]
    fn entra_e_sai_da_lista() {
        let v = com("", "discord.exe", false);
        assert_eq!(com(&v, "discord.exe", false), "discord.exe");
        let v = com(&v, "aumid:a!b", false);
        assert_eq!(v, "discord.exe|aumid:a!b");
        assert_eq!(com(&v, "discord.exe", true), "aumid:a!b");
        assert_eq!(com("aumid:a!b", "aumid:a!b", true), "");
    }
}
