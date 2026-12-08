//! Os widgets novos da mesa (Sistema, Bateria, Lembretes, Hoje, Apps, Timers, Controles, Notícias e Foto) e os minis
//! (Data, Disco, Lixeira, Sol, Bluetooth e Foto; quatro cabem na casa de um pequeno): o desenho, os dados e os cliques. A grade, as janelas e o menu ficam em widgets.rs. Todos nascem desligados, e desligado nenhum lê
//! nada: um relógio de 2 s (T_NOVOS) só existe com algum deles ligado, e o que custa só é lido com o widget à mostra.
//! Disco, Lixeira, fotos, ícones e notícias são lidos numa thread; o resultado volta por shell::na_interface.
//! Só o de Notícias usa a internet (o RSS da fonte escolhida, a cada 30 min).
//! No modo foto os dados são sempre de exemplo, nunca os da pessoa.

use super::*;
use comum::app2d::{day_start, from_min, now_min, unesc, weekday_short};
use comum::windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use comum::windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use comum::windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use comum::windows::Win32::System::Threading::GetSystemTimes;

#[path = "widgets_vidro.rs"]
pub mod liq;

pub const T_NOVOS: usize = 3;
const AZUL: Cor = Cor { r: 0.04, g: 0.52, b: 1.0, a: 1.0 };
const VERDE: Cor = Cor { r: 0.19, g: 0.82, b: 0.35, a: 1.0 };
const ROXO: Cor = Cor { r: 0.75, g: 0.35, b: 0.95, a: 1.0 };
const CINZA: Cor = Cor { r: 0.56, g: 0.56, b: 0.58, a: 1.0 };
/// os minutos dos botões do widget de timers
const MINUTOS: [u32; 4] = [1, 5, 15, 30];
/// (chave, nome, endereço) das fontes de notícias prontas
const FONTES: [(&str, &str, &str); 3] = [("g1", "G1", "https://g1.globo.com/rss/g1/"), ("bbcbr", "BBC News Brasil", "https://feeds.bbci.co.uk/portuguese/rss.xml"), ("bbc", "BBC News", "https://feeds.bbci.co.uk/news/rss.xml")];
const IMAGENS: &str = "*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.heic;*.tif;*.tiff";

#[derive(Clone, Debug, PartialEq)]
struct Lembrete {
    id: i32,
    titulo: String,
    data: i64,
    cor: i32,
    repete: bool,
}
#[derive(Clone, Debug, PartialEq)]
struct Evento {
    ini: i64,
    fim: i64,
    dia: bool,
    titulo: String,
    cor: i32,
}
struct Noticia {
    titulo: String,
    link: String,
    /// só no Tahoe; nunca vai para o disco
    foto: Option<ui::Img>,
}
struct AppW {
    /// o alvo guardado em widget.apps.lista
    alvo: String,
    nome: String,
    w: u32,
    h: u32,
    px: Vec<u8>,
}
#[derive(Default)]
struct FotoW {
    caminho: String,
    img: Option<ui::Img>,
    /// quando a foto foi tirada, por extenso
    data: String,
    /// a escolha (arquivo e rodízio) que está na tela ou sendo lida
    chave: String,
    em: u64,
    lendo: bool,
}
#[derive(Default)]
struct Dados {
    cpu: i32,
    mem: i32,
    /// memória em uso e total, em GB
    mem_gb: (f32, f32),
    cpu0: (u64, u64),
    /// bytes livres e total do disco do Windows
    disco: (u64, u64),
    disco_em: u64,
    /// (nome, carga, carregando, símbolo)
    baterias: Vec<(String, i32, bool, &'static str)>,
    bt_em: u64,
    lembretes: Vec<Lembrete>,
    lemb_mt: Option<std::time::SystemTime>,
    lemb_min: i64,
    /// o que acabou de ser concluído aqui: aparece marcado até a próxima leitura
    feito: i32,
    eventos: Vec<Evento>,
    ev_mt: Option<std::time::SystemTime>,
    ev_min: i64,
    apps: Vec<AppW>,
    apps_chave: String,
    noticias: Vec<Noticia>,
    not_fonte: String,
    /// as que já apareceram (título, link), a mais antiga primeiro; só na memória
    not_vistas: Vec<(String, String)>,
    /// quando buscar de novo (GetTickCount64)
    not_prox: u64,
    not_lendo: bool,
    not_erro: bool,
    fotos: [FotoW; 2],
    vol: f32,
    mudo: bool,
    vol_lendo: bool,
    vol_pintado: f64,
    radio: i32,
    radio_pedido: bool,
    /// itens na Lixeira (-1: ainda não lido)
    lixeira: i64,
    lix_em: u64,
    timer_na_tela: bool,
    exemplo: bool,
}
static D: Global<Option<Dados>> = Global::new(None);
fn d() -> &'static mut Dados {
    D.get().get_or_insert_with(|| Dados { feito: -1, lixeira: -1, radio: -2, ..Default::default() })
}

// ================= a lista
pub fn lista() -> Vec<Widget> {
    vec![
        Widget::new(Kind::Sistema, "sistema", "Sistema", MEDIUM, SMALL),
        Widget::new(Kind::Bateria, "bateria", "Bateria", SMALL, SMALL),
        Widget::new(Kind::Lembretes, "lembretes", "Lembretes", SMALL, SMALL),
        Widget::new(Kind::Hoje, "hoje", "Hoje", MEDIUM, SMALL),
        Widget::new(Kind::Apps, "apps", "Apps", SMALL, SMALL),
        Widget::new(Kind::Timers, "timers", "Timers", SMALL, SMALL),
        Widget::new(Kind::Controles, "controles", "Controles", SMALL, SMALL),
        Widget::new(Kind::Noticias, "noticias", "Notícias", MEDIUM, LARGE),
        Widget::new(Kind::Foto, "foto", "Foto", SMALL, SMALL),
        Widget::new(Kind::MiniData, "mini_data", "Data", MINI, MINI),
        Widget::new(Kind::MiniDisco, "mini_disco", "Disco", MINI, MINI),
        Widget::new(Kind::MiniLixeira, "mini_lixeira", "Lixeira", MINI, MINI),
        Widget::new(Kind::MiniSol, "mini_sol", "Sol", MINI, MINI),
        Widget::new(Kind::MiniBluetooth, "mini_bluetooth", "Bluetooth", MINI, MINI),
        Widget::new(Kind::MiniFoto, "mini_foto", "Foto", MINI, MINI),
    ]
}
pub fn mini(k: Kind) -> bool {
    matches!(k, Kind::MiniData | Kind::MiniDisco | Kind::MiniLixeira | Kind::MiniSol | Kind::MiniBluetooth | Kind::MiniFoto)
}
pub fn novo(k: Kind) -> bool {
    !matches!(k, Kind::World | Kind::Weather | Kind::Clock | Kind::Calendar | Kind::Sun | Kind::Digital | Kind::Moon | Kind::Notes | Kind::Music)
}
pub fn tem_tamanho(k: Kind, t: char) -> bool {
    !(t == 'g' && matches!(k, Kind::Timers | Kind::Controles))
}
pub fn tamanho_padrao(k: Kind) -> char {
    match k {
        Kind::Noticias => 'g',
        Kind::Sistema | Kind::Hoje => 'm',
        _ => 'p',
    }
}
/// no modo claro: vidro (como o relógio), ou o cartão branco do Mac
pub fn de_vidro(k: Kind) -> bool {
    matches!(k, Kind::Apps | Kind::Timers | Kind::Controles | Kind::MiniBluetooth)
}
pub fn casa_padrao(k: Kind) -> (i32, i32) {
    match k {
        Kind::Sistema => (3, 0),
        Kind::Bateria => (4, 1),
        Kind::Lembretes => (2, 2),
        Kind::Hoje => (3, 2),
        Kind::Apps => (5, 0),
        Kind::Timers => (5, 1),
        Kind::Controles => (5, 2),
        Kind::Noticias => (6, 0),
        Kind::Foto => (6, 2),
        // os minis contam meias casas: os quatro primeiros juntos, os outros dois na casa de baixo
        Kind::MiniData => (9, 2),
        Kind::MiniDisco => (8, 2),
        Kind::MiniLixeira => (9, 3),
        Kind::MiniSol => (8, 3),
        Kind::MiniBluetooth => (9, 4),
        _ => (8, 4),
    }
}

// ================= leitura dos arquivos dos apps (funções puras: os testes usam textos de exemplo)
fn linhas(txt: &str) -> impl Iterator<Item = Vec<&str>> {
    txt.trim_start_matches('\u{feff}').lines().map(|l| l.trim_end_matches('\r').split('\t').collect())
}
/// os pendentes: com data primeiro (o mais atrasado no topo), depois os sem data, na ordem do app
fn le_lembretes(txt: &str) -> Vec<Lembrete> {
    let num = |s_: &str| s_.parse::<i64>().unwrap_or(0);
    let cores: Vec<(i64, i32)> = linhas(txt).filter(|c| c.len() >= 4 && c[0] == "L").map(|c| (num(c[1]), num(c[3]) as i32)).collect();
    let mut v: Vec<Lembrete> = linhas(txt)
        .filter(|c| c.len() >= 8 && c[0] == "R" && c[3] != "1")
        .map(|c| {
            let lista = num(c[2]);
            Lembrete { id: num(c[1]) as i32, titulo: unesc(c[5]).replace('\n', " "), data: num(c[4]), cor: cores.iter().find(|x| x.0 == lista).map_or(0, |x| x.1), repete: num(c[4]) != 0 && c.get(8).is_some_and(|r| num(r) != 0) }
        })
        .collect();
    v.sort_by_key(|l| if l.data == 0 { i64::MAX } else { l.data });
    v
}
/// o texto com o lembrete marcado como feito; só o campo dele muda. None: não existe, já está feito ou se repete (a
/// próxima data é o app que calcula)
fn conclui(txt: &str, id: i32) -> Option<String> {
    let mut achou = false;
    let novo = txt
        .split_inclusive('\n')
        .map(|l| {
            let c: Vec<&str> = l.splitn(5, '\t').collect();
            if achou || c.len() < 5 || c[0].trim_start_matches('\u{feff}') != "R" || c[1].parse() != Ok(id) || c[3] == "1" {
                return l.to_string();
            }
            let todos: Vec<&str> = l.trim_end().split('\t').collect();
            if todos[4] != "0" && todos.get(8).is_some_and(|r| !r.is_empty() && *r != "0") {
                return l.to_string();
            }
            achou = true;
            format!("{}\t{}\t{}\t1\t{}", c[0], c[1], c[2], c[4])
        })
        .collect();
    achou.then_some(novo)
}
/// os eventos que ainda não acabaram e começam antes de `ate` (minutos desde 1970), sem os calendários desligados
fn le_eventos(txt: &str, agora: i64, ate: i64) -> Vec<Evento> {
    let fora: Vec<&str> = linhas(txt).filter(|c| c.len() >= 5 && c[0] == "C" && c[4] == "0").map(|c| c[1]).collect();
    let mut v: Vec<Evento> = linhas(txt)
        .filter(|c| c.len() >= 6 && c[0] == "E" && !c.get(8).is_some_and(|k| fora.contains(k)))
        .filter_map(|c| {
            let (ini, fim) = (c[2].parse::<i64>().ok()?, c[3].parse::<i64>().ok()?);
            (fim.max(ini + 1) > agora && ini < ate).then(|| Evento { ini, fim: fim.max(ini + 1), dia: c[4] == "1", titulo: unesc(c[5]).replace('\n', " "), cor: c.get(6).and_then(|x| x.parse().ok()).unwrap_or(0) })
        })
        .collect();
    v.sort_by_key(|e| (e.ini, !e.dia));
    v
}
/// o começo do dia seguinte (36 h depois é sempre o meio dele, mesmo com um dia de 23 h ou 25 h)
fn dia_seguinte(dia: i64) -> i64 {
    day_start(dia + 36 * 60)
}
fn no_dia(e: &Evento, dia: i64) -> bool {
    e.ini < dia_seguinte(dia) && e.fim > dia
}
fn arquivo(nome: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Shell").join(nome)
}
fn mudado(nome: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(arquivo(nome)).and_then(|m| m.modified()).ok()
}

