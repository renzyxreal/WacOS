//! As folhas do Safari: o painel que sai do campo de endereço com uns campos, uns menus e dois botões (Adicionar
//! Favorito, Editar Favorito, Limpar Histórico, o nome de um Grupo de Abas). O desenho fica no ui.rs (painel_sobre).

use comum::app2d::{self, *};
use comum::ctxmenu::Item;
use comum::*;

use crate::extras::Sobre;
use crate::texto::t;
use crate::{a, dados, ui};

#[derive(Clone, Debug)]
pub enum Linha {
    /// (rótulo, texto)
    Campo(String, String),
    /// (rótulo, opções, a escolhida)
    Escolha(String, Vec<String>, usize),
}
#[derive(Clone, Debug)]
pub enum Tipo {
    /// o endereço da página
    Favorito(String),
    /// o favorito como estava (a lista pode mudar com a folha aberta)
    EditarFavorito(dados::Link),
    LimparHistorico,
    /// um grupo novo: vazio, com as abas da janela (elas ficam aqui) ou com estas abas (elas saem daqui)
    NovoGrupo(Abas),
    RenomearGrupo(String),
    NovaPasta,
}
#[derive(Clone, Debug)]
pub enum Abas {
    Nenhuma,
    Todas,
    Estas(Vec<u32>),
}
#[derive(Clone, Debug)]
pub struct Folha {
    pub tipo: Tipo,
    pub titulo: String,
    pub nota: String,
    pub linhas: Vec<Linha>,
    pub ok: String,
}

pub const LINHA_H: f32 = 36.0;
/// o campo que abre sozinho quando a folha termina de aparecer
static FOCAR: Global<bool> = Global::new(false);

fn abrir(tipo: Tipo, titulo: String, nota: String, linhas: Vec<Linha>, ok: String) {
    *FOCAR.get() = linhas.iter().any(|l| matches!(l, Linha::Campo(..)));
    crate::abrir_sobre(Sobre::Folha(Folha { tipo, titulo, nota, linhas, ok }));
}
fn atual() -> Option<&'static mut Folha> {
    match a().sobre.as_mut() {
        Some(Sobre::Folha(f)) => Some(f),
        _ => None,
    }
}

// ------------------------------------------------------------------ as folhas
fn escolha_da_pasta(pasta: &str) -> Linha {
    let mut ops = vec![t("Favorites")];
    ops.extend(dados::pastas_todas(&a().favoritos));
    let k = ops.iter().skip(1).position(|p| p == pasta).map(|k| k + 1).unwrap_or(0);
    Linha::Escolha(t("Folder"), ops, k)
}
pub fn favorito(url: &str, titulo: &str) {
    let titulo = if titulo.is_empty() { dados::dominio(url) } else { titulo.to_string() };
    abrir(
        Tipo::Favorito(url.into()),
        t("Add this page to:"),
        String::new(),
        vec![escolha_da_pasta(""), Linha::Campo(t("Title"), titulo), Linha::Campo(t("Description"), String::new())],
        t("Add"),
    );
}
pub fn editar_favorito(f: &dados::Link) {
    abrir(
        Tipo::EditarFavorito(f.clone()),
        t("Edit Bookmark"),
        String::new(),
        vec![Linha::Campo(t("Title"), f.titulo.clone()), Linha::Campo(t("Address"), f.url.clone()), Linha::Campo(t("Description"), f.descricao.clone()), escolha_da_pasta(&f.pasta)],
        t("Save"),
    );
}
pub fn limpar_historico() {
    let ops = vec![t("the last hour"), t("today"), t("today and yesterday"), t("all history")];
    abrir(Tipo::LimparHistorico, t("Clear History"), t("Clearing history will remove related cookies and other website data."), vec![Linha::Escolha(t("Clear"), ops, 3)], t("Clear History"));
}
pub fn novo_grupo(abas: Abas) {
    abrir(Tipo::NovoGrupo(abas), t("New Tab Group"), String::new(), vec![Linha::Campo(t("Name"), nome_livre(&t("Tab Group"), &dados::grupos().into_iter().map(|g| g.0).collect::<Vec<_>>()))], t("Create"));
}
pub fn renomear_grupo(nome: &str) {
    abrir(Tipo::RenomearGrupo(nome.into()), t("Rename Tab Group"), String::new(), vec![Linha::Campo(t("Name"), nome.into())], t("Save"));
}
pub fn nova_pasta() {
    abrir(Tipo::NovaPasta, t("New Folder"), String::new(), vec![Linha::Campo(t("Name"), nome_livre(&t("New Folder"), &dados::pastas_todas(&a().favoritos)))], t("Create"));
}
/// o nome, ou ele com o primeiro número livre
fn nome_livre(base: &str, ja: &[String]) -> String {
    if !ja.iter().any(|x| x == base) {
        return base.to_string();
    }
    (2..).map(|k| format!("{base} {k}")).find(|n| !ja.contains(n)).unwrap()
}

