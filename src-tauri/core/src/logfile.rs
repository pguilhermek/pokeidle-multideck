//! Os arquivos do registro: só crescem pelo fim, têm limite e saem em uma planilha só.
use std::fs;
use std::io::{BufRead, BufReader, Result, Write};
use std::path::{Path, PathBuf};

/// Faz o Excel mostrar os acentos.
const BOM: &str = "\u{feff}";

pub struct LogFiles {
    current: PathBuf,
    /// O que encheu antes do atual. O mais velho que ele some.
    previous: PathBuf,
    limit: u64,
}

impl LogFiles {
    /// `limit`: tamanho em que o arquivo atual vira o anterior.
    pub fn new(dir: &Path, name: &str, limit: u64) -> Self {
        LogFiles { current: dir.join(format!("{name}.csv")), previous: dir.join(format!("{name}-anterior.csv")), limit }
    }

    /// Acrescenta uma linha, sem reler nem regravar o que já está no arquivo.
    pub fn append(&self, header: &str, row: &str) -> Result<()> {
        let first_line = fs::File::open(&self.current).ok().and_then(|f| BufReader::new(f).lines().next()?.ok());
        let full = fs::metadata(&self.current).is_ok_and(|m| m.len() >= self.limit);
        let fits = !full && first_line.as_ref().is_some_and(|l| l.trim_start_matches(BOM) == header);
        if first_line.is_some() && !fits {
            fs::rename(&self.current, &self.previous)?;
        }
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&self.current)?;
        let line = if fits { format!("{row}\n") } else { format!("{BOM}{header}\n{row}\n") };
        file.write_all(line.as_bytes())
    }

    /// O conteúdo dos dois arquivos, sem repetir o cabeçalho, e quantas linhas ele tem.
    fn read(&self) -> (String, usize) {
        let (mut whole, mut header, mut rows) = (String::new(), String::new(), 0);
        for file in [&self.previous, &self.current] {
            let Ok(raw) = fs::read_to_string(file) else { continue };
            let Some((first, rest)) = raw.split_once('\n') else { continue };
            if first != header {
                whole.push_str(first.trim_start_matches(BOM));
                whole.push('\n');
                header = first.to_string();
            }
            whole.push_str(rest);
            rows += rest.lines().count();
        }
        (whole, rows)
    }
}

/// Põe todos os registros em um arquivo só, um embaixo do outro. Devolve quantas linhas ele tem; sem nenhuma,
/// não cria nada.
pub fn export(logs: &[LogFiles], to: &Path) -> Result<usize> {
    let (parts, rows): (Vec<String>, Vec<usize>) = logs.iter().map(LogFiles::read).filter(|(_, rows)| *rows > 0).unzip();
    if !parts.is_empty() {
        fs::write(to, format!("{BOM}{}", parts.join("\n")))?;
    }
    Ok(rows.iter().sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("multideck-{nome}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cresce_pelo_fim_e_sai_em_uma_planilha() {
        let dir = pasta("registro");
        let to = dir.join("saida.csv");
        let logs = ["a", "b"].map(|name| LogFiles::new(&dir, name, 100));
        assert_eq!(export(&logs, &to).unwrap(), 0);
        assert!(!to.exists());
        let log = &logs[0];
        log.append("a;b", "1;2").unwrap();
        log.append("a;b", "3;4").unwrap();
        // Arquivo cheio: começa outro, e a planilha continua com um cabeçalho só.
        let cheio = "9".repeat(100);
        log.append("a;b", &cheio).unwrap();
        log.append("a;b", "5;6").unwrap();
        assert!(fs::metadata(&log.current).unwrap().len() < 100);
        assert_eq!(export(&logs, &to).unwrap(), 4);
        assert_eq!(fs::read_to_string(&to).unwrap(), format!("{BOM}a;b\n1;2\n3;4\n{cheio}\n5;6\n"));
        // Outra versão com outras colunas traz o próprio cabeçalho, e o outro registro vem embaixo.
        log.append("a;b;c", "7;8;9").unwrap();
        logs[1].append("x", "0").unwrap();
        assert_eq!(export(&logs, &to).unwrap(), 3);
        assert_eq!(fs::read_to_string(&to).unwrap(), format!("{BOM}a;b\n5;6\na;b;c\n7;8;9\n\nx\n0\n"));
        fs::remove_dir_all(dir).unwrap();
    }
}