// ================= notícias (RSS ou Atom)
fn sem_marcas(s_: &str) -> String {
    let s_ = s_.trim();
    let s_ = s_.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")).unwrap_or(s_);
    let (mut o, mut resto) = (String::new(), s_);
    while let Some(p) = resto.find(['&', '<']) {
        o.push_str(&resto[..p]);
        resto = &resto[p..];
        if resto.starts_with('<') {
            match resto.find('>') {
                Some(f) => resto = &resto[f + 1..],
                None => break,
            }
            continue;
        }
        // uma entidade curta, ou só um & solto
        let fim = resto.char_indices().take(10).find(|x| x.1 == ';').map(|x| x.0);
        let ch = fim.and_then(|f| match &resto[1..f] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            e => {
                let n = e.strip_prefix('#')?;
                match n.strip_prefix(['x', 'X']) {
                    Some(hx) => u32::from_str_radix(hx, 16).ok(),
                    None => n.parse().ok(),
                }
                .and_then(char::from_u32)
            }
        });
        match (ch, fim) {
            (Some(ch), Some(f)) => {
                o.push(ch);
                resto = &resto[f + 1..];
            }
            _ => {
                o.push('&');
                resto = &resto[1..];
            }
        }
    }
    if !resto.starts_with('<') {
        o.push_str(resto);
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// o conteúdo da primeira <marca …>…</marca>
fn dentro<'a>(x: &'a str, marca: &str) -> Option<&'a str> {
    let abre = format!("<{marca}");
    let mut p = 0;
    loop {
        let a = p + x[p..].find(&abre)?;
        let r = &x[a + abre.len()..];
        if r.starts_with(['>', ' ', '\t', '\r', '\n']) {
            let i = r.find('>')?;
            let f = r.find(&format!("</{marca}>"))?;
            return r.get(i + 1..f);
        }
        p = a + abre.len();
    }
}
fn link_de(x: &str) -> Option<String> {
    let rss = dentro(x, "link").map(sem_marcas).unwrap_or_default();
    let l = if rss.is_empty() {
        // Atom: <link href="…"/>
        let a = &x[x.find("<link")?..];
        let a = &a[..a.find('>')?];
        let h = &a[a.find("href=")? + 5..];
        let q = h.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        sem_marcas(h[1..].split(q).next()?)
    } else {
        rss
    };
    // o texto vem da internet e vai para o ShellExecute: só endereço da web, nunca arquivo ou outro protocolo
    let b = l.to_ascii_lowercase();
    ((b.starts_with("https://") || b.starts_with("http://")) && !l.contains(['"', ' ', '\\']) && !l.chars().any(char::is_control)).then_some(l)
}
/// o valor de um atributo dentro de uma marca
fn atributo(marca: &str, nome: &str) -> Option<String> {
    let mut p = 0;
    loop {
        let a = p + marca[p..].find(nome)?;
        p = a + nome.len();
        // " url=" e não "thumburl="
        let sozinho = marca[..a].ends_with(char::is_whitespace);
        if let Some(v) = marca[p..].trim_start().strip_prefix('=').map(str::trim_start).filter(|_| sozinho) {
            let q = v.chars().next().filter(|x| *x == '"' || *x == '\'')?;
            return Some(sem_marcas(v[1..].split(q).next()?));
        }
    }
}
/// a imagem da matéria (media:content, media:thumbnail, enclosure ou a primeira <img> do texto); só https
fn imagem_de(x: &str) -> Option<String> {
    // o texto da matéria vem em CDATA ou com as marcas escapadas
    let solto = x.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
    for (t, marca, nome) in [(x, "<media:content", "url"), (x, "<media:thumbnail", "url"), (x, "<enclosure", "url"), (solto.as_str(), "<img", "src")] {
        for p in t.split(marca).skip(1) {
            let m = &p[..p.find('>').unwrap_or(p.len())];
            if m.contains("\"video") || m.contains("\"audio") {
                continue;
            }
            if let Some(u) = atributo(m, nome).filter(|u| parte_url(u).is_some()) {
                return Some(u);
            }
        }
    }
    None
}
/// baixa e reduz a foto de uma matéria (só na memória)
fn baixa_foto(url: &str) -> Option<ui::Img> {
    let (host, path) = parte_url(url)?;
    let b = comum::rede::get(&host, &path, "ShellProprio/1.0", 4 * 1024 * 1024)?;
    if foto_da_web(&b) {
        ui::load_photo_mem(&b, 400)
    } else {
        None
    }
}
/// JPEG, PNG ou WebP: só os formatos comuns da web passam pelo decodificador do Windows
fn foto_da_web(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF]) || b.starts_with(b"\x89PNG\r\n\x1a\n") || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"))
}
/// as manchetes: (título, link, endereço da imagem)
fn le_rss(x: &str) -> Vec<(String, String, Option<String>)> {
    let marca = if x.contains("<item") { "item" } else { "entry" };
    let (abre, fecha) = (format!("<{marca}"), format!("</{marca}>"));
    let (mut v, mut resto): (Vec<(String, String, Option<String>)>, &str) = (Vec::new(), x);
    while v.len() < 60 {
        let Some(a) = resto.find(&abre) else { break };
        let Some(f) = resto[a..].find(&fecha) else { break };
        let um = &resto[a..a + f];
        resto = &resto[a + f + fecha.len()..];
        if let (Some(t), Some(l)) = (dentro(um, "title").map(sem_marcas).filter(|t| !t.is_empty()), link_de(um)) {
            if !v.iter().any(|n| n.1 == l) {
                v.push((t.chars().take(300).collect(), l, imagem_de(um)));
            }
        }
    }
    v
}
/// dois títulos do mesmo assunto: começam com as mesmas quatro palavras ("Previsão do tempo hoje para...") ou têm quase as
/// mesmas palavras
fn parecidos(a: &str, b: &str) -> bool {
    let p = |t: &str| t.to_lowercase().split(|x: char| !x.is_alphanumeric()).filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>();
    let (a, b) = (p(a), p(b));
    if a == b || (a.len() >= 4 && b.len() >= 4 && a[..4] == b[..4]) {
        return true;
    }
    // só as palavras com mais de três letras contam
    let longas = |v: &[String]| v.iter().filter(|x| x.chars().count() > 3).cloned().collect::<std::collections::HashSet<_>>();
    let (a, b) = (longas(&a), longas(&b));
    let comuns = a.intersection(&b).count();
    comuns >= 3 && comuns * 10 >= a.union(&b).count() * 6
}
/// tira as de mesmo assunto e de mesma imagem, e deixa no fim as que já apareceram (a vista há mais tempo primeiro)
fn escolhe_noticias(v: Vec<(String, String, Option<String>)>, vistas: &[(String, String)]) -> Vec<(String, String, Option<String>)> {
    let mut r: Vec<(String, String, Option<String>)> = Vec::new();
    for n in v {
        if !r.iter().any(|x| parecidos(&x.0, &n.0) || (n.2.is_some() && x.2 == n.2)) {
            r.push(n);
        }
    }
    r.sort_by_cached_key(|n| vistas.iter().rposition(|x| x.1 == n.1 || parecidos(&x.0, &n.0)).map_or(0, |i| i + 1));
    r
}
/// a foto em 8 por 8, para comparar
fn miniatura(i: &ui::Img) -> Vec<f32> {
    let (w_, h) = (i.w as usize, i.h as usize);
    let (mut soma, mut n) = (vec![0.0f32; 192], [0.0f32; 64]);
    for (p, q) in i.px.chunks_exact(4).enumerate().take(w_ * h) {
        let k = (p / w_) * 8 / h * 8 + (p % w_) * 8 / w_;
        n[k] += 1.0;
        for c_ in 0..3 {
            soma[k * 3 + c_] += q[c_] as f32;
        }
    }
    soma.iter().enumerate().map(|(k, x)| x / n[k / 3].max(1.0)).collect()
}
fn mesma_foto(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / (a.len().max(1) as f32) < 12.0
}
/// as doze da lista; as quatro primeiras com fotos diferentes entre si. A de foto repetida dá lugar à próxima e vai para
/// depois delas, sem foto
fn com_fotos(v: Vec<(String, String, Option<String>)>, mut baixa: impl FnMut(&str) -> Option<ui::Img>) -> Vec<Noticia> {
    let (mut r, mut fim, mut minis, mut baixadas): (Vec<Noticia>, Vec<Noticia>, Vec<Vec<f32>>, i32) = Default::default();
    for (titulo, link, u) in v {
        let mut n = Noticia { titulo, link, foto: None };
        if let Some(u) = u.filter(|_| r.len() < 4 && baixadas < 10) {
            baixadas += 1;
            if let Some(i) = baixa(&u) {
                let m = miniatura(&i);
                if minis.iter().any(|x| mesma_foto(x, &m)) {
                    fim.push(n);
                    continue;
                }
                minis.push(m);
                n.foto = Some(i);
            }
        }
        // com as quatro no lugar, as repetidas voltam antes do resto
        if r.len() == 4 {
            r.append(&mut fim);
        }
        r.push(n);
    }
    r.append(&mut fim);
    r.truncate(12);
    r
}
/// "https://servidor/caminho" em (servidor, caminho); só https
fn parte_url(u: &str) -> Option<(String, String)> {
    let u = u.trim();
    let r = u.get(..8).filter(|p| p.eq_ignore_ascii_case("https://")).map(|_| &u[8..])?;
    let (h, p) = r.find('/').map_or((r, "/"), |i| (&r[..i], &r[i..]));
    let ok = h.contains('.') && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && p.len() < 1000 && !p.chars().any(|c| c.is_control() || c == ' ');
    ok.then(|| (h.to_string(), p.to_string()))
}
/// a fonte escolhida: (chave, nome, endereço)
fn fonte() -> (String, String, String) {
    let f = shell::setting("widget.noticias.fonte", "");
    if let Some((h, _)) = parte_url(&f) {
        return (f.clone(), h.trim_start_matches("www.").to_string(), f);
    }
    let x = FONTES.iter().find(|x| x.0 == f).unwrap_or(&FONTES[if idioma::pt() { 0 } else { 2 }]);
    (x.0.into(), x.1.into(), x.2.into())
}
fn busca_noticias() {
    let (chave, _, url) = fonte();
    let dd = d();
    if dd.not_lendo {
        return;
    }
    let Some((host, path)) = parte_url(&url) else { return };
    if dd.not_fonte != chave {
        dd.noticias.clear();
        dd.not_erro = false;
        dd.not_fonte = chave.clone();
    }
    dd.not_lendo = true;
    let (fotos, vistas) = (liquid::on(), dd.not_vistas.clone());
    std::thread::spawn(move || {
        let corpo = comum::rede::get(&host, &path, "ShellProprio/1.0", 1024 * 1024).unwrap_or_default();
        let ini = String::from_utf8_lossy(&corpo[..corpo.len().min(200)]).to_lowercase();
        let txt = if ini.contains("iso-8859-1") || ini.contains("windows-1252") { corpo.iter().map(|&b| b as char).collect() } else { String::from_utf8_lossy(&corpo).into_owned() };
        let ci = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let v: Vec<Noticia> = com_fotos(escolhe_noticias(le_rss(&txt), &vistas), |u| if fotos { baixa_foto(u) } else { None });
        if ci.is_ok() {
            unsafe { CoUninitialize() };
        }
        log!("widgets: {} notícias de {host}, {} fotos", v.len(), v.iter().filter(|n| n.foto.is_some()).count());
        shell::na_interface(Box::new(move || {
            let dd = d();
            dd.not_lendo = false;
            if !ligado(Kind::Noticias) {
                return; // desligado no meio: as fotos são descartadas
            }
            if dd.not_fonte != fonte().0 {
                dd.not_prox = 0; // trocou de fonte no meio: busca a nova no próximo passo
                return;
            }
            dd.not_erro = v.is_empty();
            // sem resposta: fica com as antigas e tenta de novo em 5 min
            dd.not_prox = unsafe { GetTickCount64() } + if v.is_empty() { 5 } else { 30 } * 60000;
            if !v.is_empty() {
                dd.noticias = v;
                // as que cabem no widget contam como vistas: na próxima busca, as outras vêm antes
                let n = s().w.iter().find(|w| w.kind == Kind::Noticias).map_or(0, |w| casas_noticias(w.w, w.h).len());
                for x in dd.noticias.iter().take(n) {
                    dd.not_vistas.retain(|y| y.1 != x.link);
                    dd.not_vistas.push((x.titulo.clone(), x.link.clone()));
                }
                let sobra = dd.not_vistas.len().saturating_sub(200);
                dd.not_vistas.drain(..sobra);
            }
            pinta(Kind::Noticias);
        }));
    });
}