// ------------------------------------------------------------------ campos e botões
/// a folha acabou de aparecer: o primeiro campo abre (fora da pintura)
pub fn apareceu() {
    if std::mem::take(FOCAR.get()) && !app2d::modo_foto() {
        unsafe {
            use comum::windows::Win32::Foundation::{LPARAM, WPARAM};
            let _ = comum::windows::Win32::UI::WindowsAndMessaging::PostMessageW(a().hwnd, crate::WM_CMD, WPARAM(crate::cmd::FOLHA_FOCO as usize), LPARAM(0));
        }
    }
}
pub fn focar() {
    proximo_campo(None);
}
fn proximo_campo(depois: Option<usize>) {
    let Some(f) = atual() else { return };
    let campos: Vec<usize> = f.linhas.iter().enumerate().filter(|(_, l)| matches!(l, Linha::Campo(..))).map(|(i, _)| i).collect();
    if let Some(i) = campos.iter().copied().find(|i| depois.is_none_or(|d| *i > d)).or(campos.first().copied()) {
        abrir_campo(i);
    }
}
/// a linha i dentro do painel: (o rótulo, o controle)
pub fn ret_linha(painel: RectF, nota: bool, i: usize) -> (RectF, RectF) {
    let y = painel.top + 46.0 + if nota { 40.0 } else { 0.0 } + i as f32 * LINHA_H;
    (rf(painel.left + 16.0, y, painel.left + 112.0, y + 28.0), rf(painel.left + 122.0, y, painel.right - 18.0, y + 28.0))
}
fn abrir_campo(i: usize) {
    let Some(f) = atual() else { return };
    let Some(Linha::Campo(_, v)) = f.linhas.get(i).cloned() else { return };
    let r = ret_linha(ui::ret_sobre(), !f.nota.is_empty(), i).1;
    ui::cor_do_campo_da_folha();
    field_open(rf(r.left + 7.0, r.top + 2.0, r.right - 7.0, r.bottom - 2.0), &v, 13.0, false, move |texto, tecla| {
        if let Some(Linha::Campo(_, v)) = atual().and_then(|f| f.linhas.get_mut(i)) {
            if tecla != 0x1B {
                *v = texto;
            }
        }
        match tecla {
            0x0D => acao(1, rf(0.0, 0.0, 0.0, 0.0)),
            0x1B => crate::fechar_sobre(),
            0x09 => proximo_campo(Some(i)),
            _ => {}
        }
        crate::invalidar();
    });
}
/// os cliques: 0 cancelar, 1 o botão principal, 10+i a linha i
pub fn acao(k: u16, r: RectF) {
    match k {
        0 => crate::fechar_sobre(),
        1 => {
            let Some(f) = atual().cloned() else { return };
            crate::fechar_sobre();
            confirmar(f);
        }
        _ => {
            let i = k as usize - 10;
            let Some(l) = atual().and_then(|f| f.linhas.get(i).cloned()) else { return };
            match l {
                Linha::Campo(..) => abrir_campo(i),
                Linha::Escolha(_, ops, sel) => {
                    let itens: Vec<Item> = ops.iter().enumerate().map(|(k, o)| Item::new(o.clone(), k as i32 + 1).checked(k == sel)).collect();
                    let id = ui::menu_em(r, &itens);
                    if let (true, Some(Linha::Escolha(_, _, s))) = (id > 0, atual().and_then(|f| f.linhas.get_mut(i))) {
                        *s = id as usize - 1;
                    }
                }
            }
        }
    }
    crate::invalidar();
}

