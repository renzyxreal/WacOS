use std::{net::{IpAddr, Ipv4Addr}, sync::atomic::{AtomicBool, Ordering}};
use comum::{*, windows::{core::*, Win32::{Foundation::*, System::{Com::*, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}}}};
use crate::{modelo::*, paginas::*, w_comum as wc};

static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
pub struct Address { ip: Ipv4Addr, prefix: u8, gateway: Option<Ipv4Addr> }
fn usable(ip: Ipv4Addr) -> bool { !ip.is_unspecified() && !ip.is_multicast() && !ip.is_loopback() && !ip.is_broadcast() && ip.octets()[0] != 0 }
impl Address {
    fn parse(address: &str, gateway: &str) -> Option<Self> {
        let (ip, prefix) = address.trim().split_once('/')?;
        let ip: Ipv4Addr = ip.parse().ok()?;
        let prefix: u8 = prefix.parse().ok()?;
        if !(1..=32).contains(&prefix) || !usable(ip) { return None; }
        let mask = u32::MAX << (32 - prefix);
        let host = u32::from(ip) & !mask;
        if prefix < 31 && (host == 0 || host == !mask) { return None; }
        let gateway = if gateway.trim().is_empty() { None } else {
            let g: Ipv4Addr = gateway.trim().parse().ok()?;
            let host = u32::from(g) & !mask;
            if !usable(g) || g == ip || (u32::from(g) & mask) != (u32::from(ip) & mask)
                || (prefix < 31 && (host == 0 || host == !mask)) { return None; }
            Some(g)
        };
        Some(Self { ip, prefix, gateway })
    }
    fn mask(&self) -> Ipv4Addr { Ipv4Addr::from(u32::MAX << (32 - self.prefix)) }
}
fn dns(text: &str) -> Option<Vec<IpAddr>> {
    let mut result = Vec::new();
    for token in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|s| !s.is_empty()) {
        let ip: IpAddr = token.parse().ok()?;
        if ip.is_unspecified() || ip.is_multicast() || matches!(ip, IpAddr::V4(v) if v.is_broadcast()) { return None; }
        if !result.contains(&ip) { result.push(ip); }
    }
    (result.len() <= 8).then_some(result)
}
fn guid(text: &str) -> Option<String> {
    let text = text.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(text);
    (text.len() == 36 && text.bytes().enumerate().all(|(i,b)| if [8,13,18,23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })).then(|| format!("{{{text}}}"))
}