// ================= leituras
fn pinta(k: Kind) {
    if let Some(i) = s().w.iter().position(|w| w.kind == k) {
        paint(i);
    }
}
fn ligado(k: Kind) -> bool {
    s().w.iter().any(|w| w.kind == k && w.on)
}
/// o widget aparece em algum ponto (nenhuma janela por cima dos cantos e do centro)?
pub fn a_mostra(k: Kind) -> bool {
    let Some(w) = s().w.iter().find(|w| w.kind == k && w.on && !w.wnd.0.is_null()) else { return false };
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(w.wnd, &mut r);
        let (dx, dy) = ((r.right - r.left) / 6, (r.bottom - r.top) / 6);
        [(r.left + dx, r.top + dy), (r.right - dx, r.top + dy), (r.left + dx, r.bottom - dy), (r.right - dx, r.bottom - dy), ((r.left + r.right) / 2, (r.top + r.bottom) / 2)].iter().any(|&(x, y)| WindowFromPoint(POINT { x, y }) == w.wnd)
    }
}
/// lê com o widget à mostra; a primeira vez, mesmo coberto (senão ele aparecia com zeros)
fn quer(k: Kind, primeira: bool) -> bool {
    (primeira && ligado(k)) || a_mostra(k)
}
/// um widget ligou ou desligou: o relógio dos novos só anda com algum ligado
pub fn mudou() {
    let t = s().timer;
    if !shell::foto() && !ligado(Kind::Noticias) {
        // as fotos das notícias só existem com o widget ligado
        d().noticias.clear();
        d().not_prox = 0;
    }
    if shell::foto() || t.0.is_null() {
        return;
    }
    unsafe {
        if s().w.iter().any(|w| w.on && novo(w.kind)) {
            SetTimer(t, T_NOVOS, 2000, None);
            passo();
        } else {
            let _ = KillTimer(t, T_NOVOS);
        }
    }
}
/// entrou ou saiu do Tahoe: as notícias vêm de novo, com ou sem as fotos
pub fn tema_mudou() {
    let dd = d();
    if liquid::on() != dd.noticias.iter().any(|n| n.foto.is_some()) {
        dd.not_prox = 0;
    }
}
fn passou(em: u64, ms: u64) -> bool {
    em == 0 || unsafe { GetTickCount64() }.saturating_sub(em) >= ms
}
/// a cada 2 s, com algum dos novos ligado
pub fn passo() {
    if shell::foto() {
        return;
    }
    let dd = d();
    let sistema = quer(Kind::Sistema, dd.cpu0.1 == 0);
    if (sistema || quer(Kind::MiniDisco, dd.disco_em == 0)) && passou(dd.disco_em, 60000) {
        le_disco();
    }
    if sistema {
        le_uso();
        pinta(Kind::Sistema);
    }
    if passou(dd.lix_em, 30000) && quer(Kind::MiniLixeira, dd.lix_em == 0) {
        le_lixeira();
    }
    if quer(Kind::Bateria, dd.bt_em == 0) {
        if passou(dd.bt_em, 5 * 60000) {
            dd.bt_em = unsafe { GetTickCount64() };
            central::refresh_bluetooth_batteries();
        }
        let v = le_baterias();
        if v != dd.baterias {
            dd.baterias = v;
            pinta(Kind::Bateria);
        }
    }
    let agora = now_min();
    if ligado(Kind::Lembretes) {
        let m = mudado("lembretes.txt");
        if m != dd.lemb_mt || dd.lemb_min == 0 {
            (dd.lemb_mt, dd.lemb_min, dd.feito) = (m, agora, -1);
            dd.lembretes = le_lembretes(&std::fs::read_to_string(arquivo("lembretes.txt")).unwrap_or_default());
            pinta(Kind::Lembretes);
        }
    }
    if ligado(Kind::Hoje) {
        let m = mudado("calendario.txt");
        // também a cada minuto: o evento que acabou sai da lista
        if m != dd.ev_mt || dd.ev_min != agora {
            (dd.ev_mt, dd.ev_min) = (m, agora);
            let v = le_eventos(&std::fs::read_to_string(arquivo("calendario.txt")).unwrap_or_default(), agora, day_start(agora) + 7 * 1440);
            if v != dd.eventos {
                dd.eventos = v;
                pinta(Kind::Hoje);
            }
        }
    }
    if ligado(Kind::Apps) {
        le_apps();
    }
    if quer(Kind::Controles, !dd.radio_pedido) {
        som_mudou();
        le_radio();
    } else if quer(Kind::MiniBluetooth, !dd.radio_pedido) {
        le_radio();
    }
    if ligado(Kind::Noticias) && (unsafe { GetTickCount64() } >= dd.not_prox || dd.not_fonte != fonte().0) {
        busca_noticias();
    }
    if quer(Kind::Foto, dd.fotos[0].chave.is_empty()) {
        le_foto(0, false);
    }
    if quer(Kind::MiniFoto, dd.fotos[1].chave.is_empty()) {
        le_foto(1, false);
    }
}
fn le_lixeira() {
    use comum::windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    d().lix_em = unsafe { GetTickCount64() };
    // numa thread: o SHQueryRecycleBin chegou a segurar a interface 10 s (issue #32)
    std::thread::spawn(|| unsafe {
        let ci = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        let n = if SHQueryRecycleBinW(PCWSTR::null(), &mut q).is_ok() { q.i64NumItems } else { 0 };
        if ci.is_ok() {
            CoUninitialize();
        }
        shell::na_interface(Box::new(move || {
            if std::mem::replace(&mut d().lixeira, n) != n {
                pinta(Kind::MiniLixeira);
            }
        }));
    });
}
fn le_uso() {
    let dd = d();
    unsafe {
        let (mut fi, mut fk, mut fu) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if GetSystemTimes(Some(&mut fi), Some(&mut fk), Some(&mut fu)).is_ok() {
            let v = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
            let (ocioso, total) = (v(fi), v(fk) + v(fu));
            if dd.cpu0.1 != 0 && total > dd.cpu0.1 {
                dd.cpu = ((100.0 * (1.0 - ocioso.saturating_sub(dd.cpu0.0) as f64 / (total - dd.cpu0.1) as f64)).round() as i32).clamp(0, 100);
            }
            dd.cpu0 = (ocioso, total);
        }
        let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            dd.mem = ms.dwMemoryLoad as i32;
            let gb = |b: u64| b as f32 / 1073741824.0;
            dd.mem_gb = (gb(ms.ullTotalPhys - ms.ullAvailPhys.min(ms.ullTotalPhys)), gb(ms.ullTotalPhys));
        }
    }
}
fn le_disco() {
    d().disco_em = unsafe { GetTickCount64() };
    std::thread::spawn(|| {
        let raiz = wz(&format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())));
        let (mut livre, mut total) = (0u64, 0u64);
        if unsafe { comum::windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(pc(&raiz), Some(&mut livre), Some(&mut total), None) }.is_ok() {
            shell::na_interface(Box::new(move || {
                if d().disco != (livre, total) {
                    d().disco = (livre, total);
                    pinta(Kind::Sistema);
                    pinta(Kind::MiniDisco);
                }
            }));
        }
    });
}
fn simbolo_bt(nome: &str) -> &'static str {
    let n = nome.to_lowercase();
    let tem = |v: &[&str]| v.iter().any(|p| n.contains(p));
    if tem(&["airpods"]) {
        "airpods.gen3"
    } else if tem(&["mouse", "mx master", "mx anywhere"]) {
        "computermouse.fill"
    } else if tem(&["keyboard", "teclado", "keys"]) {
        "keyboard.fill"
    } else if tem(&["controller", "controle", "xbox", "dualsense", "dualshock", "gamepad"]) {
        "gamecontroller.fill"
    } else {
        "headphones"
    }
}
fn le_baterias() -> Vec<(String, i32, bool, &'static str)> {
    let mut v = Vec::new();
    let mut ps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut ps) }.is_ok() && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= 100 {
        v.push((tr("Este PC"), ps.BatteryLifePercent as i32, ps.ACLineStatus == 1, "display"));
    }
    v.extend(central::bluetooth_batteries().into_iter().map(|b| {
        let sy = simbolo_bt(&b.name);
        (b.name, b.battery, false, sy)
    }));
    v
}
fn le_radio() {
    let dd = d();
    if !dd.radio_pedido {
        dd.radio_pedido = true;
        central::le_radios(); // numa thread; o resultado aparece no próximo passo
    }
    let r = central::ilha_estado().radio[1];
    if r != dd.radio {
        dd.radio = r;
        pinta(Kind::Controles);
        pinta(Kind::MiniBluetooth);
    }
}
/// o volume mudou (aviso da barra de menus) ou chegou a hora de conferir; a leitura é numa thread
pub fn som_mudou() {
    let dd = d();
    if shell::foto() || dd.vol_lendo || s().volume.is_some() || !ligado(Kind::Controles) {
        return;
    }
    dd.vol_lendo = true;
    std::thread::spawn(|| {
        let v = crate::som::volume_agora();
        shell::na_interface(Box::new(move || {
            let dd = d();
            dd.vol_lendo = false;
            if let Some((vol, mudo)) = v.filter(|_| s().volume.is_none()) {
                if (dd.vol - vol).abs() > 0.004 || dd.mudo != mudo {
                    (dd.vol, dd.mudo) = (vol, mudo);
                    pinta(Kind::Controles);
                }
            }
        }));
    });
}

// ================= Apps
/// os alvos escolhidos (widget.apps.lista, separados por |); sem nenhum, os primeiros do Dock
fn alvos_dos_apps() -> Vec<String> {
    let v = escolhidos();
    if v.is_empty() {
        return apps::list().iter().filter(|a| a.finder || a.pinned).take(8).map(|a| a.launch.clone()).collect();
    }
    v
}
fn escolhidos() -> Vec<String> {
    shell::setting("widget.apps.lista", "").split('|').filter(|x| !x.is_empty()).take(8).map(String::from).collect()
}
fn le_apps() {
    let alvos = alvos_dos_apps();
    let chave = format!("{}\n{}\n{}", alvos.join("|"), ui::icon_style_key(), ui::icon_family());
    let dd = d();
    if chave == dd.apps_chave {
        return;
    }
    dd.apps_chave = chave.clone();
    let v: Vec<apps::App> = alvos
        .into_iter()
        .map(|t| match apps::list().iter().find(|a| a.launch == t) {
            Some(a) => apps::App { id: a.id.clone(), launch: t, name: a.name.clone(), exe: a.exe.clone(), finder: a.finder, chrome_icon: a.chrome_icon.clone(), ..Default::default() },
            None => {
                let nome = std::path::Path::new(&t).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                let exe = if t.to_lowercase().ends_with(".exe") { t.to_lowercase() } else { String::new() };
                apps::App { id: t.to_lowercase(), launch: t, name: nome, exe, ..Default::default() }
            }
        })
        .collect();
    std::thread::spawn(move || unsafe {
        let ci = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut v = v;
        for a in v.iter_mut() {
            apps::ensure_icon(a, 128);
        }
        if ci.is_ok() {
            CoUninitialize();
        }
        shell::na_interface(Box::new(move || {
            if d().apps_chave != chave {
                return;
            }
            d().apps = v.into_iter().map(|a| veste(a.launch, a.name, a.iw, a.ih, a.icon)).collect();
            pinta(Kind::Apps);
        }));
    });
}
/// o ícone com a forma e o estilo do Dock
fn veste(alvo: String, nome: String, w: u32, h: u32, mut px: Vec<u8>) -> AppW {
    if !px.is_empty() {
        crate::dock::cela(w, h, &mut px);
        ui::style_icon(w, h, &mut px, &ui::icon_style());
    }
    AppW { alvo, nome, w, h, px }
}
fn abre_app(k: usize) {
    let Some(a) = d().apps.get(k) else { return };
    if let Some(x) = apps::list().iter_mut().find(|x| x.launch == a.alvo) {
        apps::activate(x);
        return;
    }
    apps::launch(&mut apps::App { id: a.alvo.to_lowercase(), launch: a.alvo.clone(), name: a.nome.clone(), ..Default::default() }, "");
}

// ================= Foto
/// 0: o widget Foto; 1: o mini
fn id_foto(slot: usize) -> &'static str {
    ["foto", "mini_foto"][slot]
}
fn kind_foto(slot: usize) -> Kind {
    [Kind::Foto, Kind::MiniFoto][slot]
}
fn e_imagem(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| IMAGENS.split(';').any(|x| x[2..].eq_ignore_ascii_case(&e.to_string_lossy())))
}
/// a data em que a foto foi tirada; sem ela (capturas, desenhos), a do arquivo
fn data_da_foto(p: &str) -> String {
    use std::os::windows::fs::MetadataExt;
    let do_arquivo = || std::fs::metadata(p).ok().map(|m| FILETIME { dwLowDateTime: m.last_write_time() as u32, dwHighDateTime: (m.last_write_time() >> 32) as u32 });
    let Some(ft) = ui::foto_tirada_em(p).or_else(do_arquivo) else { return String::new() };
    let (mut u, mut t) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    match unsafe { FileTimeToSystemTime(&ft, &mut u).and_then(|_| SystemTimeToTzSpecificLocalTime(None, &u, &mut t)) } {
        Ok(_) => idioma::date(&t, 4),
        Err(_) => String::new(),
    }
}
/// a próxima depois de `atual` na pasta (em ordem, voltando ao começo)
fn proxima(v: &[String], atual: &str) -> usize {
    v.iter().position(|x| x.as_str() > atual).unwrap_or(0)
}
/// a foto escolhida, ou a próxima da pasta dela a cada 10 min (widget.<id>.pasta = 1)
fn le_foto(slot: usize, outra: bool) {
    let id = id_foto(slot);
    let arq = shell::setting(&format!("widget.{id}.arquivo"), "");
    let pasta = shell::setting(&format!("widget.{id}.pasta"), "0") == "1";
    let chave = format!("{arq}|{pasta}");
    let f = &mut d().fotos[slot];
    let nova = f.chave != chave;
    if f.lendo || !(nova || outra || (pasta && passou(f.em, 10 * 60000))) {
        return;
    }
    f.em = unsafe { GetTickCount64() };
    if arq.is_empty() {
        *f = FotoW { chave, ..Default::default() };
        pinta(kind_foto(slot));
        return;
    }
    f.lendo = true;
    f.chave = chave.clone();
    let atual = if nova { String::new() } else { f.caminho.clone() };
    let lado = [1024, 256][slot];
    std::thread::spawn(move || unsafe {
        let ci = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut achou = None;
        if !pasta || atual.is_empty() {
            achou = ui::load_photo(&arq, lado).map(|i| (arq.clone(), i));
        }
        if achou.is_none() && pasta {
            let mut v: Vec<String> = std::path::Path::new(&arq).parent().and_then(|p| std::fs::read_dir(p).ok()).map(|r| r.flatten().map(|e| e.path()).filter(|p| e_imagem(p)).take(5000).map(|p| p.to_string_lossy().into_owned()).collect()).unwrap_or_default();
            v.sort();
            // uma que não abre é pulada (até 5)
            let a = proxima(&v, &atual);
            achou = (0..v.len().min(5)).map(|k| &v[(a + k) % v.len()]).find_map(|p| ui::load_photo(p, lado).map(|i| (p.clone(), i)));
        }
        let data = achou.as_ref().filter(|_| slot == 0).map(|(p, _)| data_da_foto(p)).unwrap_or_default();
        if ci.is_ok() {
            CoUninitialize();
        }
        shell::na_interface(Box::new(move || {
            let f = &mut d().fotos[slot];
            f.lendo = false;
            if f.chave != chave {
                return; // escolheu outra no meio; o próximo passo lê
            }
            match achou {
                Some((p, i)) => (f.caminho, f.img, f.data) = (p, Some(i), data),
                None if nova => (f.caminho, f.img) = (String::new(), None),
                None => {}
            }
            pinta(kind_foto(slot));
        }));
    });
}
fn escolhe_foto(slot: usize) {
    std::thread::spawn(move || {
        let Some(p) = apps::pick_file(&tr("Foto"), &format!("{}|{IMAGENS}", tr("Imagens"))) else { return };
        shell::na_interface(Box::new(move || {
            shell::set_setting(&format!("widget.{}.arquivo", id_foto(slot)), &p);
            le_foto(slot, false);
        }));
    });
}

