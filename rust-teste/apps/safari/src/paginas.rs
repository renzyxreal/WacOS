//! O que o Safari faz dentro das páginas além do motor: a folha de estilo da pessoa, Ocultar Itens que Distraem, o
//! aviso antes de um site sem HTTPS, e os dados que os sites guardaram (Ajustes > Privacidade > Gerenciar).

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use comum::*;
use comum::windows::core::Interface;

use crate::texto::t;
use crate::{a, dados, web};

// ------------------------------------------------------------------ folha de estilo (Ajustes > Avançado)
static ESTILOS: Global<Option<std::collections::HashMap<u32, String>>> = Global::new(None);
fn js_do_estilo(css: &str) -> String {
    // uma folha "construída": vale mesmo nos sites que proíbem <style> (CSP) e some ao trocar
    format!(
        "(()=>{{const c={};if(window.__sfCss)document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==window.__sfCss);window.__sfCss=null;if(!c)return;const s=new CSSStyleSheet();s.replaceSync(c);window.__sfCss=s;document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}})()",
        serde_json::to_string(css).unwrap_or_else(|_| "\"\"".into())
    )
}
/// põe (ou troca, ou tira) a folha na aba; `nova`: a aba acabou de nascer, sem página ainda
pub fn estilo(id: u32, wv: &ICoreWebView2, nova: bool) {
    let caminho = a().ajustes.folha_estilo.clone();
    let css = if caminho.is_empty() { String::new() } else { std::fs::read_to_string(&caminho).unwrap_or_default() };
    let mapa = ESTILOS.get().get_or_insert_with(Default::default);
    unsafe {
        if let Some(s) = mapa.remove(&id).filter(|_| !nova) {
            let _ = wv.RemoveScriptToExecuteOnDocumentCreated(pc(&wz(&s)));
        }
        let js = js_do_estilo(&css);
        if !css.is_empty() {
            let _ = wv.AddScriptToExecuteOnDocumentCreated(
                pc(&wz(&js)),
                &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, s| {
                    ESTILOS.get().get_or_insert_with(Default::default).insert(id, s);
                    Ok(())
                })),
            );
        }
        if !nova {
            web::script(wv, &js, |_| {});
        }
    }
}
pub fn aplicar_estilo() {
    for t in &a().abas {
        if let Some(wv) = &t.wv {
            estilo(t.id, wv, false);
        }
    }
}

