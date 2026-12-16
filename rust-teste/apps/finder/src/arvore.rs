//! Pastas abertas na lista. "all" continua sendo só a pasta atual. "items" contém
//! as linhas visíveis, em pré-ordem, para que seleção, rolagem e ações usem o mesmo índice.
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use comum::windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use comum::windows::Win32::UI::Shell::SHChangeNotifyDeregister;
use comum::*;

use crate::base::*;
use crate::estado::{s, Drag};
use crate::pasta::{pedir_etiquetas, read_directory, select_only, update_rows, watch_directory};
use crate::{invalidate, kill_timer, set_timer, T_TREE};

#[derive(Default)]
pub struct Tree {
    open: HashSet<String>,
    pub branches: HashMap<String, Branch>,
    pub restoring_tab: bool,
    history_loaded: bool,
    animation: Option<(String, Instant)>,
}

pub struct Branch {
    children: Vec<Entry>,
    pending: Option<Receiver<Option<Vec<Entry>>>>,
    dirty: bool,
    watch: u32,
}

impl Drop for Branch {
    fn drop(&mut self) {
        if self.watch != 0 {
            unsafe { let _ = SHChangeNotifyDeregister(self.watch); }
        }
    }
}

impl Tree {
    pub fn children_mut(&mut self) -> impl Iterator<Item = &mut Entry> {
        self.branches.values_mut().flat_map(|branch| &mut branch.children)
    }
}

pub fn active() -> bool {
    let st = s();
    st.list_tree && st.view == View::List && !st.pick.on && !st.searching && st.tag_view < 0
        && !st.folder.is_empty() && !same_path(&st.folder, &st.recent_folder) && group_by() == GroupBy::None
}

fn history_file() -> std::path::PathBuf {
    crate::opcoes::options_file().with_file_name("pastas-abertas.txt")
}

fn load_history() {
    s().tree.history_loaded = true;
    let root = s().folder.clone();
    for line in app2d::read_lines(&history_file()) {
        let Some((folder, relative)) = line.split_once('\t') else { continue };
        if same_path(folder, &root) {
            s().tree.open.insert(join(&root, relative));
        }
    }
}

// Uma linha por pasta expandida, com a raiz da janela. Fechar uma pasta não
// esquece as setas das subpastas. Preserva as outras raízes do histórico.
fn save() {
    if crate::modo_foto() || s().folder.is_empty() {
        return;
    }
    let file = history_file();
    let root = s().folder.clone();
    let _ = ajustes::com_trava(|| {
        let mut lines = app2d::read_lines(&file);
        lines.retain(|l| l.split_once('\t').is_some_and(|(folder, _)| !same_path(folder, &root)));
        let prefix = join(&root, "");
        let mut current: Vec<_> = s().tree.open.iter().filter_map(|p| p.strip_prefix(&prefix)).collect();
        current.sort_unstable();
        lines.extend(current.into_iter().map(|relative| format!("{root}\t{relative}")));
        if lines.len() > 2000 {
            lines.drain(..lines.len() - 2000);
        }
        app2d::write_lines(&file, &lines)
    });
}

pub fn renamed(old: &str, new: &str) {
    let prefix = format!("{old}\\");
    let changes: Vec<_> = s().tree.open.iter()
        .filter(|p| p.as_str() == old || p.starts_with(&prefix))
        .cloned().collect();
    if !changes.is_empty() {
        for p in changes {
            s().tree.open.remove(&p);
            s().tree.open.insert(format!("{new}{}", &p[old.len()..]));
        }
        save();
    }
}

pub fn refresh() {
    for branch in s().tree.branches.values_mut() {
        branch.dirty = true;
    }
}

fn load(branch: &mut Branch, mut children: Vec<Entry>) {
    // Mantenha as etiquetas até a resposta da thread.
    let tags: HashMap<_, _> = branch.children.iter().filter(|e| e.tags != 0).map(|e| (&e.path, e.tags)).collect();
    for e in &mut children {
        if let Some(t) = tags.get(&e.path) {
            e.tags = *t;
        }
    }
    branch.children = sort_entries(children, GroupBy::None);
}

pub fn resort() {
    let mut branches = std::mem::take(&mut s().tree.branches);
    for branch in branches.values_mut() {
        branch.children = sort_entries(std::mem::take(&mut branch.children), GroupBy::None);
    }
    s().tree.branches = branches;
}