fn campo(f: &Folha, i: usize) -> String {
    match f.linhas.get(i) {
        Some(Linha::Campo(_, v)) => v.trim().to_string(),
        _ => String::new(),
    }
}
/// a opção escolhida (a primeira é "Favoritos": sem pasta)
fn pasta(f: &Folha, i: usize) -> String {
    match f.linhas.get(i) {
        Some(Linha::Escolha(_, ops, k)) if *k > 0 => ops[*k].clone(),
        _ => String::new(),
    }
}
fn confirmar(f: Folha) {
    match &f.tipo {
        Tipo::Favorito(url) => {
            crate::reler_listas();
            let titulo = Some(campo(&f, 1)).filter(|s| !s.is_empty()).unwrap_or_else(|| dados::dominio(url));
            a().favoritos.push(dados::Link { titulo, url: url.clone(), pasta: pasta(&f, 0), descricao: campo(&f, 2), ..Default::default() });
            ui::salvar_favs();
        }
        Tipo::EditarFavorito(antes) => {
            crate::reler_listas();
            let (titulo, url) = (campo(&f, 0), campo(&f, 1));
            let Some(x) = a().favoritos.iter_mut().find(|x| x.url == antes.url && x.titulo == antes.titulo && x.pasta == antes.pasta) else { return };
            if !titulo.is_empty() {
                x.titulo = titulo;
            }
            if !url.is_empty() {
                x.url = dados::para_url(&url, &crate::motor());
            }
            x.descricao = campo(&f, 2);
            x.pasta = pasta(&f, 3);
            ui::salvar_favs();
        }
        Tipo::LimparHistorico => {
            let agora = dados::agora();
            let fuso = ui::fuso_local();
            let meia_noite = (agora + fuso).div_euclid(86400) * 86400 - fuso;
            let periodo = if let Some(Linha::Escolha(_, _, k)) = f.linhas.first() { *k } else { return };
            crate::limpar_historico_desde([agora - 3600, meia_noite, meia_noite - 86400, 0][periodo]);
        }
        Tipo::NovoGrupo(abas) => {
            let g = dados::grupos();
            let nomes: Vec<String> = g.iter().map(|g| g.0.clone()).collect();
            let nome = nome_livre(&Some(campo(&f, 0)).filter(|s| !s.is_empty()).unwrap_or_else(|| t("Tab Group")), &nomes);
            crate::criar_grupo(&nome, abas);
        }
        Tipo::RenomearGrupo(antes) => {
            let novo = campo(&f, 0);
            let mut g = dados::grupos();
            if novo.is_empty() || novo == *antes || g.iter().any(|x| x.0 == novo) {
                return;
            }
            if let Some(x) = g.iter_mut().find(|x| x.0 == *antes) {
                x.0 = novo.clone();
            }
            dados::salvar_grupos(&g);
            if a().grupo == *antes {
                a().grupo = novo;
            }
            crate::reconstruir_menu();
        }
        Tipo::NovaPasta => {
            dados::criar_pasta(&Some(campo(&f, 0)).filter(|s| !s.is_empty()).unwrap_or_else(|| t("New Folder")));
            crate::invalidar();
        }
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn nome_com_o_primeiro_numero_livre() {
        let ja = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::nome_livre("Grupo", &ja(&[])), "Grupo");
        assert_eq!(super::nome_livre("Grupo", &ja(&["Grupo", "Grupo 2"])), "Grupo 3");
    }
}