// ------------------------------------------------------------------ Ocultar Itens que Distraem
/// os itens escondidos numa janela privada (somem com ela)
static OCULTOS_SESSAO: Global<Vec<(String, String)>> = Global::new(Vec::new());
pub fn ocultos(dom: &str) -> Vec<String> {
    let v = if a().privado { OCULTOS_SESSAO.get().clone() } else { dados::ocultos() };
    v.into_iter().filter(|x| x.0 == dom).map(|x| x.1).collect()
}
/// a página mandou o seletor do que foi clicado
pub fn ocultar(url: &str, seletor: &str) {
    let dom = dados::dominio(url);
    let ja = ocultos(&dom);
    if dom.is_empty() || seletor.is_empty() || seletor.len() > 1000 || ja.len() >= 200 || ja.iter().any(|s| s == seletor) {
        return;
    }
    if a().privado {
        OCULTOS_SESSAO.get().push((dom, seletor.into()));
    } else {
        let mut v = dados::ocultos();
        v.push((dom, seletor.into()));
        dados::salvar_ocultos(&v);
    }
}
fn js_dos_ocultos(s: &[String]) -> String {
    format!(
        "(()=>{{const l={};if(window.__sfOc)document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==window.__sfOc);const s=new CSSStyleSheet();for(const q of l)try{{document.querySelector(q);s.insertRule(q+'{{display:none!important}}')}}catch(e){{}}window.__sfOc=s;document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}})()",
        serde_json::to_string(s).unwrap_or_else(|_| "[]".into())
    )
}
/// a página carregou: os itens que a pessoa escondeu neste site somem de novo
pub fn aplicar_ocultos(id: u32) {
    let Some((wv, url)) = a().aba(id).and_then(|t| t.wv.clone().map(|w| (w, t.url.clone()))) else { return };
    let s = ocultos(&dados::dominio(&url));
    if !s.is_empty() {
        web::script(&wv, &js_dos_ocultos(&s), |_| {});
    }
}
pub fn mostrar_ocultos() {
    let (id, dom) = (a().cur().id, dados::dominio(&a().cur().url));
    if a().privado {
        OCULTOS_SESSAO.get().retain(|x| x.0 != dom);
    } else {
        let mut v = dados::ocultos();
        v.retain(|x| x.0 != dom);
        dados::salvar_ocultos(&v);
    }
    if let Some(wv) = a().aba(id).and_then(|t| t.wv.clone()) {
        web::script(&wv, &js_dos_ocultos(&[]), |_| {});
    }
}
/// escolher o que some: cada clique esconde um item, até "Pronto" (ou Esc)
pub fn escolher_ocultos(wv: &ICoreWebView2) {
    let j = |s: &str| serde_json::to_string(s).unwrap_or_default();
    let js = format!(
        r#"(()=>{{if(window.__sfPick)return;window.__sfPick=1;
const box=document.createElement('div');box.style.cssText='all:initial;position:fixed;z-index:2147483646;pointer-events:none;border:2px solid #0a84ff;background:rgba(10,132,255,.18);border-radius:6px;display:none';
const bar=document.createElement('div');bar.style.cssText='all:initial;position:fixed;z-index:2147483647;left:50%;top:14px;transform:translateX(-50%);display:flex;gap:14px;align-items:center;padding:8px 8px 8px 16px;border-radius:20px;background:rgba(44,44,46,.96);color:#fff;font:13px system-ui;box-shadow:0 4px 18px rgba(0,0,0,.35)';
const tx=document.createElement('span');tx.textContent={dica};const ok=document.createElement('button');ok.textContent={pronto};ok.style.cssText='all:initial;cursor:default;font:13px system-ui;color:#fff;background:#0a84ff;border-radius:13px;padding:5px 14px';
bar.append(tx,ok);document.documentElement.append(box,bar);
const sel=e=>{{const p=[];while(e&&e.nodeType===1&&e!==document.body&&e!==document.documentElement){{if(e.id&&document.querySelectorAll('#'+CSS.escape(e.id)).length===1){{p.unshift('#'+CSS.escape(e.id));return p.join('>')}}let n=1,s=e;while((s=s.previousElementSibling))if(s.localName===e.localName)n++;p.unshift(CSS.escape(e.localName)+':nth-of-type('+n+')');e=e.parentElement}}return p.length?'body>'+p.join('>'):''}};
const alvo=e=>{{const x=e.composedPath()[0];return bar.contains(x)||x===document.body||x===document.documentElement||!(x instanceof Element)?null:e.target}};
const mv=e=>{{const x=alvo(e);if(!x){{box.style.display='none';return}}const r=x.getBoundingClientRect();Object.assign(box.style,{{display:'block',left:r.left+'px',top:r.top+'px',width:r.width+'px',height:r.height+'px'}})}};
const fim=()=>{{for(const k of ev)document.removeEventListener(k[0],k[1],true);box.remove();bar.remove();delete window.__sfPick}};
const ck=e=>{{e.preventDefault();e.stopImmediatePropagation();if(bar.contains(e.target)){{if(e.type==='click'&&e.composedPath().includes(ok))fim();return}}if(e.type!=='click')return;const x=alvo(e);if(!x)return;const s=sel(x);if(!s)return;box.style.display='none';
const some=()=>{{x.style.setProperty('display','none','important')}};const an=x.animate([{{opacity:1,filter:'blur(0)'}},{{opacity:0,filter:'blur(8px)'}}],350);an.onfinish=some;an.oncancel=some;chrome.webview.postMessage(JSON.stringify({{sf:'ocultar',s}}))}};
const kd=e=>{{if(e.key==='Escape'){{e.preventDefault();e.stopImmediatePropagation();fim()}}}};
const ev=[['mousemove',mv],['click',ck],['mousedown',ck],['mouseup',ck],['pointerdown',ck],['keydown',kd]];for(const k of ev)document.addEventListener(k[0],k[1],true)}})()"#,
        dica = j(&t("Click an item to hide it.")),
        pronto = j(&t("Done")),
    );
    web::script(wv, &js, |_| {});
}

// ------------------------------------------------------------------ sites sem HTTPS (Ajustes > Segurança)
static HTTP_LIBERADOS: Global<Vec<String>> = Global::new(Vec::new());
fn host(url: &str) -> String {
    let r = url.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
    let r = r.rsplit('@').next().unwrap_or("");
    if r.starts_with('[') { r.split(']').next().unwrap_or("").trim_start_matches('[').to_lowercase() } else { r.split(':').next().unwrap_or("").to_lowercase() }
}
/// computadores da própria rede (o roteador, um servidor de teste) não têm HTTPS mesmo
fn da_rede(h: &str) -> bool {
    if h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") || !h.contains('.') {
        return true;
    }
    match h.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Err(_) => false,
    }
}
/// esta navegação deve parar no aviso?
pub fn avisar_http(url: &str) -> bool {
    a().ajustes.aviso_http && url.to_lowercase().starts_with("http://") && !da_rede(&host(url)) && !HTTP_LIBERADOS.get().contains(&host(url))
}
pub fn liberar_http(url: &str) {
    HTTP_LIBERADOS.get().push(host(url));
}

