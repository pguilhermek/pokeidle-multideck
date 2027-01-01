//! Contas puras usadas pelo medidor de RAM e pela pasta de dados, sem tocar no sistema.
use std::collections::HashMap;
use std::path::PathBuf;

/// `root` e todos os seus descendentes, a partir do mapa processo -> pai.
pub fn tree_of(parents: &HashMap<u32, u32>, root: u32) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&pid, &parent) in parents {
        // No Windows, o processo ocioso é pai de si mesmo.
        if pid != parent && pid != root {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut tree = vec![root];
    let mut next = 0;
    while next < tree.len() {
        // `remove` garante que um ciclo (pid reutilizado) não prenda o laço.
        tree.extend(children.remove(&tree[next]).unwrap_or_default());
        next += 1;
    }
    tree
}

/// Pai do processo em `/proc/<pid>/stat`. O nome vem entre parênteses e pode conter
/// espaços e outros parênteses, por isso a leitura começa depois do último `)`.
pub fn ppid_from_stat(stat: &str) -> Option<u32> {
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

/// Segundos de processador que o processo já gastou, em `/proc/<pid>/stat`. O Linux conta em centésimos.
pub fn cpu_secs_from_stat(stat: &str) -> Option<f64> {
    let mut times = stat.rsplit_once(')')?.1.split_whitespace().skip(11).map(str::parse::<f64>);
    Some((times.next()?.ok()? + times.next()?.ok()?) / 100.0)
}

/// Valor em kB de uma linha `Nome:   123 kB`, como em `/proc/meminfo`.
pub fn kb_field(text: &str, name: &str) -> Option<u64> {
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Pasta permanente no Linux. A especificação XDG manda ignorar caminhos relativos.
pub fn linux_data_root(xdg_data_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg_data_home
        .filter(|p| p.is_absolute())
        .or_else(|| home.filter(|p| p.is_absolute()).map(|h| h.join(".local/share")))
        .map(|base| base.join("pokeidle-multideck"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soma_so_os_descendentes_do_app() {
        let parents = HashMap::from([(10, 1), (11, 10), (12, 11), (20, 1), (21, 20)]);
        let mut tree = tree_of(&parents, 10);
        tree.sort();
        assert_eq!(tree, [10, 11, 12]);
    }

    #[test]
    fn ciclo_de_processos_nao_trava() {
        let parents = HashMap::from([(0, 0), (10, 12), (11, 10), (12, 11)]);
        let mut tree = tree_of(&parents, 10);
        tree.sort();
        assert_eq!(tree, [10, 11, 12]);
    }

    #[test]
    fn nome_de_processo_com_parenteses_e_espacos() {
        assert_eq!(ppid_from_stat("77 (a) S 9 (b c)) S 42 77 77 0"), Some(42));
        assert_eq!(ppid_from_stat("lixo"), None);
    }

    #[test]
    fn tempo_de_processador() {
        assert_eq!(cpu_secs_from_stat("77 (a) b) S 42 77 77 0 -1 4 1 2 3 4 250 50 9 9"), Some(3.0));
        assert_eq!(cpu_secs_from_stat("77 (a) S 42"), None);
    }

    #[test]
    fn campo_de_memoria_exige_nome_exato() {
        let rollup = "Rss: 900 kB\nPss_Dirty: 5 kB\nPss:     120 kB\n";
        assert_eq!(kb_field(rollup, "Pss"), Some(120));
        assert_eq!(kb_field(rollup, "Swap"), None);
    }

    // No Windows, "/d" não é um caminho absoluto, e esta função só é usada no Linux.
    #[cfg(unix)]
    #[test]
    fn pasta_de_dados_no_linux() {
        let root = |x: Option<&str>, h: Option<&str>| linux_data_root(x.map(Into::into), h.map(Into::into));
        assert_eq!(root(Some("/d"), Some("/h")), Some("/d/pokeidle-multideck".into()));
        assert_eq!(root(None, Some("/h")), Some("/h/.local/share/pokeidle-multideck".into()));
        assert_eq!(root(Some("rel"), Some("/h")), Some("/h/.local/share/pokeidle-multideck".into()));
        assert_eq!(root(Some(""), None), None);
    }
}