// ================= desenho
/// a cor de um detalhe; branca nos estilos Transparente e Tingido
fn tom(cor: Cor) -> Cor {
    if s().mono {
        WHITE
    } else {
        cor
    }
}
fn tintas(dark: bool) -> (Cor, Cor, Cor) {
    if liquid::on() {
        (c(1.0, 1.0, 1.0, 0.96), c(1.0, 1.0, 1.0, 0.72), c(1.0, 1.0, 1.0, 0.18))
    } else if dark {
        (WHITE, c(1.0, 1.0, 1.0, 0.6), c(1.0, 1.0, 1.0, 0.16))
    } else {
        (c(0.0, 0.0, 0.0, 0.88), c(0.0, 0.0, 0.0, 0.5), c(0.0, 0.0, 0.0, 0.10))
    }
}
/// o vermelho dos textos: mais claro sobre o vidro escuro, onde o normal some
fn vermelho(dark: bool) -> Cor {
    if liquid::on() {
        tom(c(1.0, 0.62, 0.58, 1.0))
    } else if dark {
        c(1.0, 0.42, 0.38, 1.0)
    } else {
        RED
    }
}
const ESQ: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_LEADING;
const MEIO: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_CENTER;
const DIR: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_TRAILING;
const FORTE: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_SEMI_BOLD;
const MEDIA: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_MEDIUM;

