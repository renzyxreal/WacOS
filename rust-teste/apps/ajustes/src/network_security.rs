use serde::de::DeserializeOwned;
use crate::{network_panels::Outcome, w_comum as wc};
use comum::tr;

pub fn quote(text: &str) -> String { format!("'{}'", text.replace('\'', "''")) }
#[derive(serde::Deserialize)]
struct Reply<T> { ok: bool, data: Option<Vec<T>>, error: Option<String> }
pub fn read<T: DeserializeOwned>(script: &str) -> Outcome<Vec<T>> {
    let script = format!(r#"$ErrorActionPreference='Stop';try {{$data=@(&{{{script}}});ConvertTo-Json -Depth 8 -Compress -InputObject @{{ok=$true;data=$data}}}}catch{{ConvertTo-Json -Compress -InputObject @{{ok=$false;error=$_.Exception.Message}}}}"#);
    let output = wc::ps_saida(&script, 45000).ok_or_else(|| tr("Não foi possível consultar os ajustes de rede."))?;
    let reply: Reply<T> = serde_json::from_str(output.trim_start_matches('\u{feff}').trim()).map_err(|_| tr("Resposta inválida do sistema."))?;
    if reply.ok { reply.data.ok_or_else(|| tr("Resposta inválida do sistema.")) }
    else { Err(reply.error.unwrap_or_else(|| tr("Não foi possível consultar os ajustes de rede."))) }
}
pub fn write(script: &str, admin: bool) -> Outcome<()> {
    if admin {
        let script = format!("$ErrorActionPreference='Stop';try{{{script};exit 0}}catch{{exit 20}}");
        match crate::network_config::run_elevated(&script) {
            0 => Ok(()), 1223 => Err(tr("Alteração cancelada.")), _ => Err(tr("Não foi possível salvar. Verifique as permissões e as políticas do sistema.")),
        }
    } else { read::<serde_json::Value>(&format!("&{{{script}}} | Out-Null")).map(|_| ()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn quotes_are_literal() {
        let text = "ACME';throw 'oops';# $() `\nLabs";
        let rows = read::<String>(&quote(text)).unwrap();
        assert_eq!(rows, [text]);
        assert!(read::<String>("throw 'test failure'").is_err());
    }
}