/// Só abre as pastas encontradas percorrendo filhos reais. Nunca lê um caminho
/// arbitrário do histórico nem segue um link recursivamente sem ação do usuário.
pub fn project(roots: Vec<Entry>) -> Vec<Entry> {
    let mut old = std::mem::take(&mut s().tree.branches);
    if !active() {
        s().tree.restoring_tab = false;
        return roots;
    }
    if !s().tree.history_loaded {
        load_history();
    }
    if s().tree.open.is_empty() {
        return roots;
    }
    let mut jobs = Vec::new();
    let mut rows = Vec::with_capacity(roots.len());
    let mut stack = roots;
    stack.reverse();
    let show_hidden = s().show_hidden;
    let select_parent = parent(&s().select_after_reload);
    while let Some(e) = stack.pop() {
        if e.dir && s().tree.open.contains(&e.path) {
            let mut branch = old.remove(&e.path).unwrap_or_else(|| Branch {
                watch: watch_directory(&e.path),
                dirty: true,
                children: Vec::new(),
                pending: None,
            });
            // A foto não tem laço de mensagens. Uma operação local como
            // renomear precisa reencontrar o item pelo novo caminho já nesta passagem.
            if crate::modo_foto() || e.path == select_parent {
                branch.pending = None;
                branch.dirty = false;
                match read_directory(&e.path, show_hidden, &s().emblems) {
                    Ok(children) => {
                        pedir_etiquetas(&children);
                        load(&mut branch, children);
                    }
                    Err(_) => {
                        s().tree.open.remove(&e.path);
                        rows.push(e);
                        continue;
                    }
                }
            } else if branch.dirty && branch.pending.is_none() {
                let (tx, rx) = mpsc::channel();
                branch.pending = Some(rx);
                branch.dirty = false;
                jobs.push((e.path.clone(), tx));
            }
            for child in branch.children.iter().rev() {
                let mut row = child.clone();
                row.depth = e.depth + 1;
                stack.push(row);
            }
            s().tree.branches.insert(e.path.clone(), branch);
        }
        rows.push(e);
    }
    if !jobs.is_empty() {
        let emblems = s().emblems.clone();
        // Um lote por atualização, sem usar o estado global fora da interface.
        // Recolher ou mudar de pasta descarta o receptor e as respostas antigas.
        std::thread::spawn(move || {
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            for (path, tx) in jobs {
                let _ = tx.send(read_directory(&path, show_hidden, &emblems).ok());
            }
            if com {
                unsafe { CoUninitialize() };
            }
        });
        set_timer(T_TREE, 16);
    }
    rows
}

const ANIMATION_MS: f32 = 125.0;

fn rebuild() {
    let roots = s().items.iter().filter(|e| e.depth == 0).cloned().collect();
    update_rows(roots);
}

pub fn tick() {
    if s().rename_idx >= 0 || s().drag != Drag::None || !s().drag_paths.is_empty() {
        return;
    }
    let mut changed = false;
    let mut loaded = Vec::new();
    let mut branches = std::mem::take(&mut s().tree.branches);
    for (path, branch) in &mut branches {
        let Some(rx) = &branch.pending else { continue };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => continue,
            Ok(Some(entries)) => {
                load(branch, entries);
                loaded.push(&branch.children);
            }
            _ => {
                s().tree.open.remove(path);
                flash(&format!("{}{path}", tr("Não foi possível abrir ")));
            }
        }
        branch.pending = None;
        changed = true;
    }
    pedir_etiquetas(loaded.into_iter().flatten());
    s().tree.branches = branches;
    if changed {
        rebuild();
        invalidate();
    }
    if let Some((_, start)) = &s().tree.animation {
        if start.elapsed().as_millis() >= ANIMATION_MS as u128 {
            s().tree.animation = None;
        }
        invalidate();
    }
    if s().tree.branches.values().all(|b| b.pending.is_none()) {
        if std::mem::take(&mut s().tree.restoring_tab) {
            let tab = &s().tabs[s().cur_tab];
            crate::painel::restore_selection(&tab.sel.clone(), tab.scroll);
        }
        if s().tree.animation.is_none() {
            kill_timer(T_TREE);
        }
    }
}