// ------------------------------------------------------------------ dados dos sites (Ajustes > Privacidade)
#[derive(Clone)]
struct Cookie {
    nome: String,
    dominio: String,
    caminho: String,
}
/// None: a lista está fechada
static COOKIES: Global<Option<Vec<Cookie>>> = Global::new(None);
fn site(dominio: &str) -> &str {
    dominio.trim_start_matches('.').trim_start_matches("www.")
}
fn ler_cookies(json: &str) -> Vec<Cookie> {
    let j: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let tx = |c: &serde_json::Value, k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    j.get("cookies").and_then(|v| v.as_array()).map(|v| v.iter().map(|c| Cookie { nome: tx(c, "name"), dominio: tx(c, "domain"), caminho: tx(c, "path") }).collect()).unwrap_or_default()
}
pub fn abrir_dados() {
    web::com_motor(|wv| {
        web::cdp_resposta(wv, "Network.getAllCookies", "{}", |r| {
            *COOKIES.get() = Some(ler_cookies(&r));
            crate::invalidar();
        });
    });
}
pub fn fechar_dados() {
    *COOKIES.get() = None;
}
/// os sites com dados e quantos cookies cada um tem, em ordem alfabética
pub fn dados_dos_sites() -> Option<Vec<(String, usize)>> {
    let c = COOKIES.get().as_ref()?;
    let mut m: std::collections::BTreeMap<String, usize> = Default::default();
    for x in c {
        *m.entry(site(&x.dominio).to_string()).or_default() += 1;
    }
    Some(m.into_iter().collect())
}
/// apaga os cookies e o armazenamento de um site (None: de todos)
pub fn apagar_dados(qual: Option<String>) {
    let Some(lista) = COOKIES.get().as_mut() else { return };
    let (saem, ficam): (Vec<Cookie>, Vec<Cookie>) = lista.drain(..).partition(|c| qual.as_ref().is_none_or(|q| site(&c.dominio) == q));
    *lista = ficam;
    if qual.is_none() {
        web::limpar_sites();
        return crate::invalidar();
    }
    web::com_motor(move |wv| {
        let mut hosts: Vec<String> = Vec::new();
        for c in &saem {
            web::cdp(wv, "Network.deleteCookies", &serde_json::json!({"name": c.nome, "domain": c.dominio, "path": c.caminho}).to_string());
            let h = c.dominio.trim_start_matches('.').to_string();
            for h in [format!("www.{}", site(&h)), h] {
                if !hosts.contains(&h) {
                    hosts.push(h);
                }
            }
        }
        for h in hosts {
            web::cdp(wv, "Storage.clearDataForOrigin", &serde_json::json!({"origin": format!("https://{h}"), "storageTypes": "local_storage,indexeddb,websql,service_workers,cache_storage,file_systems"}).to_string());
        }
    });
    crate::invalidar();
}

/// apaga os cookies, logins e dados do motor de um perfil que a pessoa apagou: abre um controlador escondido nele só
/// para pedir que o motor o apague
pub fn apagar_perfil_do_motor(nome: String) {
    let Some(env) = a().env.clone() else { return };
    unsafe {
        // um perfil que o motor nunca abriu não tem o que apagar (pedir criaria a pasta dele)
        let dados = env.cast::<ICoreWebView2Environment7>().map(|e| web::texto_de(|p| e.UserDataFolder(p))).unwrap_or_default();
        if !std::path::Path::new(&dados).join("EBWebView").join(format!("WV2Profile_{nome}")).is_dir() {
            return;
        }
        let Ok(env10) = env.cast::<ICoreWebView2Environment10>() else { return };
        let Ok(o) = env10.CreateCoreWebView2ControllerOptions() else { return };
        let _ = o.SetProfileName(pc(&wz(&nome)));
        let h = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |_, ctl| {
            let Some(ctl) = ctl else { return Ok(()) };
            let apagou = ctl.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_13>()).and_then(|w| w.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile8>()).and_then(|p| p.Delete());
            crate::log(&format!("perfil do motor apagado: {}", apagou.is_ok()));
            if apagou.is_err() {
                let _ = ctl.Close();
            }
            Ok(())
        }));
        let _ = env10.CreateCoreWebView2ControllerWithOptions(a().hwnd, &o, &h);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn a_rede_de_casa_nao_precisa_de_https() {
        for u in ["http://localhost:3000/", "http://192.168.0.1/", "http://10.1.2.3:8080/x", "http://roteador/", "http://nas.local/", "http://127.0.0.1"] {
            assert!(da_rede(&host(u)), "{u}");
        }
        for u in ["http://example.com/", "http://8.8.8.8/", "http://localhost.evil.com/", "http://user@example.com:80/"] {
            assert!(!da_rede(&host(u)), "{u}");
        }
    }
    #[test]
    fn cookies_por_site() {
        let v = ler_cookies(r#"{"cookies":[{"name":"a","domain":".google.com","path":"/"},{"name":"b","domain":"www.google.com","path":"/x"}]}"#);
        assert_eq!(v.iter().map(|c| site(&c.dominio)).collect::<Vec<_>>(), ["google.com", "google.com"]);
        assert!(ler_cookies("lixo").is_empty());
    }
}
