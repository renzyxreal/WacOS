//! Os botões da direita da barra de ferramentas: quais aparecem e em que ordem (Visualizar > Personalizar Barra de
//! Ferramentas…, ou o botão direito num botão). O desenho fica no ui.rs.

use crate::{a, cmd, dados, Acao};

pub struct Botao {
    pub chave: &'static str,
    pub nome: &'static str,
    /// vazio: o ui.rs desenha o símbolo (compartilhar, nova aba, visão das abas)
    pub glifo: &'static str,
    pub acao: Acao,
    /// só com uma página aberta
    pub da_pagina: bool,
}
const fn b(chave: &'static str, nome: &'static str, glifo: &'static str, acao: Acao, da_pagina: bool) -> Botao {
    Botao { chave, nome, glifo, acao, da_pagina }
}
pub const BOTOES: [Botao; 12] = [
    b("ajustes", "Settings", "\u{E713}", Acao::Ajustes, false),
    b("compartilhar", "Share", "", Acao::Compartilhar, true),
    b("nova", "New Tab", "", Acao::NovaAba, false),
    b("abas", "Show Tab Overview", "", Acao::VisaoAbas, false),
    b("inicio", "Start Page", "\u{E80F}", Acao::Comando(cmd::PAGINA_INICIAL), false),
    b("favoritos", "Bookmarks", "\u{E8A4}", Acao::Comando(cmd::VER_FAVORITOS), false),
    b("historico", "History", "\u{E81C}", Acao::Comando(cmd::HISTORICO), false),
    b("add_favorito", "Add Bookmark", "\u{E734}", Acao::Comando(cmd::ADD_FAVORITO), true),
    b("add_leitura", "Add to Reading List", "\u{E7BC}", Acao::Comando(cmd::ADD_LEITURA), true),
    b("leitor", "Reader", "\u{E8A3}", Acao::Comando(cmd::LEITOR), true),
    b("imprimir", "Print", "\u{E749}", Acao::Comando(cmd::IMPRIMIR), true),
    b("privada", "New Private Window", "\u{ED1A}", Acao::Comando(cmd::JANELA_PRIVADA), false),
];
pub const PADRAO: &str = "ajustes,compartilhar,nova,abas";

/// os botões à vista, na ordem (o de Ajustes tem o interruptor dele, que já existia)
pub fn itens(texto: &str) -> Vec<&'static Botao> {
    let mut v: Vec<&'static Botao> = Vec::new();
    for c in texto.split(',') {
        if let Some(x) = BOTOES.iter().find(|x| x.chave == c.trim()) {
            if !v.iter().any(|y| y.chave == x.chave) {
                v.push(x);
            }
        }
    }
    v
}
fn guardar(v: &[&Botao]) {
    a().ajustes.barra_itens = v.iter().map(|x| x.chave).collect::<Vec<_>>().join(",");
    dados::salvar_ajustes(&a().ajustes);
    crate::invalidar();
}
pub fn visivel(x: &Botao) -> bool {
    if x.chave == "ajustes" { a().ajustes.botao_ajustes } else { itens(&a().ajustes.barra_itens).iter().any(|y| y.chave == x.chave) }
}
pub fn alternar(chave: &str) {
    if chave == "ajustes" {
        return crate::comando(cmd::BOTAO_AJUSTES);
    }
    let mut v = itens(&a().ajustes.barra_itens);
    match v.iter().position(|x| x.chave == chave) {
        Some(i) => {
            v.remove(i);
        }
        None => v.extend(BOTOES.iter().find(|x| x.chave == chave)),
    }
    guardar(&v);
}
pub fn mover(chave: &str, direita: bool) {
    let mut v = itens(&a().ajustes.barra_itens);
    if let Some(i) = v.iter().position(|x| x.chave == chave) {
        let j = if direita { (i + 1).min(v.len() - 1) } else { i.saturating_sub(1) };
        v.swap(i, j);
        guardar(&v);
    }
}
pub fn restaurar() {
    guardar(&itens(PADRAO));
    if !a().ajustes.botao_ajustes {
        crate::comando(cmd::BOTAO_AJUSTES);
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn ignora_o_que_nao_conhece_e_os_repetidos() {
        let nomes = |s: &str| super::itens(s).iter().map(|x| x.chave).collect::<Vec<_>>();
        assert_eq!(nomes("nova,xyz,nova, abas"), ["nova", "abas"]);
        assert!(nomes("").is_empty());
        assert_eq!(nomes(super::PADRAO), ["ajustes", "compartilhar", "nova", "abas"]);
    }
}