pub fn angle(path: &str) -> f32 {
    let mut t = 1.0;
    if let Some((p, start)) = &s().tree.animation {
        if p == path {
            t = (start.elapsed().as_secs_f32() * 1000.0 / ANIMATION_MS).min(1.0);
            t = t * t * (3.0 - 2.0 * t);
        }
    }
    if !s().tree.open.contains(path) {
        t = 1.0 - t;
    }
    t * std::f32::consts::FRAC_PI_2
}

pub fn hit(i: i32, p: Ponto) -> bool {
    if i < 0 || !active() || !s().items[i as usize].dir {
        return false;
    }
    let icon = icon_doc(i as usize);
    p.x >= icon.left - 16.0 && p.x < icon.left
}

pub fn toggle(i: usize) {
    let path = s().items[i].path.clone();
    if !s().tree.open.remove(&path) {
        s().tree.open.insert(path.clone());
    } else {
        let depth = s().items[i].depth;
        let end = i + 1 + s().items[i + 1..].iter().take_while(|e| e.depth > depth).count();
        if (i + 1..end).contains(&(s().focus as usize)) {
            s().items[i].sel = true;
            s().focus = i as i32;
            s().anchor = i as i32;
        }
    }
    s().tree.animation = Some((path, Instant::now()));
    set_timer(T_TREE, 16);
    rebuild();
    save();
    invalidate();
}

