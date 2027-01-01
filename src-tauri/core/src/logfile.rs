//! O arquivo do registro do HxH: só cresce pelo fim, tem limite e sai em uma planilha só.
use std::fs;
use std::io::{BufRead, BufReader, Result, Write};
use std::path::{Path, PathBuf};

/// Com 4 contas caçando o dia inteiro, cada arquivo do registro guarda perto de duas semanas.
const LOG_LIMIT: u64 = 8 * 1024 * 1024;
/// Faz o Excel mostrar os acentos.
const BOM: &str = "\u{feff}";

pub struct LogFiles {
    current: PathBuf,
    /// O que encheu antes do atual. O mais velho que ele some.
    previous: PathBuf,
}

impl LogFiles {
    pub fn new(dir: &Path) -> Self {
        LogFiles { current: dir.join("registro-hxh.csv"), previous: dir.join("registro-hxh-anterior.csv") }
    }

    /// Acrescenta uma linha, sem reler nem regravar o que já está no arquivo.
    pub fn append(&self, header: &str, row: &str) -> Result<()> {
        let first_line = fs::File::open(&self.current).ok().and_then(|f| BufReader::new(f).lines().next()?.ok());
        let full = fs::metadata(&self.current).is_ok_and(|m| m.len() >= LOG_LIMIT);
        let fits = !full && first_line.as_ref().is_some_and(|l| l.trim_start_matches(BOM) == header);
        if first_line.is_some() && !fits {
            fs::rename(&self.current, &self.previous)?;
        }
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&self.current)?;
        let line = if fits { format!("{row}\n") } else { format!("{BOM}{header}\n{row}\n") };
        file.write_all(line.as_bytes())
    }

    /// Junta os dois arquivos em um. Devolve quantas linhas ele tem; sem nenhuma, não cria nada.
    pub fn export(&self, to: &Path) -> Result<usize> {
        let (mut whole, mut header, mut rows) = (String::new(), String::new(), 0);
        for file in [&self.previous, &self.current] {
            let Ok(raw) = fs::read_to_string(file) else { continue };
            let Some((first, rest)) = raw.split_once('\n') else { continue };
            if first != header {
                whole.push_str(if header.is_empty() { first } else { first.trim_start_matches(BOM) });
                whole.push('\n');
                header = first.to_string();
            }
            whole.push_str(rest);
            rows += rest.lines().count();
        }
        if rows > 0 {
            fs::write(to, whole)?;
        }
        Ok(rows)
    }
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
        let (log, to) = (LogFiles::new(&dir), dir.join("saida.csv"));
        assert_eq!(log.export(&to).unwrap(), 0);
        assert!(!to.exists());
        log.append("a;b", "1;2").unwrap();
        log.append("a;b", "3;4").unwrap();
        // Arquivo cheio: começa outro, e a planilha continua com um cabeçalho só.
        let cheio = "9".repeat(LOG_LIMIT as usize);
        log.append("a;b", &cheio).unwrap();
        log.append("a;b", "5;6").unwrap();
        assert!(fs::metadata(&log.current).unwrap().len() < 100);
        assert_eq!(log.export(&to).unwrap(), 4);
        assert_eq!(fs::read_to_string(&to).unwrap(), format!("{BOM}a;b\n1;2\n3;4\n{cheio}\n5;6\n"));
        // Outra versão com outras colunas traz o próprio cabeçalho.
        log.append("a;b;c", "7;8;9").unwrap();
        log.export(&to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), format!("{BOM}a;b\n5;6\na;b;c\n7;8;9\n"));
        fs::remove_dir_all(dir).unwrap();
    }
}
