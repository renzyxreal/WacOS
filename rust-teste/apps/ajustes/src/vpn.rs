use std::{mem::size_of, sync::{Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
use comum::{*, windows::{Win32::{Foundation::*, NetworkManagement::Rras::*}}};
use crate::{modelo::*, paginas::*, network_panels::{Cache, Outcome, begin, footer, hint, work}, network_security::{read, write, quote}, w_comum as wc};

#[derive(Clone, serde::Deserialize)]
struct Profile { name: String, id: String, server: String, tunnel: String, split: bool, all: bool }
static VPN: Cache<Vec<Profile>> = Cache::new();
static DIALING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
const PROFILE_READ: &str = "foreach($all in @($false,$true)){Get-VpnConnection -AllUserConnection:$all | ForEach-Object {[pscustomobject]@{name=$_.Name;id=[string]$_.Guid;server=$_.ServerAddress;tunnel=[string]$_.TunnelType;split=$_.SplitTunneling;all=$all}}}";
fn read_profiles() -> Outcome<Vec<Profile>> { read(PROFILE_READ) }
fn ras_error(code: u32) -> String { let mut text = [0u16; 1024]; unsafe { RasGetErrorStringW(code, &mut text); } format!("{} ({code})",from_w(&text)) }
fn connections() -> Outcome<Vec<RASCONNW>> {
    unsafe {
        let mut rows = vec![RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() }];
        let (mut bytes,mut count) = (size_of::<RASCONNW>() as u32,0);
        let mut code = RasEnumConnectionsW(Some(rows.as_mut_ptr()), &mut bytes, &mut count);
        if code == ERROR_BUFFER_TOO_SMALL {
            rows.resize(bytes as usize / size_of::<RASCONNW>() + 1, RASCONNW::default());
            rows[0].dwSize = size_of::<RASCONNW>() as u32;
            bytes = (rows.len() * size_of::<RASCONNW>()) as u32;
            code = RasEnumConnectionsW(Some(rows.as_mut_ptr()), &mut bytes, &mut count);
        }
        if code != 0 { return Err(ras_error(code)); }
        rows.truncate(count as usize);
        Ok(rows)
    }
}
fn matching(profile: &Profile) -> Outcome<Option<HRASCONN>> {
    Ok(connections()?.into_iter().find(|c| format!("{:?}",c.guidEntry).eq_ignore_ascii_case(profile.id.trim_matches(['{','}']))).map(|c|c.hrasconn))
}
fn phonebook(profile: &Profile) -> Vec<u16> {
    let root = if profile.all { "ProgramData" } else { "APPDATA" };
    wz(&std::path::Path::new(&std::env::var_os(root).unwrap_or_default()).join("Microsoft/Network/Connections/Pbk/rasphone.pbk").to_string_lossy())
}
fn fill<const N: usize>(field: &mut [u16;N], text: &str) -> Outcome<()> {
    let value: Vec<u16> = text.encode_utf16().collect();
    if value.len() >= N || text.contains('\0') { return Err(tr("Valor muito longo ou inválido.")); }
    field.fill(0); field[..value.len()].copy_from_slice(&value); Ok(())
}
struct Credentials { user: String, password: String }
impl Drop for Credentials { fn drop(&mut self) { for text in [&mut self.user,&mut self.password] { unsafe { for byte in text.as_bytes_mut() { std::ptr::write_volatile(byte,0); } } } } }
struct DialParams(RASDIALPARAMSW);
impl Drop for DialParams { fn drop(&mut self) { unsafe { for i in 0..size_of::<RASDIALPARAMSW>() { std::ptr::write_volatile((&mut self.0 as *mut RASDIALPARAMSW).cast::<u8>().add(i),0); } } } }
struct Eap(*mut RASEAPUSERIDENTITYW);
impl Drop for Eap { fn drop(&mut self) { if !self.0.is_null() { unsafe { RasFreeEapUserIdentityW(self.0); } } } }
unsafe extern "system" fn progress(_:u32, _:RASCONNSTATE, _:u32) {}
fn connect(profile: Profile, credentials: Option<Credentials>) -> Outcome<()> {
    let current=read_profiles()?.into_iter().find(|v|v.id.eq_ignore_ascii_case(&profile.id)).ok_or_else(||tr("Perfil VPN não encontrado."))?;
    if current.name != profile.name || current.server != profile.server || current.tunnel != profile.tunnel || current.all != profile.all { return Err(tr("O perfil mudou. Atualize e tente novamente.")); }
    if matching(&profile)?.is_some() { return Err(tr("VPN já conectado. Atualize a lista.")); }
    let book = phonebook(&profile);
    let mut params = DialParams(RASDIALPARAMSW { dwSize: size_of::<RASDIALPARAMSW>() as u32, ..Default::default() });
    fill(&mut params.0.szEntryName, &profile.name)?;
    let mut saved = BOOL(0);
    unsafe { RasGetEntryDialParamsW(pc(&book), &mut params.0, &mut saved); }
    fill(&mut params.0.szEntryName, &profile.name)?;
    if let Some(c) = &credentials {
        let (domain,user) = c.user.split_once('\\').unwrap_or(("",&c.user));
        fill(&mut params.0.szUserName,user)?; fill(&mut params.0.szDomain,domain)?; fill(&mut params.0.szPassword,&c.password)?;
    }
    let mut eap = Eap(std::ptr::null_mut());
    let code = unsafe { RasGetEapUserIdentityW(pc(&book), pc(&wz(&profile.name)), RASEAPF_NonInteractive, HWND::default(), &mut eap.0) };
    let mut extension = RASDIALEXTENSIONS { dwSize: size_of::<RASDIALEXTENSIONS>() as u32, ..Default::default() };
    if code == 0 && !eap.0.is_null() {
        if credentials.is_some() { return Err(tr("Este perfil usa identidade EAP salva. Use Conectar sem informar credenciais.")); }
        unsafe {
        extension.RasEapInfo = RASEAPINFO { dwSizeofEapInfo: (*eap.0).dwSizeofEapInfo, pbEapInfo: (*eap.0).pbEapInfo.as_mut_ptr() };
        params.0.szUserName = (*eap.0).szUserName;
    } } else if code != ERROR_INVALID_FUNCTION_FOR_ENTRY { return Err(if code==0 {tr("Resposta inválida do sistema.")}else{ras_error(code)}); }
    if code==ERROR_INVALID_FUNCTION_FOR_ENTRY && credentials.is_none() && !saved.as_bool() { return Err(tr("Use Conectar com credenciais para informar usuário e senha.")); }
    let mut handle = HRASCONN::default();
    DIALING.store(true,Ordering::SeqCst); CANCEL.store(false,Ordering::SeqCst); crate::rebuild();
    let result = (|| -> Outcome<()> { unsafe {
        let code = RasDialW(Some(&extension), pc(&book), &params.0, 0, Some(progress as *const std::ffi::c_void), &mut handle);
        if code != 0 { return Err(ras_error(code)); }
        let started = Instant::now();
        loop {
            if CANCEL.load(Ordering::SeqCst) { return Err(tr("Alteração cancelada.")); }
            let mut state = RASCONNSTATUSW { dwSize: size_of::<RASCONNSTATUSW>() as u32, ..Default::default() };
            let code = RasGetConnectStatusW(handle, &mut state);
            if code != 0 { return Err(ras_error(code)); }
            if state.dwError != 0 { return Err(ras_error(state.dwError)); }
            if state.rasconnstate == RASCS_Connected { return Ok(()); }
            if state.rasconnstate == RASCS_Disconnected { return Err(tr("VPN desconectado.")); }
            if started.elapsed() > Duration::from_secs(90) { return Err(tr("Tempo limite de conexão excedido.")); }
            std::thread::sleep(Duration::from_millis(200));
        }
    } })();
    if result.is_err() && !handle.0.is_null() { unsafe {
        RasHangUpW(handle);
        let start=Instant::now();
        loop { let mut state=RASCONNSTATUSW{dwSize:size_of::<RASCONNSTATUSW>() as u32,..Default::default()}; if RasGetConnectStatusW(handle,&mut state)!=0 || start.elapsed()>Duration::from_secs(15){break;} std::thread::sleep(Duration::from_millis(100)); }
    } }
    DIALING.store(false,Ordering::SeqCst);
    result
}
fn disconnect(profile: Profile) -> Outcome<()> {
    let Some(handle) = matching(&profile)? else { return Ok(()); };
    let code = unsafe { RasHangUpW(handle) };
    if code != 0 { return Err(ras_error(code)); }
    let start = Instant::now();
    while matching(&profile)?.is_some() { if start.elapsed() > Duration::from_secs(15) { return Err(tr("Tempo limite de conexão excedido.")); } std::thread::sleep(Duration::from_millis(200)); }
    Ok(())
}
fn selected(profile: &Profile) -> Outcome<String> {
    let id = crate::network_config::guid(&profile.id).ok_or_else(|| tr("Perfil VPN inválido."))?;
    Ok(format!("$p=@(Get-VpnConnection -AllUserConnection:${} | Where-Object {{[guid]$_.Guid -eq [guid]{}}});if($p.Count -ne 1){{throw 'Profile changed'}};if([string]$p[0].ConnectionStatus -ne 'Disconnected'){{throw 'Disconnect before editing'}};",profile.all,quote(&id)))
}
fn server_valid(text: &str) -> bool {
    if let Ok(ip) = text.parse::<std::net::IpAddr>() { return !ip.is_unspecified() && !ip.is_multicast(); }
    !text.is_empty() && text.len() <= 253 && text.trim_end_matches('.').split('.').all(|s| !s.is_empty() && s.len() <= 63 && !s.starts_with('-') && !s.ends_with('-') && s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'))
}
#[derive(Clone,Default)]
struct Draft { name: String, server: String, kind: i32, split: bool }
static DRAFT: Mutex<Option<Draft>> = Mutex::new(None);
fn draft() -> Draft { DRAFT.lock().unwrap().clone().unwrap_or_default() }
fn create_script(d: &Draft) -> Outcome<String> {
    if d.name.is_empty() || d.name.encode_utf16().count()>256 || d.name.chars().any(|c|c.is_control()||"[]\\/:*?\"<>|".contains(c)) || !server_valid(&d.server) || !(0..=1).contains(&d.kind) { return Err(tr("Nome ou servidor VPN inválido.")); }
    let (tunnel,auth)=if d.kind==1 {("Sstp","MSChapv2")}else{("Ikev2","Eap")};
    Ok(format!("Add-VpnConnection -Name {} -ServerAddress {} -TunnelType {tunnel} -AuthenticationMethod {auth} -EncryptionLevel Required -SplitTunneling:${} -Force | Out-Null",quote(&d.name),quote(&d.server),d.split))
}
pub fn new_profile() -> Page {
    let mut p = Page::default();
    let d = draft();
    let mut fields = Vec::new();
    for (label,server,value) in [("Nome",false,d.name),("Servidor",true,d.server)] {
        fields.push(button(label,"Editar…",move || {
            let d=draft(); let value=if server {d.server}else{d.name};
            crate::ask_text(&tr(label),"","OK",false,std::rc::Rc::new(move|text| { let mut d=draft();if server {d.server=text.trim().to_string()}else{d.name=text.trim().to_string()};*DRAFT.lock().unwrap()=Some(d);crate::rebuild(); }),&value);
        },&value));
    }
    fields.push(popup("Tipo de VPN", &["IKEv2","SSTP"],||draft().kind,|i|{let mut d=draft();d.kind=i;*DRAFT.lock().unwrap()=Some(d);}));
    fields.push(toggle("Túnel dividido",||draft().split,|on|{let mut d=draft();d.split=on;*DRAFT.lock().unwrap()=Some(d);},""));
    fields.push(button("Criar VPN","Criar",||{
        let d=draft();
        let script=match create_script(&d) {Ok(script)=>script,Err(e)=>{*VPN.error.lock().unwrap()=e;crate::rebuild();return;}};
        work(&VPN,read_profiles,move||write(&script,false));crate::go_back();
    },""));
    p.groups.push(g0(fields));footer(&mut p,&VPN,read_profiles);p
}
fn detail(id: &str) -> Page {
    let mut p=Page::default();
    let profile=VPN.value.lock().unwrap().as_ref().and_then(|rows|rows.iter().find(|r|r.id==id).cloned());
    let Some(v)=profile else {p.groups.push(g0(vec![hint("Perfil VPN não encontrado.")]));return p;};
    let handle=match matching(&v) {Ok(handle)=>handle,Err(e)=>{p.groups.push(g0(vec![hint(&e)]));footer(&mut p,&VPN,read_profiles);return p;}};
    let active=handle.is_some();
    let status=if let Some(handle)=handle {let mut state=RASCONNSTATUSW{dwSize:size_of::<RASCONNSTATUSW>() as u32,..Default::default()};let code=unsafe{RasGetConnectStatusW(handle,&mut state)};if code!=0 {"Indisponível"}else if state.rasconnstate==RASCS_Connected{"Conectado"}else{"Conectando…"}}else{"Não conectado"};
    p.groups.push(g0(vec![value_s("Nome",&v.name),value_s("Disponível para",if v.all {"Todos os usuários"}else{"Usuário atual"}),value_s("Servidor",&v.server),value_s("Tipo de VPN",&v.tunnel),value_s("Status",status)]));
    if !VPN.busy.load(Ordering::SeqCst) {
        let c=v.clone();
        p.groups.push(g0(vec![button("VPN",if active {"Desconectar"}else{"Conectar"},move||{let v=c.clone();work(&VPN,read_profiles,move||if active{disconnect(v)}else{connect(v,None)});},"")]));
        if !active {
            let c=v.clone();
            p.groups.push(g0(vec![button("Conectar com credenciais","Conectar…",move||{
                let v=c.clone();crate::ask_text(&tr("Usuário"),&tr("Usuário, domínio\\usuário ou endereço de e-mail."),"OK",false,std::rc::Rc::new(move|user|{
                    let v=v.clone();crate::ask_text(&tr("Senha"),"","Conectar",true,std::rc::Rc::new(move|password|{let v=v.clone();let credentials=Credentials{user:user.clone(),password};work(&VPN,read_profiles,move||connect(v,Some(credentials)));}),"");
                }),"");
            },"")]));
            let (c1,c2,c3)=(v.clone(),v.clone(),v.clone());
            p.groups.push(g0(vec![button("Servidor","Editar…",move||{
                let v=c1.clone();crate::ask_text(&tr("Servidor"),"","OK",false,std::rc::Rc::new(move|text|{
                    if !server_valid(text.trim()) {*VPN.error.lock().unwrap()=tr("Nome ou servidor VPN inválido.");crate::rebuild();return;}
                    let v=v.clone();work(&VPN,read_profiles,move||{let script=format!("{}Set-VpnConnection -Name $p[0].Name -AllUserConnection:${} -ServerAddress {} -Force | Out-Null",selected(&v)?,v.all,quote(text.trim()));write(&script,v.all)});
                }),&c1.server);
            },""),toggle("Túnel dividido",move||c2.split,move|on|{let v=c3.clone();work(&VPN,read_profiles,move||{let script=format!("{}Set-VpnConnection -Name $p[0].Name -AllUserConnection:${} -SplitTunneling:${on} -Force | Out-Null",selected(&v)?,v.all);write(&script,v.all)});},"")]));
            p.groups.push(g0(vec![button("Remover VPN","Remover",move||{if wc::confirma("Remover VPN?","O perfil VPN será removido."){let v=v.clone();work(&VPN,read_profiles,move||{let script=format!("{}Remove-VpnConnection -Name $p[0].Name -AllUserConnection:${} -Force",selected(&v)?,v.all);write(&script,v.all)});crate::go_back();}},"")]));
        }
    }
    if DIALING.load(Ordering::SeqCst) { p.groups.push(g0(vec![button("Conectando…","Cancelar",||CANCEL.store(true,Ordering::SeqCst),"")])); }
    footer(&mut p,&VPN,read_profiles);p
}
pub fn page() -> Page {
    begin(&VPN,read_profiles);let mut p=Page::default();let mut rows=Vec::new();
    p.groups.push(g0(vec![hint("Perfis VPN do sistema. WireGuard e OpenVPN usam seus próprios clientes.")]));
    if let Some(profiles)=VPN.value.lock().unwrap().clone(){for v in profiles{let id=v.id;rows.push(link_v(&v.name,move||{let id=id.clone();crate::push("VPN",std::rc::Rc::new(move||detail(&id)));},0xE705,C_BLUE,move||tr(if v.all {"Todos os usuários"}else{"Usuário atual"})));}}
    if rows.is_empty(){rows.push(hint("Nenhum perfil VPN encontrado."));}p.groups.push(g0(rows));
    if !VPN.busy.load(Ordering::SeqCst){p.groups.push(g0(vec![button("Adicionar VPN","Adicionar…",||{*DRAFT.lock().unwrap()=Some(Draft::default());push_page("Adicionar VPN",new_profile);},"")]));}
    if DIALING.load(Ordering::SeqCst){p.groups.push(g0(vec![button("Conectando…","Cancelar",||CANCEL.store(true,Ordering::SeqCst),"")]));}
    footer(&mut p,&VPN,read_profiles);p
}
pub fn prepare_capture(id:&str){if id=="vpn"{match read_profiles(){Ok(rows)=>*VPN.value.lock().unwrap()=Some(rows),Err(e)=>*VPN.error.lock().unwrap()=e}}}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn server_addresses(){for s in ["vpn.example.com","192.0.2.1","2001:db8::1"]{assert!(server_valid(s));}for s in ["https://vpn.example.com","bad host","x';exit","", "0.0.0.0"]{assert!(!server_valid(s));}}
    #[test]fn credential_limits(){let mut field=[0u16;16];assert!(fill(&mut field,"DOMAIN").is_ok());assert!(fill(&mut field,&"x".repeat(16)).is_err());assert!(fill(&mut field,"x\0y").is_err());}
    #[test]fn create_profile_with_literal_name(){
        let d=Draft{name:"ACME';throw 'oops';#".into(),server:"vpn.example.com".into(),kind:1,split:true};
        let script=create_script(&d).unwrap();
        let mock="function Add-VpnConnection{param($Name,$ServerAddress,$TunnelType,$AuthenticationMethod,$EncryptionLevel,[switch]$SplitTunneling,[switch]$Force)$script:created=@{name=$Name;server=$ServerAddress;kind=$TunnelType;split=$SplitTunneling.IsPresent}};";
        let rows=read::<serde_json::Value>(&format!("{mock}{script};$created")).unwrap();
        assert_eq!(rows[0]["name"],d.name);assert_eq!(rows[0]["server"],d.server);assert_eq!(rows[0]["kind"],"Sstp");assert_eq!(rows[0]["split"],true);
        assert!(create_script(&Draft{server:"bad host".into(),..d}).is_err());
    }
    #[test]#[ignore="reads VPN profiles and RAS handles without connecting"]fn read_system(){println!("VPN profiles: {}",read_profiles().unwrap().len());assert!(connections().is_ok());}
}
