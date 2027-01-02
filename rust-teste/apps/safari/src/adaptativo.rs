//! Modo Escuro Adaptativo (Safari 27.3): com o WacOS no escuro, um site claro que não tem tema escuro ganha uma versão
//! escura feita pelo motor (o escurecimento automático do Chromium, pelo DevTools). O site que declara
//! `color-scheme: only light` fica como está, como no Safari.
//! A escolha por site fica com as permissões (tipo "dark"); na janela privada, só na memória.

use crate::{a, dados, web};

/// os sites em que a pessoa fechou a faixa nesta janela (a faixa não volta a oferecer)
static DISPENSADOS: comum::Global<Vec<String>> = comum::Global::new(Vec::new());

/// a escolha do site vale mais que o ajuste; no claro, nunca
fn decidir(escuro: bool, site: Option<bool>, modo: &str) -> bool {
    escuro && site.unwrap_or(modo == "auto")
}
fn do_site(url: &str) -> Option<bool> {
    dados::permissao(&dados::dominio(url), "dark")
}
pub fn ligado_em(url: &str) -> bool {
    url.starts_with("http") && decidir(crate::escuro(), do_site(url), &a().ajustes.escuro_adaptativo)
}

/// liga ou desliga o escurecimento na aba, conforme o endereço dela (só fala com o motor quando muda)
pub fn aplicar(id: u32) {
    let Some(t) = a().aba_mut(id) else { return };
    let quer = ligado_em(&t.url);
    let Some(wv) = t.wv.clone().filter(|_| quer != t.escura) else { return };
    t.escura = quer;
    web::cdp(&wv, "Emulation.setAutoDarkModeOverride", if quer { r#"{"enabled":true}"# } else { "{}" });
    web::papel_da_pagina(id);
}
/// o ajuste, a escolha de um site ou o claro/escuro do WacOS mudou
pub fn todas() {
    let ids: Vec<u32> = a().abas.iter().map(|t| t.id).collect();
    for id in ids {
        aplicar(id);
        if let Some(t) = a().aba_mut(id) {
            t.oferta_escura &= crate::escuro() && !t.escura && a().ajustes.escuro_adaptativo == "perguntar";
        }
    }
}

/// a página terminou de carregar: é clara e não tem tema escuro? a faixa oferece (ajuste em Perguntar)
pub fn detectar(id: u32) {
    const JS: &str = r#"(function(){var d=document,r=d.documentElement,m=d.querySelector('meta[name="color-scheme"]');
if(/dark|only/.test(getComputedStyle(r).colorScheme+' '+(m?m.content:'')))return 0;
function f(e){if(!e)return null;var n=(getComputedStyle(e).backgroundColor.match(/[\d.]+/g)||[]).map(Number);return n.length<3||n[3]===0?null:n}
var c=f(d.body)||f(r)||[255,255,255];return 0.299*c[0]+0.587*c[1]+0.114*c[2]>150?1:0})()"#;
    if !crate::escuro() || a().ajustes.escuro_adaptativo != "perguntar" {
        return;
    }
    let Some(t) = a().aba(id) else { return };
    let url = t.url.clone();
    if t.inicio || !url.starts_with("http") || do_site(&url).is_some() || DISPENSADOS.get().contains(&dados::dominio(&url)) {
        return;
    }
    let Some(wv) = t.wv.clone() else { return };
    web::script(&wv, JS, move |r| {
        if r.trim() != "1" {
            return;
        }
        if let Some(t) = a().aba_mut(id).filter(|t| t.url == url) {
            t.oferta_escura = true;
            crate::posicionar();
            crate::invalidar();
        }
    });
}

/// a faixa: Experimentar guarda o site; o X só dispensa nesta janela
pub fn responder(sim: bool) {
    let dom = dados::dominio(&a().cur().url);
    a().cur().oferta_escura = false;
    if sim {
        escolher(&dom, true);
    } else {
        DISPENSADOS.get().push(dom);
    }
    crate::posicionar();
    crate::invalidar();
}
/// o menu da página: liga ou desliga neste site
pub fn alternar_site() {
    let url = a().cur().url.clone();
    escolher(&dados::dominio(&url), !ligado_em(&url));
    crate::posicionar();
    crate::invalidar();
}
fn escolher(dom: &str, sim: bool) {
    if a().privado {
        dados::guardar_permissao_sessao(dom, "dark", sim);
    } else {
        dados::guardar_permissao(dom, "dark", sim);
    }
    todas();
}

#[cfg(test)]
mod testes {
    use super::decidir;
    #[test]
    fn site_vale_mais_que_o_ajuste() {
        assert!(decidir(true, None, "auto"));
        assert!(!decidir(true, None, "perguntar"));
        assert!(!decidir(true, None, "nunca"));
        assert!(decidir(true, Some(true), "nunca"));
        assert!(!decidir(true, Some(false), "auto"));
    }
    #[test]
    fn no_claro_nunca() {
        assert!(!decidir(false, Some(true), "auto"));
    }
}
