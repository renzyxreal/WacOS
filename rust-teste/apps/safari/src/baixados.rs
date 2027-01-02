//! A lista de Downloads: o painel que sai do botão da barra (o desenho fica no ui.rs, painel_sobre), o que cada
//! botão faz e a lista guardada (downloads.txt), que Ajustes > Geral diz quando esvaziar.

use comum::windows::Win32::UI::WindowsAndMessaging::SetTimer;
use comum::*;

use crate::{a, dados, Download};

/// "sair" (o padrão: a lista some com a janela), "dia", "concluir" ou "nunca"
fn regra() -> &'static str {
    if a().privado { "sair" } else { a().ajustes.remover_downloads.as_str() }
}
fn guarda() -> bool {
    matches!(regra(), "dia" | "nunca")
}
/// traz os downloads guardados que esta janela ainda não mostra
pub fn carregar() {
    if !guarda() {
        return;
    }
    let corte = if regra() == "dia" { dados::agora() - 86400 } else { 0 };
    for (caminho, estado, total, quando) in dados::downloads() {
        if quando >= corte && !a().downloads.iter().any(|d| d.caminho == caminho) {
            a().downloads.push(Download { op: None, caminho, recebido: total, total, estado, pausado: false, quando });
        }
    }
    a().downloads.sort_by_key(|d| d.quando);
}
/// um download terminou (ou parou)
pub fn terminou(caminho: &str) {
    let Some(i) = a().downloads.iter().position(|d| d.caminho == caminho) else { return };
    if regra() == "concluir" && a().downloads[i].estado == 1 {
        a().downloads.remove(i);
    } else if guarda() {
        let d = &a().downloads[i];
        let mut v = dados::downloads();
        v.retain(|x| x.0 != d.caminho && (regra() != "dia" || x.3 >= dados::agora() - 86400));
        v.push((d.caminho.clone(), d.estado, d.total.max(d.recebido), d.quando));
        dados::salvar_downloads(&v);
    }
}
fn esquecer(quais: impl Fn(&str) -> bool) {
    let mut v = dados::downloads();
    v.retain(|x| !quais(&x.0));
    dados::salvar_downloads(&v);
}
/// tudo o que não está baixando sai da lista
pub fn limpar() {
    a().downloads.retain(|d| d.estado == 0);
    esquecer(|_| true);
}
fn mostrar(caminho: &str) {
    // a pasta com o download selecionado, como no Safari do Mac
    let finder = exe_dir().join(nomes::EXE_FINDER);
    if finder.exists() {
        shell_open(&finder.to_string_lossy(), Some(&format!("--selecionar {}", comum::aspas_caminho(caminho))));
    } else {
        shell_open("explorer.exe", Some(&format!("/select,\"{caminho}\"")));
    }
}
/// 0 abrir, 1 mostrar no Finder, 2 pausar, 3 continuar, 4 cancelar, 5 tirar da lista, 6 limpar a lista
pub fn acao(k: u8, i: usize) {
    if k == 6 {
        limpar();
        return crate::invalidar();
    }
    let Some(d) = a().downloads.get_mut(i) else { return };
    let op = d.op.clone();
    unsafe {
        match (k, op) {
            (0, _) if d.estado == 1 => {
                shell_open(&d.caminho.clone(), None);
            }
            (1, _) => mostrar(&d.caminho.clone()),
            (2, Some(o)) => d.pausado = o.Pause().is_ok(),
            (3, Some(o)) => {
                let _ = o.Resume();
                d.pausado = false;
                SetTimer(a().hwnd, 2, 500, None);
            }
            (4, Some(o)) => {
                let _ = o.Cancel();
            }
            (5, _) => {
                let c = a().downloads.remove(i).caminho;
                esquecer(|x| x == c);
            }
            _ => {}
        }
    }
    crate::invalidar();
}