/// o trilho inteiro e o arco de 0 a 1, do topo, no sentido do relógio
#[allow(clippy::too_many_arguments)]
unsafe fn anel(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, cx: f32, cy: f32, r: f32, esp: f32, f: f32, cor: Cor, trilho: Cor) {
    br.SetColor(&trilho);
    dc.DrawEllipse(&ell(pt(cx, cy), r, r), br, esp, None);
    let f = f.clamp(0.0, 1.0);
    if f < 0.005 {
        return;
    }
    br.SetColor(&cor);
    if f > 0.995 {
        dc.DrawEllipse(&ell(pt(cx, cy), r, r), br, esp, None);
        return;
    }
    let Ok(g) = ui::d2d().CreatePathGeometry() else { return };
    let Ok(sk) = g.Open() else { return };
    let a = 2.0 * PI * f;
    sk.BeginFigure(pt(cx, cy - r), D2D1_FIGURE_BEGIN_HOLLOW);
    sk.AddArc(&D2D1_ARC_SEGMENT { point: pt(cx + r * a.sin(), cy - r * a.cos()), size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if f > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
    sk.EndFigure(D2D1_FIGURE_END_OPEN);
    if sk.Close().is_ok() {
        dc.DrawGeometry(&g, br, esp, caps);
    }
}
/// texto que quebra em linhas e termina em reticências; `meio`: centralizado na altura
#[allow(clippy::too_many_arguments)]
unsafe fn bloco(dc: &Dc, br: &Br, t: &str, size: f32, wgt: DWRITE_FONT_WEIGHT, r: RectF, cl: Cor, meio: bool) {
    let Some(tf) = cjk::format(ui::dw(), &ui::family(), wgt, DWRITE_FONT_STYLE_NORMAL, size, "pt-br") else { return };
    let Ok(l) = ui::dw().CreateTextLayout(&w(t), &tf, r.right - r.left, r.bottom - r.top) else { return };
    let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    if meio {
        let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    if let Ok(fim) = ui::dw().CreateEllipsisTrimmingSign(&tf) {
        let _ = l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_WORD, ..Default::default() }, &fim);
    }
    br.SetColor(&cl);
    dc.DrawTextLayout(pt(r.left, r.top), &l, br, D2D1_DRAW_TEXT_OPTIONS_CLIP);
}
unsafe fn simb(dc: &Dc, br: &Br, nome: &str, fb: u16, cx: f32, cy: f32, q: f32, cl: Cor) {
    central::sym(dc, br, nome, fb, rf(cx - q, cy - q, cx + q, cy + q), cl);
}
/// a imagem preenche o retângulo (o que sobra é cortado) com os cantos redondos
unsafe fn imagem(dc: &Dc, i: &ui::Img, r: RectF, rad: f32) -> bool {
    let Some(b) = ui::bitmap(&dc.cast().unwrap(), i.w, i.h, &i.px) else { return false };
    let Ok(bb) = dc.CreateBitmapBrush(&b, None, None) else { return false };
    let (sz, w_, h) = (b.GetSize(), r.right - r.left, r.bottom - r.top);
    let z = (w_ / sz.width).max(h / sz.height);
    bb.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
    bb.SetTransform(&Matrix3x2 { M11: z, M12: 0.0, M21: 0.0, M22: z, M31: r.left + (w_ - sz.width * z) / 2.0, M32: r.top + (h - sz.height * z) / 2.0 });
    dc.FillRoundedRectangle(&rr(r, rad, rad), &bb);
    true
}
pub unsafe fn desenha(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, k: Kind, w_: f32, h: f32, dark: bool) {
    if !dark && !de_vidro(k) {
        br.SetColor(&WHITE);
        dc.FillRoundedRectangle(&rr(rf(0.0, 0.0, w_, h), raio(k), raio(k)), br);
    }
    match k {
        Kind::Sistema => sistema(dc, br, caps, w_, h, dark),
        Kind::Bateria => bateria(dc, br, caps, w_, h, dark),
        Kind::Lembretes => lembretes(dc, br, w_, h, dark),
        Kind::Hoje => hoje(dc, br, w_, h, dark),
        Kind::Apps => desenha_apps(dc, br, w_, h, dark),
        Kind::Timers => timers(dc, br, caps, w_, h, dark),
        Kind::Controles => controles(dc, br, w_, h, dark),
        Kind::Noticias => noticias(dc, br, w_, h, dark),
        Kind::Foto => foto_w(dc, br, 0, w_, h, dark),
        Kind::MiniFoto => foto_w(dc, br, 1, w_, h, dark),
        _ => desenha_mini(dc, br, caps, k, w_, h, dark),
    }
}
unsafe fn desenha_mini(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, k: Kind, w_: f32, h: f32, dark: bool) {
    let dd = d();
    let (ink, sub, trilho) = tintas(dark);
    let cx = w_ / 2.0;
    match k {
        Kind::MiniData => {
            let t = GetLocalTime();
            let dia = idioma::cap(weekday_short(t.wDayOfWeek as i32).trim_end_matches('.'));
            txt(dc, br, &dia, 12.0, DWRITE_FONT_WEIGHT_BOLD, MEIO, rf(0.0, 10.0, w_, 26.0), vermelho(dark), false);
            txt(dc, br, &t.wDay.to_string(), 36.0, MEDIA, MEIO, rf(0.0, 25.0, w_, 71.0), ink, true);
        }
        Kind::MiniDisco => {
            anel(dc, br, caps, cx, h / 2.0, 29.0, 6.0, disco_uso(), tom(ORANGE), trilho);
            let livre = gigas(dd.disco.0);
            let (n, un) = livre.split_once(' ').unwrap_or((&livre, ""));
            txt(dc, br, n, 15.0, FORTE, MEIO, rf(0.0, 27.0, w_, 46.0), ink, true);
            txt(dc, br, un, 9.5, FORTE, MEIO, rf(0.0, 43.0, w_, 56.0), sub, false);
        }
        Kind::MiniLixeira => {
            let cheia = dd.lixeira > 0;
            simb(dc, br, "trash", 0xE74D, cx, if cheia { 32.0 } else { h / 2.0 }, 15.0, if cheia { ink } else { sub });
            if cheia {
                txt(dc, br, &dd.lixeira.to_string(), 13.0, FORTE, MEIO, rf(0.0, 51.0, w_, 69.0), sub, false);
            }
        }
        Kind::MiniSol => {
            // o próximo: nascer ou pôr do sol
            let wx = wx();
            if !dark {
                ceu(dc, w_, h, raio(k), !wx.ok || wx.day);
            }
            let agora = unix_now();
            let prox = [(wx.sunrise[0], true), (wx.sunset[0], false), (wx.sunrise[1], true)].into_iter().find(|x| wx.ok && x.0 > agora);
            let nasce = prox.map_or(true, |x| x.1);
            let y = 34.0;
            // meio sol no horizonte, com a seta para cima ou para baixo
            dc.PushAxisAlignedClip(&rf(0.0, 0.0, w_, y), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            sun(dc, br, caps, cx, y, 40.0, if dark { tom(ORANGE) } else { WHITE });
            dc.PopAxisAlignedClip();
            br.SetColor(&c(1.0, 1.0, 1.0, 0.9));
            dc.DrawLine(pt(cx - 22.0, y + 3.0), pt(cx + 22.0, y + 3.0), br, 2.0, caps);
            let (a, b) = if nasce { (y + 8.0, y + 12.0) } else { (y + 12.0, y + 8.0) };
            dc.DrawLine(pt(cx, a), pt(cx - 5.0, b), br, 2.0, caps);
            dc.DrawLine(pt(cx, a), pt(cx + 5.0, b), br, 2.0, caps);
            txt(dc, br, &prox.map_or("--:--".into(), |x| hour_min(x.0, wx.utc_offset)), 15.0, FORTE, MEIO, rf(0.0, 51.0, w_, 71.0), WHITE, true);
        }
        _ => {
            let on = dd.radio == 1;
            br.SetColor(&if on { tom(AZUL) } else { trilho });
            dc.FillEllipse(&ell(pt(cx, h / 2.0), 27.0, 27.0), br);
            simb(dc, br, "proprio.bluetooth", 0xE702, cx, h / 2.0, 16.0, if on { no_aceso() } else if dd.radio < 0 { sub } else { ink });
        }
    }
}
/// o símbolo num botão aceso (que no Transparente e no Tingido é branco)
fn no_aceso() -> Cor {
    if s().mono {
        c(0.16, 0.16, 0.18, 1.0)
    } else {
        WHITE
    }
}
unsafe fn ceu(dc: &Dc, w_: f32, h: f32, rad: f32, dia: bool) {
    let (a, b) = if dia { (c(0.16, 0.45, 0.82, 1.0), c(0.48, 0.74, 0.95, 1.0)) } else { (c(0.04, 0.06, 0.18, 1.0), c(0.17, 0.22, 0.42, 1.0)) };
    if let Some(g) = gradient(dc, 0.0, h, a, b) {
        dc.FillRoundedRectangle(&rr(rf(0.0, 0.0, w_, h), rad, rad), &g);
    }
}
fn disco_uso() -> f32 {
    let (l, t) = d().disco;
    if t == 0 {
        0.0
    } else {
        1.0 - l as f32 / t as f32
    }
}
/// uma casa decimal, com a vírgula ou o ponto do idioma
fn uma_casa(v: f64) -> String {
    let t = format!("{v:.1}");
    if idioma::decimal_comma() {
        t.replace('.', ",")
    } else {
        t
    }
}
fn gigas(b: u64) -> String {
    let g = b as f64 / 1073741824.0;
    if g >= 1000.0 {
        format!("{} TB", uma_casa(g / 1024.0))
    } else {
        format!("{g:.0} GB")
    }
}
unsafe fn sistema(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, w_: f32, h: f32, dark: bool) {
    let dd = d();
    let (ink, sub, trilho) = tintas(dark);
    let v = [("CPU".to_string(), dd.cpu as f32 / 100.0, tom(AZUL)), (tr("Memória"), dd.mem as f32 / 100.0, tom(VERDE)), (tr("Disco"), disco_uso(), tom(ORANGE))];
    if w_ < SMALL + 1.0 {
        // pequeno: os três anéis, um dentro do outro, e os números embaixo
        for (i, x) in v.iter().enumerate() {
            anel(dc, br, caps, w_ / 2.0, 56.0, 38.0 - i as f32 * 11.0, 8.0, x.1, x.2, trilho);
        }
        for (i, x) in v.iter().enumerate() {
            let y = 102.0 + i as f32 * 18.0;
            br.SetColor(&x.2);
            dc.FillEllipse(&ell(pt(22.0, y + 8.5), 3.5, 3.5), br);
            txt(dc, br, &corta(&x.0, 12.0, MEDIA, 84.0), 12.0, MEDIA, ESQ, rf(32.0, y, 120.0, y + 17.0), sub, false);
            txt(dc, br, &format!("{:.0}%", x.1 * 100.0), 12.0, FORTE, DIR, rf(100.0, y, w_ - 18.0, y + 17.0), ink, false);
        }
        return;
    }
    let passo = w_ / 3.0;
    for (i, x) in v.iter().enumerate() {
        let cx = passo * (i as f32 + 0.5);
        anel(dc, br, caps, cx, 70.0, 37.0, 9.0, x.1, x.2, trilho);
        txt(dc, br, &format!("{:.0}%", x.1 * 100.0), 18.0, FORTE, MEIO, rf(cx - 40.0, 56.0, cx + 40.0, 84.0), ink, true);
        txt(dc, br, &corta(&x.0, 13.0, FORTE, passo - 8.0), 13.0, FORTE, MEIO, rf(cx - passo / 2.0, 122.0, cx + passo / 2.0, 142.0), sub, false);
    }
    if h > SMALL + 1.0 {
        for (i, (a, b)) in linhas_sistema().iter().enumerate() {
            let y = 168.0 + i as f32 * 34.0;
            br.SetColor(&trilho);
            dc.DrawLine(pt(20.0, y), pt(w_ - 20.0, y), br, 1.0, None);
            txt(dc, br, a, 14.0, MEDIA, ESQ, rf(20.0, y, w_ - 130.0, y + 34.0), sub, false);
            txt(dc, br, b, 14.0, FORTE, DIR, rf(w_ - 160.0, y, w_ - 20.0, y + 34.0), ink, false);
        }
    }
}
/// as linhas do tamanho grande
fn linhas_sistema() -> [(String, String); 5] {
    let dd = d();
    [
        (tr("Memória em uso"), format!("{} GB", uma_casa(dd.mem_gb.0 as f64))),
        (tr("Memória total"), format!("{:.0} GB", dd.mem_gb.1)),
        (tr("Disco livre"), gigas(dd.disco.0)),
        (tr("Disco total"), gigas(dd.disco.1)),
        (tr("Ligado há"), ligado_ha(if dd.exemplo { 190 } else { (unsafe { GetTickCount64() }) / 60000 })),
    ]
}
fn ligado_ha(min: u64) -> String {
    match (min / 1440, min / 60 % 24, min % 60) {
        (0, 0, m) => format!("{m} min"),
        (0, hh, m) => format!("{hh} h {m:02} min"),
        (dias, hh, _) => format!("{dias} d {hh} h"),
    }
}
unsafe fn bateria(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, w_: f32, h: f32, dark: bool) {
    let v = &d().baterias;
    let (ink, sub, trilho) = tintas(dark);
    let cor = |n: i32, carga: bool| tom(if n <= 20 && !carga { RED } else { VERDE });
    if v.is_empty() {
        simb(dc, br, "battery.0percent", 0xE850, w_ / 2.0, h / 2.0 - 18.0, 20.0, sub);
        bloco_meio(dc, br, &tr("Nenhum aparelho com bateria"), rf(16.0, h / 2.0 + 6.0, w_ - 16.0, h / 2.0 + 44.0), sub);
        return;
    }
    if h > SMALL + 1.0 {
        for (i, (nome, n, carga, sy)) in v.iter().take(6).enumerate() {
            let y = 16.0 + i as f32 * 54.0;
            simb(dc, br, sy, 0xE702, 38.0, y + 27.0, 14.0, ink);
            txt(dc, br, &corta(nome, 14.0, FORTE, w_ - 160.0), 14.0, FORTE, ESQ, rf(66.0, y + 6.0, w_ - 70.0, y + 26.0), ink, false);
            txt(dc, br, &format!("{n}%"), 14.0, FORTE, DIR, rf(w_ - 90.0, y + 6.0, w_ - 20.0, y + 26.0), sub, false);
            let b = rf(66.0, y + 32.0, w_ - 20.0, y + 38.0);
            br.SetColor(&trilho);
            dc.FillRoundedRectangle(&rr(b, 3.0, 3.0), br);
            br.SetColor(&cor(*n, *carga));
            dc.FillRoundedRectangle(&rr(rf(b.left, b.top, b.left + (b.right - b.left) * (*n as f32 / 100.0).max(0.02), b.bottom), 3.0, 3.0), br);
        }
        return;
    }
    let medio = w_ > SMALL + 1.0;
    for i in 0..4 {
        let (cx, cy, r) = if medio { (w_ / 4.0 * (i as f32 + 0.5), 68.0, 30.0) } else { (if i % 2 == 0 { 49.0 } else { w_ - 49.0 }, if i < 2 { 49.0 } else { h - 49.0 }, 27.0) };
        // como no Mac: o lugar vazio é um anel apagado
        let Some((_, n, carga, sy)) = v.get(i) else {
            anel(dc, br, caps, cx, cy, r, 6.0, 0.0, sub, trilho);
            continue;
        };
        anel(dc, br, caps, cx, cy, r, 6.0, *n as f32 / 100.0, cor(*n, *carga), trilho);
        simb(dc, br, sy, 0xE702, cx, cy, 11.0, ink);
        if *carga {
            simb(dc, br, "bolt.fill", 0xE945, cx, cy - r, 6.5, ink);
        }
        if medio {
            txt(dc, br, &format!("{n}%"), 17.0, FORTE, MEIO, rf(cx - 40.0, 112.0, cx + 40.0, 136.0), ink, true);
        }
    }
}
unsafe fn bloco_meio(dc: &Dc, br: &Br, t: &str, r: RectF, cl: Cor) {
    let Some(tf) = cjk::format(ui::dw(), &ui::family(), MEDIA, DWRITE_FONT_STYLE_NORMAL, 12.0, "pt-br") else { return };
    let _ = tf.SetTextAlignment(MEIO);
    br.SetColor(&cl);
    dc.DrawText(&w(t), &tf, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
}
fn cor_lista(i: i32) -> Cor {
    let k = [(10, 132, 255), (255, 69, 58), (255, 159, 10), (255, 214, 10), (48, 209, 88), (100, 210, 255), (191, 90, 242), (255, 55, 95), (172, 142, 104), (142, 142, 147)][i.rem_euclid(10) as usize];
    c(k.0 as f32 / 255.0, k.1 as f32 / 255.0, k.2 as f32 / 255.0, 1.0)
}
fn cor_evento(i: i32) -> Cor {
    cor_lista([0, 1, 2, 4, 6, 3, 8][i.rem_euclid(7) as usize])
}
/// onde começa a lista, a altura de cada linha e quantas cabem: (x, y, passo, linhas)
fn linhas_lembretes(w_: f32, h: f32) -> (f32, f32, f32, usize) {
    if liquid::on() {
        return liq::linhas_lembretes_v(w_, h);
    }
    if h > SMALL + 1.0 {
        (18.0, 62.0, 40.0, 7)
    } else if w_ > SMALL + 1.0 {
        (118.0, 14.0, 36.0, 4)
    } else {
        (14.0, 60.0, 33.0, 3)
    }
}
/// o lembrete no ponto e se foi na bolinha
fn lembrete_em(w_: f32, h: f32, x: f32, y: f32) -> Option<(usize, bool)> {
    let (x0, y0, passo, n) = linhas_lembretes(w_, h);
    if x < x0 - 10.0 || y < y0 {
        return None;
    }
    let i = ((y - y0) / passo) as usize;
    (i < n).then_some((i, x < x0 + 24.0))
}
unsafe fn lembretes(dc: &Dc, br: &Br, w_: f32, h: f32, dark: bool) {
    let dd = d();
    let (ink, sub, trilho) = tintas(dark);
    let v = &dd.lembretes;
    let (x0, y0, passo, n) = linhas_lembretes(w_, h);
    let lado = h < SMALL + 1.0 && w_ > SMALL + 1.0;
    // o título e quantos faltam
    let total = v.iter().filter(|l| l.id != dd.feito).count().to_string();
    if lado {
        txt(dc, br, &total, 40.0, FORTE, ESQ, rf(18.0, 12.0, x0 - 12.0, 60.0), ink, true);
        txt(dc, br, &corta(&tr("Lembretes"), 13.0, FORTE, x0 - 30.0), 13.0, FORTE, ESQ, rf(18.0, 134.0, x0 - 8.0, 154.0), ORANGE, false);
    } else {
        txt(dc, br, &corta(&tr("Lembretes"), 14.0, FORTE, w_ - 74.0), 14.0, FORTE, ESQ, rf(16.0, 16.0, w_ - 50.0, 38.0), ORANGE, false);
        txt(dc, br, &total, 24.0, FORTE, DIR, rf(w_ - 70.0, 12.0, w_ - 16.0, 42.0), ink, true);
    }
    if v.is_empty() {
        let x = if lado { x0 } else { 10.0 };
        bloco_meio(dc, br, &tr("Nenhum Lembrete"), rf(x, h / 2.0 - 8.0, w_ - 10.0, h / 2.0 + 30.0), sub);
        return;
    }
    let agora = now_min();
    for (i, l) in v.iter().take(n).enumerate() {
        let y = y0 + i as f32 * passo;
        let cy = y + passo / 2.0;
        let cor = cor_lista(l.cor);
        let feito = l.id == dd.feito;
        br.SetColor(&if feito { cor } else { CINZA });
        dc.DrawEllipse(&ell(pt(x0 + 9.0, cy), 7.5, 7.5), br, 1.4, None);
        if feito {
            dc.FillEllipse(&ell(pt(x0 + 9.0, cy), 5.0, 5.0), br);
        }
        let (tx, dir) = (x0 + 25.0, w_ - 14.0);
        let sz = if w_ > SMALL + 1.0 { 13.5 } else { 12.0 };
        let t = corta(&l.titulo, sz, MEDIA, dir - tx);
        let cl = if feito { sub } else { ink };
        if l.data == 0 {
            txt(dc, br, &t, sz, MEDIA, ESQ, rf(tx, cy - 9.0, dir, cy + 9.0), cl, false);
        } else {
            txt(dc, br, &t, sz, MEDIA, ESQ, rf(tx, cy - 16.0, dir, cy + 1.0), cl, false);
            let q = corta(&quando(l.data, agora, true), 10.5, MEDIA, dir - tx);
            txt(dc, br, &q, 10.5, MEDIA, ESQ, rf(tx, cy, dir, cy + 14.0), if l.data < agora && !feito { vermelho(dark) } else { sub }, false);
        }
        if i + 1 < n.min(v.len()) {
            br.SetColor(&trilho);
            dc.DrawLine(pt(tx, y + passo), pt(dir, y + passo), br, 1.0, None);
        }
    }
}
/// "Hoje, 14:30", "Amanhã, 09:00", "ter., 09:00" ou a data
fn quando(m: i64, agora: i64, hora: bool) -> String {
    let t = from_min(m);
    let (hj, dia) = (day_start(agora), day_start(m));
    // meio-dia a meio-dia: um dia de 23 h ou 25 h não muda a conta
    let dias = (dia + 720 - hj).div_euclid(1440);
    let mut q = match dias {
        0 => tr("Hoje"),
        1 => tr("Amanhã"),
        -1 => tr("Ontem"),
        2..=6 => idioma::cap(&weekday_short(t.wDayOfWeek as i32)),
        _ => idioma::date(&t, 1),
    };
    if hora {
        q += &format!(", {}", hora_em(&t, false, true, shell::hora12()));
    }
    q
}
unsafe fn hoje(dc: &Dc, br: &Br, w_: f32, h: f32, dark: bool) {
    let dd = d();
    let (ink, sub, trilho) = tintas(dark);
    let t = GetLocalTime();
    let (grande, medio) = (h > SMALL + 1.0, w_ > SMALL + 1.0);
    let dir = if medio { w_ - SMALL - 8.0 } else { w_ - 12.0 };
    txt(dc, br, &corta(&idioma::cap(&idioma::day_name(t.wDayOfWeek as i32, 0)), 12.0, DWRITE_FONT_WEIGHT_BOLD, dir - 18.0), 12.0, DWRITE_FONT_WEIGHT_BOLD, ESQ, rf(18.0, 14.0, dir, 30.0), vermelho(dark), false);
    let num = if grande { 64.0 } else { 34.0 };
    txt(dc, br, &t.wDay.to_string(), num, DWRITE_FONT_WEIGHT_NORMAL, ESQ, rf(16.0, 28.0, dir, 32.0 + num * 1.15), ink, true);
    if medio {
        mes(dc, br, w_ - SMALL, 0.0, 1.0, dark, MES);
    }
    let (y0, passo, n, x1) = if grande { (178.0, 42.0, 4, w_ - 16.0) } else { (76.0, 42.0, 2, dir) };
    if grande {
        br.SetColor(&trilho);
        dc.DrawLine(pt(18.0, 170.0), pt(w_ - 18.0, 170.0), br, 1.0, None);
    }
    if dd.eventos.is_empty() {
        txt(dc, br, &corta(&tr("Sem eventos"), 12.5, MEDIA, x1 - 18.0), 12.5, MEDIA, ESQ, rf(18.0, y0 + 4.0, x1, y0 + 24.0), sub, false);
        return;
    }
    let agora = now_min();
    for (i, e) in dd.eventos.iter().take(n).enumerate() {
        let y = y0 + i as f32 * passo;
        br.SetColor(&cor_evento(e.cor));
        dc.FillRoundedRectangle(&rr(rf(18.0, y + 3.0, 21.5, y + passo - 5.0), 1.75, 1.75), br);
        let sz = if grande { 14.0 } else { 12.5 };
        txt(dc, br, &corta(&e.titulo, sz, FORTE, x1 - 28.0), sz, FORTE, ESQ, rf(28.0, y + 1.0, x1, y + 19.0), ink, false);
        // o que já começou conta como hoje
        let q = quando(e.ini.max(day_start(agora)), agora, !e.dia && e.ini >= day_start(agora));
        txt(dc, br, &corta(&q, 11.0, MEDIA, x1 - 28.0), 11.0, MEDIA, ESQ, rf(28.0, y + 19.0, x1, y + 35.0), sub, false);
    }
}
/// os quadrados dos apps: 2 × 2 no pequeno, uma fileira no médio, duas colunas de quatro com o nome no grande
fn casas_apps(w_: f32, h: f32) -> Vec<RectF> {
    if h > SMALL + 1.0 {
        let m = w_ / 2.0;
        return (0..8).map(|i| (if i % 2 == 0 { 14.0 } else { m + 4.0 }, 14.0 + (i / 2) as f32 * 82.0)).map(|(x, y)| rf(x, y, x + m - 18.0, y + 82.0)).collect();
    }
    if w_ > SMALL + 1.0 {
        let p = (w_ - 24.0) / 4.0;
        return (0..4).map(|i| 12.0 + i as f32 * p).map(|x| rf(x, 24.0, x + p, h - 18.0)).collect();
    }
    let m = w_ / 2.0;
    (0..4).map(|i| (if i % 2 == 0 { 12.0 } else { m }, if i < 2 { 12.0 } else { h / 2.0 })).map(|(x, y)| rf(x, y, x + m - 12.0, y + h / 2.0 - 12.0)).collect()
}
unsafe fn desenha_apps(dc: &Dc, br: &Br, w_: f32, h: f32, dark: bool) {
    let dd = d();
    let (ink, sub, trilho) = tintas(dark);
    if dd.apps.is_empty() {
        simb(dc, br, "square.grid.2x2.fill", 0xE71D, w_ / 2.0, h / 2.0, 20.0, sub);
        return;
    }
    let (grande, medio) = (h > SMALL + 1.0, w_ > SMALL + 1.0);
    for (r, a) in casas_apps(w_, h).into_iter().zip(&dd.apps) {
        let (cy, lado) = ((r.top + r.bottom) / 2.0, if grande { 58.0 } else { 64.0 });
        let x = if grande { r.left } else { (r.left + r.right - lado) / 2.0 };
        let y = if medio && !grande { r.top } else { cy - lado / 2.0 };
        let q = rf(x, y, x + lado, y + lado);
        match ui::bitmap(&dc.cast().unwrap(), a.w, a.h, &a.px) {
            Some(b) => {
                let z = (lado / a.w as f32).min(lado / a.h as f32);
                let (iw, ih) = (a.w as f32 * z, a.h as f32 * z);
                let (ix, iy) = (x + (lado - iw) / 2.0, y + (lado - ih) / 2.0);
                dc.DrawBitmap(&b, Some(&rf(ix, iy, ix + iw, iy + ih)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
            None => {
                br.SetColor(&trilho);
                dc.FillRoundedRectangle(&rr(q, 14.0, 14.0), br);
            }
        }
        if grande {
            txt(dc, br, &corta(&a.nome, 13.0, FORTE, r.right - q.right - 10.0), 13.0, FORTE, ESQ, rf(q.right + 8.0, r.top, r.right, r.bottom), ink, false);
        } else if medio {
            txt(dc, br, &corta(&a.nome, 12.0, FORTE, r.right - r.left - 4.0), 12.0, FORTE, MEIO, rf(r.left, q.bottom + 8.0, r.right, q.bottom + 26.0), ink, false);
        }
    }
}
/// os centros e o raio dos botões dos timers
fn botoes_timer(w_: f32, h: f32) -> ([D2D_POINT_2F; 4], f32) {
    if w_ > SMALL + 1.0 {
        let p = (w_ - 20.0) / 4.0;
        return (std::array::from_fn(|i| pt(10.0 + p * (i as f32 + 0.5), h / 2.0)), 36.0);
    }
    (std::array::from_fn(|i| pt(if i % 2 == 0 { 48.0 } else { w_ - 48.0 }, if i < 2 { 48.0 } else { h - 48.0 })), 32.0)
}
unsafe fn timers(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, w_: f32, h: f32, dark: bool) {
    let (ink, sub, trilho) = tintas(dark);
    let (total, resta) = if d().exemplo { (300000.0, 200000.0) } else { ilha::timer_estado() };
    let (b, r) = botoes_timer(w_, h);
    for (p, m) in b.iter().zip(MINUTOS) {
        let anda = resta > 0.0 && (total - m as f64 * 60000.0).abs() < 1.0;
        br.SetColor(&trilho);
        dc.FillEllipse(&ell(*p, r, r), br);
        if anda {
            // andando: o arco e o tempo que falta
            anel(dc, br, caps, p.x, p.y, r - 2.5, 4.0, (resta / total) as f32, tom(ORANGE), c(0.0, 0.0, 0.0, 0.0));
            let seg = (resta / 1000.0).ceil() as u32;
            txt(dc, br, &format!("{}:{:02}", seg / 60, seg % 60), 16.0, FORTE, MEIO, rf(p.x - r, p.y - 12.0, p.x + r, p.y + 12.0), ink, true);
            continue;
        }
        txt(dc, br, &m.to_string(), 25.0, FORTE, MEIO, rf(p.x - r, p.y - 21.0, p.x + r, p.y + 9.0), ink, true);
        txt(dc, br, "min", 10.5, FORTE, MEIO, rf(p.x - r, p.y + 6.0, p.x + r, p.y + 21.0), sub, false);
    }
}
/// na virada do segundo: com um timer andando (ou que acabou de parar) o widget precisa pintar
pub fn timer_anda() -> bool {
    let anda = ilha::timer_estado().1 > 0.0;
    std::mem::replace(&mut d().timer_na_tela, anda) || anda
}
/// a barra do volume (em pé no pequeno, deitada no médio e no Tahoe), o botão do mudo e o do Bluetooth
fn pecas_controles(w_: f32, h: f32) -> [RectF; 3] {
    if liquid::on() {
        return pecas_controles_v(w_, h);
    }
    if w_ > SMALL + 1.0 {
        let m = w_ / 2.0;
        return [rf(20.0, 22.0, w_ - 20.0, 76.0), rf(20.0, 92.0, m - 6.0, 148.0), rf(m + 6.0, 92.0, w_ - 20.0, 148.0)];
    }
    [rf(20.0, 20.0, 78.0, h - 20.0), rf(92.0, 20.0, 150.0, 78.0), rf(92.0, h - 78.0, 150.0, h - 20.0)]
}
fn pecas_controles_v(w_: f32, h: f32) -> [RectF; 3] {
    if w_ > SMALL + 1.0 {
        let m = w_ / 2.0;
        return [rf(18.0, 40.0, w_ - 18.0, 72.0), rf(18.0, h - 74.0, m - 5.0, h - 18.0), rf(m + 5.0, h - 74.0, w_ - 18.0, h - 18.0)];
    }
    let (m, q) = (w_ / 2.0, 56.0);
    [rf(16.0, 40.0, w_ - 16.0, 72.0), rf(m - 7.0 - q, h - 20.0 - q, m - 7.0, h - 20.0), rf(m + 7.0, h - 20.0 - q, m + 7.0 + q, h - 20.0)]
}
/// o volume num ponto da barra
fn volume_em(r: &RectF, deitada: bool, trilho: (f32, f32), x: f32, y: f32) -> f32 {
    let v = if deitada { (x - trilho.0) / (trilho.1 - trilho.0) } else { (r.bottom - y) / (r.bottom - r.top) };
    v.clamp(0.0, 1.0)
}
/// no trilho com botão o volume é o centro do botão, que para 10 antes de cada ponta
fn trilho_do_botao(r: &RectF) -> (f32, f32) {
    let t = liq::trilho_volume(r);
    (t.0 + 10.0, t.1 - 10.0)
}
unsafe fn controles(dc: &Dc, br: &Br, w_: f32, h: f32, dark: bool) {
    let dd = d();
    let (ink, sub, trilho) = tintas(dark);
    let [v, m, b] = pecas_controles(w_, h);
    let medio = w_ > SMALL + 1.0;
    let vol = if dd.mudo { 0.0 } else { dd.vol };
    let lado = if medio { v.bottom - v.top } else { v.right - v.left };
    let rad = lado * if medio { 0.5 } else { 0.36 };
    br.SetColor(&trilho);
    dc.FillRoundedRectangle(&rr(v, rad, rad), br);
    // a parte cheia, cortada pela forma da barra
    let cheio = if medio { rf(v.left, v.top, v.left + (v.right - v.left) * vol, v.bottom) } else { rf(v.left, v.bottom - (v.bottom - v.top) * vol, v.right, v.bottom) };
    dc.PushAxisAlignedClip(&cheio, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    br.SetColor(&c(1.0, 1.0, 1.0, if dark { 0.85 } else { 0.95 }));
    dc.FillRoundedRectangle(&rr(v, rad, rad), br);
    dc.PopAxisAlignedClip();
    let (sx, sy) = if medio { (v.left + 28.0, (v.top + v.bottom) / 2.0) } else { ((v.left + v.right) / 2.0, v.bottom - 26.0) };
    let sob = if medio { vol > 0.14 } else { vol > 0.26 };
    let som = if vol < 0.001 { "speaker.slash.fill" } else if vol < 0.34 { "speaker.wave.1.fill" } else if vol < 0.67 { "speaker.wave.2.fill" } else { "speaker.wave.3.fill" };
    simb(dc, br, som, 0xE767, sx, sy, 12.0, if sob { c(0.25, 0.25, 0.27, 1.0) } else { ink });
    let on = dd.radio == 1;
    let estado = |x: bool| tr(if x { "Ligado" } else { "Desligado" });
    for (r, sy, fb, aceso, cor, nome) in [(m, "speaker.slash.fill", 0xE74F, dd.mudo, RED, "Mudo"), (b, "proprio.bluetooth", 0xE702, on, AZUL, "Bluetooth")] {
        let (rad, cor) = ((r.bottom - r.top) / 2.0, tom(cor));
        let (cx, cy) = (r.left + rad, r.top + rad);
        br.SetColor(&if aceso && !medio { cor } else { trilho });
        dc.FillRoundedRectangle(&rr(r, rad, rad), br);
        if medio {
            br.SetColor(&if aceso { cor } else { trilho });
            dc.FillEllipse(&ell(pt(cx, cy), rad - 8.0, rad - 8.0), br);
        }
        let q = if sy == "proprio.bluetooth" { 15.0 } else { 11.0 };
        // sem Bluetooth no PC: apagado
        let cl = if aceso { no_aceso() } else if nome == "Bluetooth" && dd.radio < 0 { sub } else { ink };
        simb(dc, br, sy, fb, cx, cy, q * if medio { 0.85 } else { 1.0 }, cl);
        if medio {
            let x = cx + rad - 2.0;
            txt(dc, br, &corta(&tr(nome), 13.0, FORTE, r.right - x - 10.0), 13.0, FORTE, ESQ, rf(x, cy - 17.0, r.right - 8.0, cy + 1.0), ink, false);
            txt(dc, br, &corta(&estado(aceso), 11.0, MEDIA, r.right - x - 10.0), 11.0, MEDIA, ESQ, rf(x, cy, r.right - 8.0, cy + 16.0), sub, false);
        }
    }
}
/// as linhas das manchetes (o pequeno mostra uma só)
fn casas_noticias(w_: f32, h: f32) -> Vec<RectF> {
    if liquid::on() {
        return liq::casas_noticias_v(w_, h);
    }
    let (y0, passo, n) = if h > SMALL + 1.0 {
        (48.0, 49.0, 6)
    } else if w_ > SMALL + 1.0 {
        (42.0, 40.0, 3)
    } else {
        (42.0, 116.0, 1)
    };
    (0..n).map(|i| y0 + i as f32 * passo).map(|y| rf(18.0, y, w_ - 16.0, y + passo)).collect()
}
unsafe fn noticias(dc: &Dc, br: &Br, w_: f32, h: f32, dark: bool) {
    let dd = d();
    let (ink, sub, trilho) = tintas(dark);
    let nome = if dd.exemplo { tr("Notícias") } else { fonte().1 };
    txt(dc, br, &corta(&nome, 14.0, DWRITE_FONT_WEIGHT_BOLD, w_ - 36.0), 14.0, DWRITE_FONT_WEIGHT_BOLD, ESQ, rf(18.0, 14.0, w_ - 16.0, 36.0), vermelho(dark), false);
    if dd.noticias.is_empty() {
        bloco_meio(dc, br, &tr(if dd.not_erro { "Não foi possível carregar as notícias" } else { "Carregando…" }), rf(14.0, h / 2.0 - 8.0, w_ - 14.0, h / 2.0 + 40.0), sub);
        return;
    }
    let peq = w_ < SMALL + 1.0;
    // no grande, duas linhas por manchete
    let folga = if h > SMALL + 1.0 { 4.0 } else { 0.0 };
    let sz = if h > SMALL + 1.0 { 13.5 } else if peq { 12.5 } else { 12.0 };
    for (i, (r, n)) in casas_noticias(w_, h).into_iter().zip(&dd.noticias).enumerate() {
        if i > 0 {
            br.SetColor(&trilho);
            dc.DrawLine(pt(r.left, r.top), pt(r.right, r.top), br, 1.0, None);
        }
        bloco(dc, br, &n.titulo, sz, FORTE, rf(r.left, r.top + folga, r.right, r.bottom - folga), ink, !peq);
    }
}
unsafe fn foto_w(dc: &Dc, br: &Br, slot: usize, w_: f32, h: f32, dark: bool) {
    let k = kind_foto(slot);
    let r = rf(0.0, 0.0, w_, h);
    if d().fotos[slot].img.as_ref().is_some_and(|i| imagem(dc, i, r, raio(k))) {
        return;
    }
    let (_, sub, _) = tintas(dark);
    if mini(k) {
        simb(dc, br, "photo.on.rectangle", 0xE91B, w_ / 2.0, h / 2.0, 15.0, sub);
        return;
    }
    simb(dc, br, "photo.on.rectangle", 0xE91B, w_ / 2.0, h / 2.0 - 12.0, 20.0, sub);
    bloco_meio(dc, br, &tr("Escolher Foto…"), rf(8.0, h / 2.0 + 16.0, w_ - 8.0, h / 2.0 + 52.0), sub);
}

// ================= cliques
fn abre_nosso(exe: &str) {
    shell::abrir(Some("open"), &format!("{}\\{exe}", shell::dir()), "", &shell::dir(), SW_SHOWNORMAL);
}
fn em(r: &RectF, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
/// clique no ponto (DIPs do widget)
pub fn clique(k: Kind, w_: f32, h: f32, x: f32, y: f32) {
    let dd = d();
    match k {
        Kind::Sistema => abre_nosso(comum::nomes::EXE_MONITOR),
        Kind::Bateria => shell::open_settings(if dd.baterias.first().is_some_and(|b| b.3 == "display") { "energia" } else { "bluetooth" }),
        Kind::Hoje => abre_nosso(comum::nomes::EXE_CALENDAR),
        Kind::Lembretes => match lembrete_em(w_, h, x, y).and_then(|(i, bola)| dd.lembretes.get(i).map(|l| (l.id, l.repete, bola))) {
            Some((id, false, true)) => conclui_lembrete(id),
            _ => abre_nosso(comum::nomes::EXE_REMINDERS),
        },
        Kind::Apps => {
            if let Some(i) = casas_apps(w_, h).iter().position(|r| em(r, x, y)) {
                abre_app(i);
            }
        }
        Kind::Timers => {
            let (b, r) = botoes_timer(w_, h);
            if let Some(i) = b.iter().position(|p| (p.x - x).hypot(p.y - y) <= r + 2.0) {
                // sem a Ilha não há onde o timer aparecer: o Relógio
                if !ilha::timer_do_widget(MINUTOS[i] as f64) {
                    abrir_relogio("temporizador");
                }
                pinta(k);
            }
        }
        Kind::Controles => {
            let [_, m, b] = pecas_controles(w_, h);
            if em(&m, x, y) {
                crate::som::key(VK_VOLUME_MUTE.0 as u32, false);
                som_mudou();
            } else if em(&b, x, y) {
                bluetooth();
            }
        }
        Kind::Noticias => {
            if let Some(n) = casas_noticias(w_, h).iter().position(|r| em(r, x, y)).and_then(|i| dd.noticias.get(i)) {
                shell::abrir(Some("open"), &n.link, "", "", SW_SHOWNORMAL);
            }
        }
        Kind::Foto => abre_foto(0),
        Kind::MiniFoto => abre_foto(1),
        Kind::MiniData => abre_nosso(comum::nomes::EXE_CALENDAR),
        Kind::MiniDisco => shell::abrir_finder(""),
        Kind::MiniLixeira => shell::abrir_finder("shell:RecycleBinFolder"), // só abre, nunca esvazia
        Kind::MiniBluetooth => bluetooth(),
        _ => {}
    }
}
fn abre_foto(slot: usize) {
    let f = &d().fotos[slot];
    if f.img.is_none() {
        escolhe_foto(slot);
    } else {
        shell::abrir(Some("open"), &f.caminho, "", "", SW_SHOWNORMAL);
    }
}
fn bluetooth() {
    let r = central::ilha_estado().radio[1];
    if r >= 0 {
        central::ilha_radio(1, r != 1);
        le_radio();
    }
}
fn conclui_lembrete(id: i32) {
    let f = arquivo("lembretes.txt");
    let tmp = f.with_extension("widget.tmp");
    let ok = std::fs::read_to_string(&f).ok().and_then(|t| conclui(&t, id)).is_some_and(|t| std::fs::write(&tmp, t).is_ok() && std::fs::rename(&tmp, &f).is_ok());
    log!("widgets: lembrete {id} {}", if ok { "concluído" } else { "não mudou" });
    if ok {
        d().feito = id;
        pinta(Kind::Lembretes);
    }
}
/// o ponto está na barra do volume? (aí arrastar muda o volume, não o widget)
pub fn no_volume(k: Kind, w_: f32, h: f32, x: f32, y: f32) -> bool {
    k == Kind::Controles && em(&pecas_controles(w_, h)[0], x, y)
}
pub fn puxa_volume(w_: f32, h: f32, x: f32, y: f32, fim: bool) {
    let r = pecas_controles(w_, h)[0];
    let v = if liquid::on() { volume_em(&r, true, trilho_do_botao(&r), x, y) } else { volume_em(&r, w_ > SMALL + 1.0, (r.left, r.right), x, y) };
    let dd = d();
    let muda = v != dd.vol || dd.mudo;
    if muda {
        central::ilha_volume(v);
        (dd.vol, dd.mudo) = (v, v <= 0.001);
    }
    // um mouse de 1000 Hz não pinta 1000 vezes (issue #329)
    if fim || (muda && anim::now() - dd.vol_pintado >= 8.0) {
        dd.vol_pintado = anim::now();
        pinta(Kind::Controles);
    }
}

// ================= menu de contexto
const ID_FONTE: i32 = 50;
const ID_FONTE_COPIADA: i32 = 58;
const ID_FOTO: i32 = 60;
const ID_APP: i32 = 500;
const ID_APP_OUTRO: i32 = 598;
const ID_APP_PADRAO: i32 = 599;
/// os apps do menu: os escolhidos que não estão no Dock e os do Dock: (alvo, nome)
fn apps_do_menu() -> Vec<(String, String)> {
    let dock = apps::list();
    let mut v: Vec<(String, String)> = escolhidos().into_iter().filter(|t| !dock.iter().any(|a| a.launch == *t)).map(|t| (t.clone(), std::path::Path::new(&t).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or(t))).collect();
    v.extend(dock.iter().filter(|a| !a.launch.is_empty() && !a.launch.contains('|')).map(|a| (a.launch.clone(), a.name.clone())));
    v.truncate(60);
    v
}
pub fn menu_itens(k: Kind) -> Vec<ctxmenu::Item> {
    let it = |label: String, id: i32, checked: bool| ctxmenu::Item { label, id, checked, ..Default::default() };
    match k {
        Kind::Noticias => {
            let (chave, nome, _) = fonte();
            let mut sub: Vec<ctxmenu::Item> = FONTES.iter().enumerate().map(|(i, f)| it(f.1.into(), ID_FONTE + i as i32, chave == f.0)).collect();
            if chave.contains('/') {
                sub.push(it(nome, ID_FONTE + FONTES.len() as i32, true));
            }
            sub.push(ctxmenu::Item::sep());
            sub.push(it(tr("Usar Endereço RSS Copiado"), ID_FONTE_COPIADA, false));
            vec![ctxmenu::Item { label: tr("Fonte das Notícias"), sub, ..Default::default() }]
        }
        Kind::Foto | Kind::MiniFoto => {
            let slot = (k == Kind::MiniFoto) as usize;
            let id = id_foto(slot);
            let tem = !shell::setting(&format!("widget.{id}.arquivo"), "").is_empty();
            let pasta = shell::setting(&format!("widget.{id}.pasta"), "0") == "1";
            let mut v = vec![it(tr("Escolher Foto…"), ID_FOTO, false)];
            if tem {
                v.push(it(tr("Alternar as Fotos da Pasta"), ID_FOTO + 1, pasta));
                if pasta {
                    v.push(it(tr("Próxima Foto"), ID_FOTO + 2, false));
                }
            }
            v
        }
        Kind::Apps => {
            let marcados = alvos_dos_apps();
            let mut sub: Vec<ctxmenu::Item> = apps_do_menu().into_iter().enumerate().map(|(i, (t, n))| it(n, ID_APP + i as i32, marcados.contains(&t))).collect();
            sub.push(ctxmenu::Item::sep());
            sub.push(it(tr("Outro…"), ID_APP_OUTRO, false));
            sub.push(it(tr("Os Primeiros do Dock"), ID_APP_PADRAO, escolhidos().is_empty()));
            vec![ctxmenu::Item { label: tr("Escolher Apps"), sub, ..Default::default() }]
        }
        _ => Vec::new(),
    }
}
/// põe ou tira `alvo` da lista (até 8); ao passar do limite, sai o último
fn troca_app(mut v: Vec<String>, alvo: &str) -> Vec<String> {
    match v.iter().position(|x| x == alvo) {
        Some(i) => {
            v.remove(i);
        }
        None => {
            v.truncate(7);
            v.push(alvo.into());
        }
    }
    v
}
fn grava_apps(v: &[String]) {
    shell::set_setting("widget.apps.lista", &v.join("|"));
    le_apps();
}
/// `apps_menu`: a lista como estava ao abrir o menu (o Dock pode mudar com ele aberto)
pub fn menu_escolhe(k: Kind, id: i32, apps_menu: &[(String, String)]) -> bool {
    match (k, id) {
        (Kind::Noticias, ID_FONTE_COPIADA) => {
            match comum::util::clipboard_get_text(s().menu_owner).map(|t| t.trim().to_string()).filter(|t| parte_url(t).is_some()) {
                Some(u) => {
                    shell::set_setting("widget.noticias.fonte", &u);
                    busca_noticias();
                    pinta(k);
                }
                None => crate::alertas::confirm(&tr("Nenhum endereço RSS copiado"), &tr("Copie o endereço do RSS (começa com https://) e escolha esta opção de novo."), "OK", Box::new(|| {}), ""),
            }
        }
        (Kind::Noticias, _) if id >= ID_FONTE && id < ID_FONTE_COPIADA => {
            if let Some(f) = FONTES.get((id - ID_FONTE) as usize) {
                shell::set_setting("widget.noticias.fonte", f.0);
                busca_noticias();
                pinta(k);
            }
        }
        (Kind::Foto | Kind::MiniFoto, _) if (ID_FOTO..ID_FOTO + 3).contains(&id) => {
            let slot = (k == Kind::MiniFoto) as usize;
            match id - ID_FOTO {
                0 => escolhe_foto(slot),
                1 => {
                    let ch = format!("widget.{}.pasta", id_foto(slot));
                    let on = shell::setting(&ch, "0") == "1";
                    shell::set_setting(&ch, if on { "0" } else { "1" });
                    le_foto(slot, false);
                }
                _ => le_foto(slot, true),
            }
        }
        (Kind::Apps, ID_APP_OUTRO) => {
            std::thread::spawn(|| {
                let Some(p) = apps::pick_file(&tr("Apps"), &format!("{}|*.exe;*.lnk", tr("Apps"))) else { return };
                shell::na_interface(Box::new(move || {
                    let v = alvos_dos_apps();
                    if !v.contains(&p) {
                        grava_apps(&troca_app(v, &p));
                    }
                }));
            });
        }
        (Kind::Apps, ID_APP_PADRAO) => grava_apps(&[]),
        (Kind::Apps, _) if id >= ID_APP && id < ID_APP_OUTRO => {
            if let Some((t, _)) = apps_menu.get((id - ID_APP) as usize) {
                grava_apps(&troca_app(alvos_dos_apps(), t));
            }
        }
        _ => return false,
    }
    true
}
pub fn menu_apps(k: Kind) -> Vec<(String, String)> {
    if k == Kind::Apps {
        apps_do_menu()
    } else {
        Vec::new()
    }
}

// ================= modo foto
/// um pôr do sol simples (não usa nenhuma foto da pessoa); `n` troca as cores
fn paisagem(n: usize) -> ui::Img {
    let px = (0..256 * 256i32).flat_map(|p| {
        let (px, py) = (p % 256, p / 256);
        let sol = (px - 170).pow(2) + (py - 120).pow(2) < 30 * 30;
        let morro = py > 190 + ((px as f32 / 40.0).sin() * 18.0) as i32;
        let mut q = if morro { [70, 45, 40, 255] } else if sol { [190, 235, 255, 255] } else { [(170 - py / 2) as u8, (90 + py / 2) as u8, (120 + py / 2) as u8, 255] };
        q[..3].rotate_left(n % 3);
        q
    });
    ui::Img { w: 256, h: 256, px: px.collect() }
}
pub fn exemplo() {
    let agora = now_min();
    let hj = day_start(agora);
    let dd = d();
    dd.exemplo = true;
    (dd.cpu, dd.mem, dd.mem_gb, dd.disco) = (24, 58, (9.3, 16.0), (212 << 30, 476 << 30));
    dd.baterias = vec![(tr("Este PC"), 82, true, "display"), ("AirPods".into(), 64, false, "airpods.gen3"), ("Mouse".into(), 15, false, "computermouse.fill")];
    let l = |id, t: &str, data, cor| Lembrete { id, titulo: t.into(), data, cor, repete: false };
    dd.lembretes = vec![l(1, "Pagar a conta de luz", agora - 1500, 1), l(2, "Ligar para o dentista", agora + 90, 0), l(3, "Comprar café e pão integral para a semana", 0, 4), l(4, "Regar as plantas", 0, 4), l(5, "Ler um capítulo do livro", 0, 6)];
    let e = |ini, dia, t: &str, cor| Evento { ini, fim: ini + if dia { 1440 } else { 60 }, dia, titulo: t.into(), cor };
    dd.eventos = vec![e(hj, true, "Aniversário da Ana", 1), e(hj + 1439, false, "Reunião do projeto", 0), e(hj + 1440 + 600, false, "Academia", 3)];
    let (g, f) = ("exemplo".to_string(), |n: &str| format!("https://exemplo.com/{n}"));
    dd.apps = ["Finder", "Safari", "Music", "Photos", "Notes", "Calendar", "Weather", "Terminal"]
        .iter()
        .map(|n| {
            let i = ui::load_png(&apps::pack_icon_by_name(n, "")).unwrap_or(ui::Img { w: 0, h: 0, px: Vec::new() });
            veste(g.clone(), n.to_string(), i.w, i.h, i.px)
        })
        .collect();
    dd.noticias = ["Telescópio registra a imagem mais detalhada de uma galáxia vizinha", "Cidade inaugura parque com dez quilômetros de ciclovia", "Pesquisa mostra por que dormir bem ajuda a memória, e o que muda depois de uma semana inteira de noites mal dormidas", "Museu abre exposição gratuita no fim de semana", "Seleção vence e garante vaga na final", "Feira do livro começa na sexta"].iter().enumerate().map(|(i, t)| Noticia { titulo: t.to_string(), link: f(&i.to_string()), foto: (i != 2).then(|| paisagem(i)) }).collect();
    for x in dd.fotos.iter_mut() {
        (x.img, x.data) = (Some(paisagem(0)), "12 jun. 2026".into());
    }
    (dd.vol, dd.mudo, dd.radio, dd.lixeira) = (0.6, false, 1, 12);
}

#[cfg(test)]
mod testes {
    use super::*;

    const LEMB: &str = "\u{feff}# Lembretes\nL\t1\tCasa\t4\nL\t2\tObra\t1\nR\t3\t1\t0\t0\tSem data\t\t0\t0\t0\nR\t4\t2\t0\t900\tDepois\t\t0\t0\t0\nR\t5\t2\t0\t100\tAtrasado\tnota\\tcom tab\t1\t0\t0\nR\t6\t1\t1\t50\tFeito\t\t0\t0\t0\nR\t7\t1\t0\t950\tRepete\t\t0\t1\t0\n";

    #[test]
    fn ordem_dos_lembretes() {
        let v = le_lembretes(LEMB);
        assert_eq!(v.iter().map(|l| l.id).collect::<Vec<_>>(), [5, 4, 7, 3]);
        assert_eq!((v[0].cor, v[3].cor), (1, 4));
        assert!(v[2].repete && !v[0].repete);
        assert!(le_lembretes("").is_empty());
    }
    #[test]
    fn concluir_so_muda_aquele_lembrete() {
        let t = conclui(LEMB, 5).unwrap();
        let dif: Vec<(&str, &str)> = LEMB.lines().zip(t.lines()).filter(|(a, b)| a != b).collect();
        assert_eq!(dif, [("R\t5\t2\t0\t100\tAtrasado\tnota\\tcom tab\t1\t0\t0", "R\t5\t2\t1\t100\tAtrasado\tnota\\tcom tab\t1\t0\t0")]);
        assert_eq!(t.len(), LEMB.len());
        // com CRLF também
        let crlf = LEMB.replace('\n', "\r\n");
        assert_eq!(conclui(&crlf, 3).unwrap(), crlf.replace("R\t3\t1\t0", "R\t3\t1\t1"));
        // já feito, que se repete, e que não existe: nada a gravar
        assert_eq!([conclui(LEMB, 6), conclui(LEMB, 7), conclui(LEMB, 99)], [None, None, None]);
    }
    #[test]
    fn eventos_que_faltam() {
        let t = "C\t1\tCasa\t0\t1\nC\t2\tFora\t0\t0\nE\t1\t500\t560\t0\tAcabou\t0\t\t1\nE\t2\t900\t960\t0\tDepois\t2\t\t1\nE\t3\t590\t650\t0\tAgora\t0\t\t1\nE\t4\t700\t760\t0\tDesligado\t0\t\t2\nE\t5\t5000\t5060\t0\tLonge\t0\t\t1\nE\t6\t0\t1440\t1\tDia\t0\t\t1\n";
        assert_eq!(le_eventos(t, 600, 2000).iter().map(|e| e.titulo.as_str()).collect::<Vec<_>>(), ["Dia", "Agora", "Depois"]);
    }
    #[test]
    fn rss_e_atom() {
        let x = "<rss><channel><title>Canal</title><link>https://a.b/</link><item><title><![CDATA[Um & dois]]></title><link>https://a.b/1?x=1&amp;y=2</link></item>\
            <item><titulo/><title>Aspas &quot;&#233;&#x27; R&D <b>x</b></title><link><![CDATA[https://a.b/2]]></link></item>\
            <item><title>Ruim</title><link>file:///c:/windows/system32/calc.exe</link></item><item><title>Sem link</title></item><item><title>Corta";
        assert_eq!(le_rss(x), [("Um & dois".to_string(), "https://a.b/1?x=1&y=2".to_string(), None), ("Aspas \"é' R&D x".into(), "https://a.b/2".into(), None)]);
        let a = "<feed><title>F</title><entry><title type=\"html\">Olá</title><link rel=\"alternate\" href=\"https://c.d/x\"/></entry></feed>";
        assert_eq!(le_rss(a), [("Olá".to_string(), "https://c.d/x".to_string(), None)]);
        assert!(le_rss("").is_empty() && le_rss("<html>erro &</html>").is_empty());
        assert_eq!(sem_marcas("ação & é;"), "ação & é;");
    }
    #[test]
    fn imagem_da_noticia() {
        let ok = |x: &str, u: &str| assert_eq!(imagem_de(x).as_deref(), Some(u));
        ok("<media:content url=\"https://a.b/1.jpg?x=1&amp;y=2\" medium=\"image\"/>", "https://a.b/1.jpg?x=1&y=2");
        ok("<media:thumbnail width=\"240\" url='https://a.b/t.jpg'/>", "https://a.b/t.jpg");
        // o vídeo fica de fora, e vale a imagem que vem depois
        ok("<media:content type=\"video/mp4\" url=\"https://a.b/v.mp4\"/><enclosure url=\"https://a.b/e.png\" type=\"image/png\"/>", "https://a.b/e.png");
        ok("<description><![CDATA[<p>Oi</p><img alt=\"x\" src=\"https://a.b/c.jpg\">]]></description>", "https://a.b/c.jpg");
        ok("<description>&lt;img src=&quot;https://a.b/d.jpg&quot;&gt;</description>", "https://a.b/d.jpg");
        // sem imagem, sem https, outro protocolo, cortado no meio
        for x in ["", "<title>a</title>", "<enclosure url=\"http://a.b/1.jpg\"/>", "<img src=\"file:///c:/x.png\">", "<media:content thumburl=\"https://a.b/1.jpg\"/>", "<media:content url=", "<img src"] {
            assert_eq!(imagem_de(x), None, "{x}");
        }
        assert!(foto_da_web(&[0xFF, 0xD8, 0xFF, 0xE0]) && foto_da_web(b"RIFF\0\0\0\0WEBPVP8 ") && !foto_da_web(b"<svg>") && !foto_da_web(b"") && !foto_da_web(b"RIFF"));
    }
    #[test]
    fn noticias_sem_repetir() {
        let n = |t: &str, l: &str, u: &str| (t.to_string(), l.to_string(), (!u.is_empty()).then(|| u.to_string()));
        let titulos = |v: &[(String, String, Option<String>)]| v.iter().map(|x| x.1.clone()).collect::<Vec<_>>().join("");
        let v = vec![
            n("Previsão do tempo hoje para Fortaleza (CE): sol com algumas nuvens", "a", "1"),
            n("Previsão do tempo hoje para Teresina (PI): sol com muitas nuvens", "b", "2"),
            n("Previsão do tempo hoje para Palmas (TO): chove rápido durante o dia", "c", "3"),
            n("Seleção vence a Argentina e garante vaga na final", "d", "4"),
            n("Técnico da seleção fala sobre a final de domingo", "e", "5"),
            n("Outra matéria qualquer", "f", "4"),
            n("Museu abre exposição gratuita", "g", ""),
        ];
        // uma previsão só, as duas da seleção, e a imagem 4 uma vez
        assert_eq!(titulos(&escolhe_noticias(v.clone(), &[])), "adeg");
        // as vistas vão para o fim, a mais antiga primeiro; a previsão de amanhã conta como vista
        let vistas = [n("Técnico da seleção fala sobre a final de domingo", "e", ""), n("Previsão do tempo hoje para Natal (RN)", "x", "")].map(|x| (x.0, x.1));
        assert_eq!(titulos(&escolhe_noticias(v.clone(), &vistas)), "dgea");
        assert!(escolhe_noticias(Vec::new(), &vistas).is_empty());
        assert!(parecidos("Incêndio atinge prédio histórico no centro de Lisboa", "Prédio histórico no centro de Lisboa: incêndio atinge") && !parecidos("Ao vivo", "Agora"));
    }
    #[test]
    fn fotos_sem_repetir() {
        // a foto "2x" é quase igual à "2"
        let img = |u: &str| {
            let k: u8 = u[..1].parse().unwrap();
            ui::Img { w: 20, h: 10, px: (0..200).flat_map(|p| [k * 25, if p % 20 < 10 { 200 } else { 40 }, (u.len() as u8 - 1) * 6, 255]).collect() }
        };
        let lista = |us: &[&str]| us.iter().enumerate().map(|(i, u)| (i.to_string(), i.to_string(), (!u.is_empty()).then(|| u.to_string()))).collect::<Vec<_>>();
        let ver = |v: &[Noticia]| v.iter().map(|n| format!("{}{}", n.titulo, if n.foto.is_some() { "*" } else { "" })).collect::<Vec<_>>().join(" ");
        let mut pedidos = 0;
        let mut baixa = |u: &str| {
            pedidos += 1;
            Some(img(u))
        };
        assert_eq!(ver(&com_fotos(lista(&["2", "2x", "5", "", "8", "9"]), &mut baixa)), "0* 2* 3 4* 1 5");
        // menos de quatro matérias: a repetida aparece sem foto
        assert_eq!(ver(&com_fotos(lista(&["2", "2", "2x"]), &mut baixa)), "0* 1 2");
        pedidos = 0;
        let mut baixa = |u: &str| {
            pedidos += 1;
            Some(img(u))
        };
        assert_eq!(com_fotos(lista(&["2"; 40]), &mut baixa).len(), 12);
        assert_eq!(pedidos, 10);
        // sem conexão para as fotos
        assert_eq!(ver(&com_fotos(lista(&["1", "2"]), |_| None)), "0 1");
    }
    #[test]
    fn evento_no_dia() {
        let hj = day_start(now_min());
        let am = dia_seguinte(hj);
        let e = |ini, fim| Evento { ini, fim, dia: false, titulo: String::new(), cor: 0 };
        assert!(no_dia(&e(hj + 60, hj + 120), hj) && !no_dia(&e(hj + 60, hj + 120), am));
        assert!(no_dia(&e(hj - 3000, am + 10), hj) && no_dia(&e(hj - 3000, am + 10), am)); // vários dias
        assert!(!no_dia(&e(hj, am), am)); // o dia inteiro acaba à meia-noite
    }
    #[test]
    fn endereco_do_rss() {
        assert_eq!(parte_url(" https://a.com/rss.xml?x=1 "), Some(("a.com".into(), "/rss.xml?x=1".into())));
        assert_eq!(parte_url("https://a.com"), Some(("a.com".into(), "/".into())));
        for u in ["http://a.com/rss", "file:///c:/x", "https://", "texto qualquer", "https://a b.com/", "https://user@a.com/", "ação çãé"] {
            assert_eq!(parte_url(u), None, "{u}");
        }
        assert!(FONTES.iter().all(|f| parte_url(f.2).is_some()));
    }
    #[test]
    fn alvos_dos_cliques() {
        for (w_, h) in [(SMALL, SMALL), (MEDIUM, SMALL), (MEDIUM, LARGE)] {
            let dentro = |r: &RectF| r.left >= 0.0 && r.top >= 0.0 && r.right <= w_ && r.bottom <= h;
            let sem_cruzar = |v: &[RectF]| v.iter().enumerate().all(|(i, a)| dentro(a) && v[i + 1..].iter().all(|b| a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top));
            assert!(sem_cruzar(&casas_apps(w_, h)) && sem_cruzar(&casas_noticias(w_, h)) && sem_cruzar(&liq::casas_noticias_v(w_, h)));
            let v = liq::linhas_lembretes_v(w_, h);
            assert!(v.1 + v.2 * v.3 as f32 <= h);
            if h < SMALL + 1.0 {
                assert!(sem_cruzar(&pecas_controles(w_, h)) && sem_cruzar(&pecas_controles_v(w_, h)));
                // a barra deitada vai de 0 a 100 % dentro da área de arrastar
                let r = pecas_controles_v(w_, h)[0];
                let t = trilho_do_botao(&r);
                assert!(t.0 > r.left && t.1 < r.right && t.1 - t.0 > 50.0);
                assert_eq!([r.left, t.0, (t.0 + t.1) / 2.0, t.1, r.right].map(|x| volume_em(&r, true, t, x, 0.0)), [0.0, 0.0, 0.5, 1.0, 1.0]);
                assert_eq!([100.0, 50.0, 0.0].map(|y| volume_em(&rf(0.0, 0.0, 10.0, 100.0), false, (0.0, 0.0), 0.0, y)), [0.0, 0.5, 1.0]);
                let (b, r) = botoes_timer(w_, h);
                assert!(b.iter().enumerate().all(|(i, p)| p.x >= r && p.y >= r && b[i + 1..].iter().all(|q| (p.x - q.x).hypot(p.y - q.y) >= 2.0 * r)));
            }
            let (x0, y0, passo, n) = linhas_lembretes(w_, h);
            assert!(y0 + passo * n as f32 <= h);
            assert_eq!(lembrete_em(w_, h, x0 + 9.0, y0 + passo * 1.5), Some((1, true)));
            assert_eq!(lembrete_em(w_, h, x0 + 60.0, y0 + passo * 0.5), Some((0, false)));
        }
    }
    #[test]
    fn rodizio_e_lista_de_apps() {
        let v = ["a", "b", "c"].map(String::from);
        assert_eq!([proxima(&v, ""), proxima(&v, "a"), proxima(&v, "bb"), proxima(&v, "c")], [0, 1, 2, 0]);
        assert_eq!(proxima(&[], "x"), 0);
        assert_eq!(troca_app(v.to_vec(), "b"), ["a", "c"]);
        let oito: Vec<String> = (0..8).map(|i| i.to_string()).collect();
        let t = troca_app(oito, "x");
        assert_eq!((t.len(), t[7].as_str(), t[6].as_str()), (8, "x", "6"));
    }
}
