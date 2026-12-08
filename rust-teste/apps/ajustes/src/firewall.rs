use std::sync::{Mutex, atomic::{AtomicUsize, Ordering}};
use comum::*;
use crate::{modelo::*, paginas::*, network_panels::{Cache, Outcome, begin, footer, hint, work}, network_security::{read, write, quote}, w_comum as wc};

#[derive(Clone, serde::Deserialize)]
struct Profile { id: u32, enabled: bool, block: bool, active: bool, locked: bool }
static PROFILES: Cache<Vec<Profile>> = Cache::new();
fn read_profiles() -> Outcome<Vec<Profile>> {
    read("$f=New-Object -ComObject HNetCfg.FwPolicy2;foreach($id in @(1,2,4)){[pscustomobject]@{id=$id;enabled=$f.FirewallEnabled($id);block=$f.BlockAllInboundTraffic($id);active=($f.CurrentProfileTypes -band $id)-ne 0;locked=$f.LocalPolicyModifyState -eq 1}}")
}
fn profile_script(id: u32, block: bool, on: bool) -> Option<String> {
    if ![1,2,4].contains(&id) { return None; }
    let field = if block { "BlockAllInboundTraffic" } else { "FirewallEnabled" };
    let value = if on { "$true" } else { "$false" };
    Some(format!("$f=New-Object -ComObject HNetCfg.FwPolicy2;if($f.LocalPolicyModifyState -eq 1){{throw 'Managed by policy'}};$old=$f.{field}({id});try{{$f.{field}({id})={value};if($f.{field}({id}) -ne {value}){{throw 'Policy override'}}}}catch{{$f.{field}({id})=$old;throw}}"))
}
pub fn page() -> Page {
    begin(&PROFILES, read_profiles);
    let mut p = Page::default();
    p.groups.push(g0(vec![link("Regras de Aplicativos", || push_page("Regras de Aplicativos", rules), 0xE8A5, C_BLUE)]));
    if let Some(profiles) = PROFILES.value.lock().unwrap().clone() {
        for profile in profiles {
            let title = match profile.id { 1 => "Domínio", 2 => "Rede Privada", _ => "Rede Pública" };
            let mut rows = vec![value_s("Status", if profile.enabled { "Ligado" } else { "Desligado" })];
            if profile.locked { rows.push(hint("Gerenciado pela política da organização.")); }
            else if !PROFILES.busy.load(Ordering::SeqCst) {
                for (label, block, on) in [("Firewall", false, profile.enabled), ("Bloquear todas as conexões de entrada", true, profile.block)] {
                    rows.push(toggle(label, move || on, move |target| {
                        if !wc::confirma("Firewall", "Esta alteração afeta a proteção e as conexões de entrada deste perfil de rede.") { crate::rebuild(); return; }
                        let Some(script) = profile_script(profile.id, block, target) else { return; };
                        work(&PROFILES, read_profiles, move || write(&script, true));
                    }, ""));
                }
            }
            p.groups.push(g(rows, title, if profile.active { "Em uso" } else { "" }));
        }
    }
    footer(&mut p, &PROFILES, read_profiles);
    p
}