pub fn arrow_key(right: bool) -> bool {
    let i = s().focus as usize;
    if !active() || i >= s().items.len() {
        return false;
    }
    let e = &s().items[i];
    if e.dir && s().tree.open.contains(&e.path) != right {
        toggle(i);
    } else if right {
        if s().items.get(i + 1).is_some_and(|next| next.depth > e.depth) {
            select_only(i as i32 + 1);
        }
    } else if let Some(parent) = s().items[..i].iter().rposition(|row| row.depth < e.depth) {
        select_only(parent as i32);
    }
    invalidate();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{estado, opcoes, pasta, vistas};
    use crate::pasta::apply_filter;
    use comum::windows::Win32::System::Com::IDataObject;
    use comum::windows::Win32::UI::Shell::IContextMenu;
    use std::fs;
    use std::time::Duration;

    fn settle() {
        let start = Instant::now();
        while s().tree.branches.values().any(|b| b.pending.is_some()) {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
            tick();
        }
    }

    #[test]
    fn list_tree_keeps_paths_order_and_selection() {
        let _guard = estado::TEST_UI.lock().unwrap_or_else(|e| e.into_inner());
        assert!(app2d::init());
        let (fonts, ui, icons, body) = crate::create_formats();
        estado::init(fonts, ui, icons, body);
        let options = opcoes::options_file();
        let root = options.parent().unwrap().join("Projetos");
        fs::create_dir(&root).unwrap();
        for dir in ["A", "A\\Sub", "B"] {
            fs::create_dir(root.join(dir)).unwrap();
        }
        for file in ["A\\Sub\\1.txt", "A\\Sub\\2.txt", "B\\1.txt", "novo.txt"] {
            fs::write(root.join(file), file).unwrap();
        }
        let path = |p: &str| root.join(p).to_string_lossy().into_owned();
        let index = |p: &str| s().items.iter().position(|e| e.path == path(p)).unwrap();
        s().foto = Some((900.0, 500.0));
        s().view = View::List;
        s().default_view = View::List;
        s().folder = root.to_string_lossy().into_owned();
        pasta::read_folder();
        apply_filter();
        assert_eq!(s().items.len(), 3);
        select_only(index("B") as i32);
        for large in [false, true] {
            s().list_large = large;
            s().rows_dirty = true;
            let icon = to_view(icon_doc(0));
            let p = pt(icon.left - 8.0, icon.top + 6.0);
            assert!(hit(hit_item(p), p));
            assert!(!hit(0, pt(icon.left + 2.0, p.y)));
        }
        let icon = to_view(icon_doc(0));
        let click = ((icon.top as isize + 6) << 16) | (icon.left as isize - 8);
        unsafe {
            crate::on_lbutton_down(s().hwnd, Default::default(), crate::LPARAM(click));
            crate::on_lbutton_up(s().hwnd, Default::default(), crate::LPARAM(click));
        }
        settle();
        assert_eq!(s().focus as usize, index("B"));
        assert_eq!(s().items[1].depth, 1);
        select_only(1);
        assert!(arrow_key(true));
        settle();
        assert_eq!(index("A\\Sub\\1.txt"), 2);
        assert_eq!(s().items[2].depth, 2);
        assert!(!hit(2, pt(icon_doc(2).left - 8.0, 0.0)));
        assert!(arrow_key(true));
        assert_eq!(s().focus, 2);
        assert!(arrow_key(false));
        assert_eq!(s().focus, 1);
        toggle(index("B"));
        settle();
        s().sort_asc = false;
        opcoes::resort();
        assert_eq!(index("A\\Sub\\2.txt"), index("A\\Sub") + 1);
        assert_eq!(index("B\\1.txt"), index("B") + 1);
        select_only(index("A") as i32);
        s().items[index("A\\Sub\\1.txt")].sel = true;
        assert_eq!(pasta::operation_paths(), [path("A")]);
        let nested = to_view(icon_doc(index("A\\Sub")));
        let point = crate::POINT { x: nested.left as i32 + 3, y: nested.top as i32 + 3 };
        assert_eq!(crate::drop::drop_spot_at(point).path, path("A\\Sub"));
        s().drag_paths = pasta::operation_paths();
        assert!(crate::drop::drop_spot_at(point).path.is_empty());
        s().drag_paths.clear();

        // A seleção mista deve chegar ao shell com os dois caminhos completos.
        let paths = [path("A\\Sub\\1.txt"), path("B\\1.txt")];
        let data = crate::shellmenu::get_ui_object::<IDataObject>(s().hwnd, &paths).unwrap();
        let received = crate::drop::paths_of(&data);
        assert_eq!(received.len(), paths.len());
        assert!(paths.iter().all(|p| received.iter().any(|q| same_path(p, q))));
        assert!(crate::shellmenu::get_ui_object::<IContextMenu>(s().hwnd, &paths).is_ok());
        drop(data);

        vistas::start_rename(index("A\\Sub\\1.txt") as i32);
        s().rename.set_text("novo.txt", false);
        vistas::end_rename(true);
        assert_eq!(pasta::selected_paths(), [path("A\\Sub\\novo.txt")]);
        assert_eq!(fs::read_to_string(path("novo.txt")).unwrap(), "novo.txt");
        vistas::undo();
        assert_eq!(pasta::selected_paths(), [path("A\\Sub\\1.txt")]);
        toggle(index("A"));
        assert_eq!(pasta::selected_paths(), [path("A")]);
        toggle(index("A"));
        settle();
        assert_eq!(s().items.len(), 7);

        s().list_tree = false;
        opcoes::save_options();
        apply_filter();
        assert_eq!(s().items.len(), 3);
        s().list_tree = true;
        opcoes::load_options();
        assert!(!s().list_tree);
        s().list_tree = true;
        s().tree = Tree::default();
        apply_filter();
        settle();
        assert_eq!(s().items.len(), 7);
        select_only(index("A\\Sub\\1.txt") as i32);
        crate::painel::new_tab(&path("B"));
        crate::painel::switch_tab(0);
        settle();
        assert_eq!(pasta::selected_paths(), [path("A\\Sub\\1.txt")]);
        // Uma resposta que chega depois de recolher não reabre a pasta.
        toggle(index("B"));
        toggle(index("B"));
        toggle(index("B"));
        settle();
        assert_eq!(s().items.len(), 6);
        toggle(index("B"));
        settle();
        assert_eq!(s().items.len(), 7);

        fs::remove_file(path("A\\Sub\\2.txt")).unwrap();
        pasta::reload();
        settle();
        assert_eq!(s().items.len(), 6);
        s().group_by = GroupBy::Kind;
        if !crate::leopard_theme() {
            apply_filter();
            assert_eq!(s().items.len(), 3);
        }
        s().group_by = GroupBy::None;
        opcoes::set_view(View::Icons);
        assert_eq!(s().items.len(), 3);
        fs::remove_dir_all(root).unwrap();
        fs::remove_file(&options).unwrap();
        fs::remove_file(history_file()).unwrap();
        let views = options.with_file_name("vistas-pastas.txt");
        if views.exists() {
            fs::remove_file(views).unwrap();
        }
        fs::remove_dir(options.parent().unwrap()).unwrap();
    }
}