const SNAPSHOT: &str = r#"
$ErrorActionPreference='Stop'
$n=Get-CimInstance Win32_NetworkAdapterConfiguration | Where-Object { $_.SettingID -eq $id } | Select-Object -First 1
if (!$n) { exit 10 }
function Change($method,$arguments) {
    $r=Invoke-CimMethod -InputObject $n -MethodName $method -Arguments $arguments
    if ($r.ReturnValue -gt 1) { throw "Network configuration error $($r.ReturnValue)" }
    if ($r.ReturnValue -eq 1) { $script:restart=$true }
}
$restart=$false
"#;
fn ip_script(id: &str, address: Option<&Address>) -> Option<String> {
    let id = guid(id)?;
    let operation = match address {
        Some(a) => format!("Change 'EnableStatic' @{{IPAddress=[string[]]@('{}');SubnetMask=[string[]]@('{}')}}; Change 'SetGateways' @{{DefaultIPGateway=[string[]]@({})}}", a.ip, a.mask(), format!("'{}'", a.gateway.unwrap_or(a.ip))),
        None => "& netsh.exe interface ipv4 set address name=$($n.InterfaceIndex) source=dhcp; if($LASTEXITCODE -ne 0) { throw 'DHCP failed' }".into(),
    };
    Some(format!(r#"$id='{id}'
{SNAPSHOT}
$dhcp=$n.DHCPEnabled
$addresses=@();$masks=@()
for($i=0;$i -lt $n.IPAddress.Count;$i++) {{ if($n.IPAddress[$i] -notlike '*:*') {{ $addresses+=$n.IPAddress[$i];$masks+=$n.IPSubnet[$i] }} }}
$gateways=[string[]]@($n.DefaultIPGateway | Where-Object {{$_ -notlike '*:*'}})
try {{ {operation} }} catch {{
    try {{
        if($dhcp) {{ & netsh.exe interface ipv4 set address name=$($n.InterfaceIndex) source=dhcp; if($LASTEXITCODE -ne 0) {{ throw 'DHCP restore failed' }} }} else {{
            Change 'EnableStatic' @{{IPAddress=[string[]]$addresses;SubnetMask=[string[]]$masks}}
            if(!$gateways.Count) {{ $gateways=[string[]]@($addresses[0]) }}
            Change 'SetGateways' @{{DefaultIPGateway=$gateways}}
        }}
    }} catch {{ exit 21 }}
    exit 20
}}
if($restart) {{ exit 1 }}
exit 0"#))
}
fn dns_script(id: &str, servers: &[IpAddr]) -> Option<String> {
    let id = guid(id)?;
    let values = servers.iter().map(|ip| format!("'{ip}'")).collect::<Vec<_>>().join(",");
    let operation = if servers.is_empty() { "Set-DnsClientServerAddress -InterfaceIndex $n.InterfaceIndex -ResetServerAddresses".into() }
        else { format!("Set-DnsClientServerAddress -InterfaceIndex $n.InterfaceIndex -ServerAddresses @({values})") };
    Some(format!(r#"$id='{id}'
{SNAPSHOT}
$old=@()
foreach($family in @('IPv4','IPv6')) {{
    $service=if($family -eq 'IPv4') {{'Tcpip'}} else {{'Tcpip6'}}
    $key="HKLM:\SYSTEM\CurrentControlSet\Services\$service\Parameters\Interfaces\$id"
    $manual=(Get-ItemProperty $key -Name NameServer -ErrorAction SilentlyContinue).NameServer
    $old+=@{{Family=$family;Manual=$manual;Servers=@((Get-DnsClientServerAddress -InterfaceIndex $n.InterfaceIndex -AddressFamily $family).ServerAddresses)}}
}}
try {{ {operation} }} catch {{
    try {{ foreach($item in $old) {{
        $adapterDns=Get-DnsClientServerAddress -InterfaceIndex $n.InterfaceIndex -AddressFamily $item.Family
        if($item.Manual) {{ $adapterDns | Set-DnsClientServerAddress -ServerAddresses $item.Servers }} else {{ $adapterDns | Set-DnsClientServerAddress -ResetServerAddresses }}
    }} }} catch {{ exit 21 }}
    exit 20
}}
exit 0"#))
}
fn message(text: &str) { app2d::message_box(&tr(text), &tr("TCP/IP e DNS"), MB_OK | MB_ICONINFORMATION); }
fn apply(script: Option<String>) {
    if crate::modo_foto() || BUSY.load(Ordering::Relaxed) { return; }
    let Some(script) = script else { message("Adaptador não encontrado."); return };
    if !wc::confirma("Aplicar ajustes de rede?", "A conexão pode cair. Confirme o endereço, a máscara e o roteador antes de continuar.") { return; }
    if BUSY.swap(true, Ordering::Relaxed) { return; }
    crate::rebuild();
    std::thread::spawn(move || {
        let result = unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
            let args = wz(&wc::ps_encoded(&script));
            let mut se = SHELLEXECUTEINFOW { cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: w!("runas"), lpFile: w!("powershell.exe"), lpParameters: pc(&args), nShow: SW_HIDE.0, ..Default::default() };
            let result = if ShellExecuteExW(&mut se).is_ok() && !se.hProcess.is_invalid() {
                WaitForSingleObject(se.hProcess, INFINITE);
                let mut code = 99;
                let _ = GetExitCodeProcess(se.hProcess, &mut code);
                let _ = CloseHandle(se.hProcess);
                code
            } else { GetLastError().0 };
            if com { CoUninitialize(); }
            result
        };
        BUSY.store(false, Ordering::Relaxed);
        crate::na_interface(Box::new(move || {
            message(match result {
                0 => "Ajustes de rede salvos.", 1 => "Ajustes salvos. Reinicie o computador para concluir.",
                1223 => "Alteração cancelada.", 10 => "Adaptador não encontrado.",
                20 => "Não foi possível aplicar. Os ajustes anteriores foram restaurados.",
                21 => "Não foi possível restaurar a rede. Verifique os ajustes do adaptador.",
                _ => "Não foi possível salvar os ajustes de rede.",
            });
            crate::rebuild();
        }));
    });
}
pub fn page() -> Page {
    let mut rows = Vec::new();
    for adapter in crate::sistema::interfaces() {
        let name = adapter.name.clone();
        rows.push(link(&adapter.name, move || {
            let name = name.clone();
            let title = name.clone();
            crate::push(&title, std::rc::Rc::new(move || crate::w_rede::detalhe(&name)));
        }, 0xE839, C_BLUE));
    }
    if rows.is_empty() { rows.push(note("Nenhum adaptador de rede encontrado.")); }
    let mut p = Page::default();
    p.groups.push(g(rows, "Adaptadores", ""));
    p
}
pub fn group(d: &crate::w_rede::Detalhe) -> Group {
    let (id, manual_id, dns_id, auto_dns_id) = (d.id.clone(), d.id.clone(), d.id.clone(), d.id.clone());
    let address = d.ipv4.first().map(|ip| format!("{ip}/{}", d.prefix)).unwrap_or_default();
    let gateway = d.gateway.iter().find(|ip| !ip.contains(':')).cloned().unwrap_or_default();
    let servers = d.dns.join(", ");
    if BUSY.load(Ordering::Relaxed) { return g0(vec![note("Salvando ajustes de rede…")]); }
    g(vec![
        button("Configurar IPv4", "DHCP", move || apply(ip_script(&id, None)), "Obter endereço e roteador automaticamente"),
        button("IPv4 manual", "Editar…", move || {
            let (id, gateway) = (manual_id.clone(), gateway.clone());
            crate::ask_text(&tr("IPv4 manual"), &tr("Endereço/prefixo, por exemplo 192.168.1.50/24"), "OK", false, std::rc::Rc::new(move |address| {
                if Address::parse(&address, "").is_none() { message("Endereço IPv4 ou prefixo inválido."); return; }
                let id = id.clone();
                crate::ask_text(&tr("Roteador"), &tr("Endereço do roteador; deixe vazio para uma rede local."), "OK", false, std::rc::Rc::new(move |gateway| {
                    match Address::parse(&address, &gateway) { Some(a) => apply(ip_script(&id, Some(&a))), None => message("Endereço IPv4, prefixo ou roteador inválido.") }
                }), &gateway);
            }), &address);
        }, ""),
        button("Servidores DNS", "Editar…", move || {
            let id = dns_id.clone();
            crate::ask_text(&tr("Servidores DNS"), &tr("Endereços IPv4 ou IPv6 separados por vírgula. Vazio: automático."), "OK", false, std::rc::Rc::new(move |text| {
                match dns(&text) { Some(servers) => apply(dns_script(&id, &servers)), None => message("Servidor DNS inválido. Use até oito endereços IP.") }
            }), &servers);
        }, ""),
        button("DNS automático", "Restaurar", move || apply(dns_script(&auto_dns_id, &[])), "Usar os servidores fornecidos pela rede"),
    ], "TCP/IP e DNS", "")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn ipv4_validation() {
        assert!(Address::parse("192.168.1.5/24", "192.168.1.1").is_some());
        for (ip, gateway) in [("192.168.1.0/24",""), ("192.168.1.255/24",""), ("127.0.0.1/8",""), ("1.2.3.4/33",""), ("192.168.1.5/24","192.168.2.1"), ("192.168.1.5/24","192.168.1.5")] { assert!(Address::parse(ip,gateway).is_none()); }
        assert_eq!(Address::parse("10.0.0.1/31", "10.0.0.0").unwrap().mask(), Ipv4Addr::new(255,255,255,254));
    }
    #[test] fn dns_validation() {
        assert_eq!(dns("1.1.1.1, 2606:4700:4700::1111;1.1.1.1").unwrap().len(),2);
        assert_eq!(dns(""),Some(vec![]));
        for value in ["0.0.0.0", "::", "224.0.0.1", "1.1.1.1;exit", "dns.example.com"] { assert!(dns(value).is_none()); }
    }
    #[test] fn scripts_reject_adapter_injection() {
        assert!(ip_script("';exit;#",None).is_none());
        assert!(dns_script("';exit;#",&[]).is_none());
        let id="{12345678-1234-1234-1234-123456789ABC}";
        assert!(ip_script(id,None).unwrap().contains("source=dhcp"));
        assert!(dns_script(id,&[]).unwrap().contains("ResetServerAddresses"));
    }
    #[test]
    #[ignore = "runs PowerShell with mocked network commands; does not change adapters"]
    fn apply_and_rollback() {
        use std::os::windows::process::CommandExt;
        let id="{12345678-1234-1234-1234-123456789ABC}";
        let mocks = r#"
$calls=0
function Get-CimInstance { [pscustomobject]@{SettingID='{12345678-1234-1234-1234-123456789ABC}';InterfaceIndex=7;DHCPEnabled=$false;IPAddress=@('192.168.1.5','::1');IPSubnet=@('255.255.255.0','128');DefaultIPGateway=@('192.168.1.1')} }
function Invoke-CimMethod { param($InputObject,$MethodName,$Arguments)
    $script:calls++
    if(($fail -eq 1 -and $script:calls -eq 1) -or $fail -eq 2 -or ($fail -eq 3 -and $script:calls -eq 2)) { return @{ReturnValue=91} }
    return @{ReturnValue=0}
}
function netsh.exe { $global:LASTEXITCODE=0 }
function Get-ItemProperty { param($Path,$Name,$ErrorAction) @{NameServer='1.1.1.1'} }
function Get-DnsClientServerAddress { param($InterfaceIndex,$AddressFamily) [pscustomobject]@{ServerAddresses=@('1.1.1.1')} }
function Set-DnsClientServerAddress { [CmdletBinding()] param($InterfaceIndex,$ServerAddresses,[switch]$ResetServerAddresses,[Parameter(ValueFromPipeline)]$InputObject)
    process { $script:calls++;if($fail -and ($script:calls -eq 1 -or $fail -eq 2)) { throw 'simulated failure' } }
}
"#;
        let a=Address::parse("192.168.1.6/24","192.168.1.1").unwrap();
        for script in [ip_script(id,Some(&a)).unwrap(), dns_script(id,&dns("1.1.1.1,::1").unwrap()).unwrap(), dns_script(id,&[]).unwrap()] {
            for (fail, expected) in [(0,0),(1,20),(2,21)] {
                let script=format!("$fail={fail}\n{mocks}\n{script}");
                let status=std::process::Command::new("powershell.exe").args(wc::ps_encoded(&script).split(' ')).creation_flags(0x08000000).status().unwrap();
                assert_eq!(status.code(),Some(expected));
            }
        }
        let status=std::process::Command::new("powershell.exe").args(wc::ps_encoded(&format!("$fail=3\n{mocks}\n{}",ip_script(id,Some(&a)).unwrap())).split(' ')).creation_flags(0x08000000).status().unwrap();
        assert_eq!(status.code(),Some(20));
        let status=std::process::Command::new("powershell.exe").args(wc::ps_encoded(&format!("$fail=0\n{mocks}\n{}",ip_script(id,None).unwrap())).split(' ')).creation_flags(0x08000000).status().unwrap();
        assert!(status.success());
    }
}