#[derive(Clone, serde::Deserialize)]
struct Rule { id: String, name: String, program: String, enabled: bool, allow: bool, profiles: String, protocol: String, ports: String }
static RULES: Cache<Vec<Rule>> = Cache::new();
static FILTER: Mutex<String> = Mutex::new(String::new());
static OFFSET: AtomicUsize = AtomicUsize::new(0);
fn read_rules() -> Outcome<Vec<Rule>> {
    read(r#"$ports=@{};try{Get-NetFirewallPortFilter -PolicyStore PersistentStore -ErrorAction SilentlyContinue | ForEach-Object {$ports[$_.InstanceID]=$_}}catch{};$apps=@{};Get-NetFirewallApplicationFilter -PolicyStore PersistentStore | ForEach-Object {$apps[$_.InstanceID]=$_.Program};Get-NetFirewallRule -PolicyStore PersistentStore -Direction Inbound | Sort-Object DisplayName | ForEach-Object {$app=$apps[$_.InstanceID];if($app -and $app -ne 'Any'){[pscustomobject]@{id=$_.Name;name=$_.DisplayName;program=$app;enabled=([int]$_.Enabled -eq 1);allow=([int]$_.Action -eq 2);profiles=[string]$_.Profile;protocol=$(if($ports.ContainsKey($_.InstanceID)){[string]$ports[$_.InstanceID].Protocol}else{'—'});ports=$(if($ports.ContainsKey($_.InstanceID)){$ports[$_.InstanceID].LocalPort -join ', '}else{'—'})}}}"#)
}
fn profile_text(value: &str) -> String {
    value.split(',').map(|s|tr(match s.trim(){"Any"=>"Todos os perfis","Domain"=>"Domínio","Private"=>"Rede Privada","Public"=>"Rede Pública",other=>other})).collect::<Vec<_>>().join(", ")
}
fn protocol_text(value: &str) -> &str {match value {"6"=>"TCP","17"=>"UDP","1"=>"ICMPv4","58"=>"ICMPv6","256"=>"Any",other=>other}}
fn selected(id: &str) -> String { format!("$r=@(Get-NetFirewallRule -PolicyStore PersistentStore | Where-Object {{$_.Name -ceq {}}});if($r.Count -ne 1){{throw 'Rule changed'}};", quote(id)) }
fn rule_action(id: String, action: &str) {
    let script = format!("{}{action}", selected(&id));
    work(&RULES, read_rules, move || write(&script, true));
}
fn detail(id: &str) -> Page {
    let mut p = Page::default();
    let rule = RULES.value.lock().unwrap().as_ref().and_then(|rows| rows.iter().find(|r| r.id == id).cloned());
    let Some(rule) = rule else { p.groups.push(g0(vec![hint("Regra não encontrada. Atualize a lista.")])); return p; };
    p.groups.push(g0(vec![value_s("Aplicativo", &rule.name), value_s("Caminho", &rule.program), value_s("Perfis", &profile_text(&rule.profiles)), value_s("Protocolo", protocol_text(&rule.protocol)), value_s("Portas locais", &rule.ports), hint("Regra de entrada. Outras regras e políticas também podem afetar a conexão.")]));
    if !RULES.busy.load(Ordering::SeqCst) {
        let (id1,id2,id3) = (rule.id.clone(),rule.id.clone(),rule.id.clone());
        p.groups.push(g0(vec![
            toggle("Ativado", move || rule.enabled, move |on| rule_action(id1.clone(), if on { "$r | Set-NetFirewallRule -Enabled True" } else { "$r | Set-NetFirewallRule -Enabled False" }), ""),
            popup("Conexões de entrada", &["Permitir", "Bloquear"], move || if rule.allow { 0 } else { 1 }, move |index| rule_action(id2.clone(), if index == 0 { "$r | Set-NetFirewallRule -Action Allow" } else { "$r | Set-NetFirewallRule -Action Block" })),
        ]));
        if rule.id.starts_with("WacOS-") {
            p.groups.push(g0(vec![button("Remover regra", "Remover", move || {
                if wc::confirma("Remover regra?", "A regra criada no WacOS será removida.") { rule_action(id3.clone(), "$r | Remove-NetFirewallRule"); crate::go_back(); }
            }, "")]));
        }
    }
    footer(&mut p, &RULES, read_rules);
    p
}
fn add_rule() {
    if crate::modo_foto() { return; }
    let Some(path) = app2d::pick_file(false, &[("Aplicativos", "*.exe")], None, None) else { return; };
    if !std::path::Path::new(&path).is_absolute() || !std::path::Path::new(&path).is_file() { return; }
    let name = std::path::Path::new(&path).file_name().unwrap_or_default().to_string_lossy().to_string();
    let id = match unsafe { comum::windows::Win32::System::Com::CoCreateGuid() } { Ok(id) => format!("WacOS-{id:?}"), Err(_) => return };
    let script = format!("$path={};if(!(Test-Path -LiteralPath $path -PathType Leaf)){{throw 'File not found'}};New-NetFirewallRule -Name {} -DisplayName {} -Group WacOS -Direction Inbound -Program $path -Action Block -Profile Any -Enabled True | Out-Null", quote(&path), quote(&id), quote(&name));
    if wc::confirma("Adicionar aplicativo?", "O aplicativo começa com as conexões de entrada bloqueadas. Você pode permitir na lista.") {
        work(&RULES, read_rules, move || write(&script, true));
    }
}
pub fn rules() -> Page {
    begin(&RULES, read_rules);
    let mut p = Page::default();
    let filter = FILTER.lock().unwrap().clone();
    p.groups.push(g0(vec![button("Buscar aplicativo ou regra", "Buscar…", || {
        let filter = FILTER.lock().unwrap().clone();
        crate::ask_text(&tr("Buscar aplicativo ou regra"), "", "OK", false, std::rc::Rc::new(|text| { *FILTER.lock().unwrap() = text; OFFSET.store(0,Ordering::SeqCst); crate::scroll_top(); crate::rebuild(); }), &filter);
    }, &filter), button("Adicionar aplicativo", "Adicionar…", add_rule, "")]));
    if let Some(rows) = RULES.value.lock().unwrap().clone() {
        let query = filter.to_lowercase();
        let rows: Vec<_> = rows.into_iter().filter(|r| r.name.to_lowercase().contains(&query) || r.program.to_lowercase().contains(&query)).collect();
        let offset = OFFSET.load(Ordering::SeqCst).min(rows.len().saturating_sub(1) / 25 * 25);
        let total = rows.len();
        let mut list = Vec::new();
        for rule in rows.into_iter().skip(offset).take(25) {
            let id = rule.id;
            let mut item=link_v(&rule.name, move || { let id = id.clone(); crate::push(&tr("Regra de aplicativo"), std::rc::Rc::new(move || detail(&id))); }, 0xE8A5, C_BLUE, move || tr(if !rule.enabled { "Desativado" } else if rule.allow { "Permitir" } else { "Bloquear" }));
            item.detail=format!("{} · {} · {}",protocol_text(&rule.protocol),rule.ports,profile_text(&rule.profiles));
            list.push(item);
        }
        if list.is_empty() { list.push(hint("Nenhuma regra encontrada.")); }
        p.groups.push(g0(list));
        let mut nav = Vec::new();
        if offset > 0 { nav.push(button("Página anterior", "Anterior", move || { OFFSET.store(offset.saturating_sub(25),Ordering::SeqCst); crate::scroll_top(); crate::rebuild(); }, "")); }
        if offset + 25 < total { nav.push(button("Próxima página", "Próxima", move || { OFFSET.store(offset+25,Ordering::SeqCst); crate::scroll_top(); crate::rebuild(); }, "")); }
        if !nav.is_empty() { p.groups.push(g0(nav)); }
    }
    footer(&mut p, &RULES, read_rules);
    p
}
pub fn prepare_capture(id: &str) {
    if id == "firewall" { match read_profiles() { Ok(rows) => *PROFILES.value.lock().unwrap() = Some(rows), Err(e) => *PROFILES.error.lock().unwrap() = e } }
    if id == "firewallrules" { match read_rules() { Ok(rows) => *RULES.value.lock().unwrap() = Some(rows), Err(e) => *RULES.error.lock().unwrap() = e } }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn profiles_are_explicit() { assert!(profile_script(3,false,false).is_none()); assert!(profile_script(1,false,false).unwrap().contains("FirewallEnabled(1)=$false")); }
    #[test] fn profile_write_and_rollback() {
        for block in [false,true] {
            let property=if block {"BlockAllInboundTraffic"}else{"FirewallEnabled"};
            let mock=format!(r#"Add-Type 'using System.Runtime.CompilerServices; public class MockPolicy {{public int LocalPolicyModifyState=0;public static bool Value=false;public static bool Fail=false;[IndexerName("{property}")]public bool this[int i]{{get{{return Value;}}set{{if(Fail && value){{Fail=false;throw new System.Exception("test");}}Value=value;}}}}}}';function New-Object{{param($ComObject) [MockPolicy]::new()}};"#);
            let script=profile_script(4,block,true).unwrap();
            assert_eq!(read::<bool>(&format!("{mock}{script};[MockPolicy]::Value")).unwrap(),[true]);
            assert_eq!(read::<bool>(&format!("{mock}[MockPolicy]::Fail=$true;try{{{script}}}catch{{}};[MockPolicy]::Value")).unwrap(),[false]);
        }
    }
    #[test]
    #[ignore = "reads firewall profiles and application rules without changing them"]
    fn read_system() { assert_eq!(read_profiles().unwrap().len(),3); println!("Application rules: {}",read_rules().unwrap().len()); }
}
