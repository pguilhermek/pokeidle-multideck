//! Quedas do Pokemon e do time, que custam revives e XP.
//!
//! O jogo escreve cada queda no registro da hunt, mesmo no Modo Economia, mas só mantém as 6 últimas
//! linhas. A página guarda as que passam entre uma leitura e outra (veja `PAGE_TEXT_SCRIPT`).
use crate::watchdog::Alert;
use serde::Deserialize;
use std::time::{Duration, Instant};

/// Em um ciclo de revive o Pokemon cai várias vezes por minuto: depois do primeiro aviso, vem um resumo.
const SUMMARY_EVERY: Duration = Duration::from_secs(300);

// As frases do jogo em português, inglês e espanhol.
const FAINTED: [&str; 3] = ["seu pokemon desmaiou", "your pokemon fainted", "tu pokemon se debilitó"];
const TEAM_DOWN: [&str; 3] = ["time nocauteado", "team knocked out", "equipo debilitado"];
const REVIVED: [&str; 3] = ["revive usado", "revive used", "revivir usado"];

/// Uma linha do registro da hunt e quando ela apareceu, em milésimos de segundo.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct LogLine {
    pub at: i64,
    pub text: String,
}

/// Quedas do Pokemon, quedas do time todo e revives, nesta ordem.
pub(crate) fn count_lines(lines: &[LogLine]) -> [u32; 3] {
    [FAINTED, TEAM_DOWN, REVIVED].map(|phrases| lines.iter().filter(|l| phrases.iter().any(|p| l.text.starts_with(p))).count() as u32)
}

#[derive(Default)]
pub struct FaintTracker {
    faints: u32,
    team_downs: u32,
    revives: u32,
    last_alert: Option<Instant>,
    team_alerted: bool,
}

fn count(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl FaintTracker {
    /// Chamar em toda leitura, também sem linhas novas, para o resumo sair na hora.
    pub fn on_lines(&mut self, lines: &[LogLine], slot: u8, name: &str, now: Instant) -> Option<Alert> {
        let [faints, team_downs, revives] = count_lines(lines);
        self.faints += faints;
        self.team_downs += team_downs;
        self.revives += revives;
        let waiting = self.last_alert.is_some_and(|at| now.duration_since(at) < SUMMARY_EVERY);
        if self.faints == 0 && self.team_downs == 0 {
            if !waiting {
                // Revive sem queda por perto: a pessoa usou por conta própria.
                self.revives = 0;
            }
            return None;
        }
        // O time inteiro cair é mais grave que o aviso anterior, então não espera o resumo.
        if waiting && (self.team_downs == 0 || self.team_alerted) {
            return None;
        }

        let title = if self.team_downs > 0 {
            format!("💀 O time todo caiu ({name})")
        } else if self.faints >= 3 && self.revives > 0 {
            format!("🔁 Ciclo de revive ({name})")
        } else {
            format!("☠️ Pokemon caiu ({name})")
        };
        let mut facts = Vec::new();
        if self.faints > 0 {
            facts.push(count(self.faints, "queda", "quedas"));
        }
        if self.team_downs > 0 {
            facts.push(format!("{} ao Centro Pokemon", count(self.team_downs, "volta", "voltas")));
        }
        // O revive pode vir logo depois desta leitura, então a falta dele não é dita.
        if self.revives > 0 {
            facts.push(format!("{}, que custam ouro", count(self.revives, "revive usado", "revives usados")));
        }
        let since = if waiting || self.last_alert.is_none_or(|at| now.duration_since(at) > SUMMARY_EVERY * 2) { "" } else { " nos últimos minutos" };
        let message = format!("Slot {slot} ({name}): {}{since}.", facts.join(", "));
        *self = Self { last_alert: Some(now), team_alerted: self.team_downs > 0, ..Default::default() };
        Some(Alert { level: "err", title, message })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(t: &mut FaintTracker, lines: &[&str], now: Instant) -> Option<Alert> {
        t.on_lines(&lines.iter().map(|l| LogLine { at: 0, text: l.to_string() }).collect::<Vec<_>>(), 1, "Main", now)
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    const CAIU: &str = "seu pokemon desmaiou";
    const TIME: &str = "time nocauteado — de volta ao Centro Pokemon";

    #[test]
    fn avisa_na_hora_e_depois_resume_o_ciclo() {
        let (mut t, t0) = (FaintTracker::default(), Instant::now());
        assert_eq!(feed(&mut t, &["poção usada", "Larvitar Nv 290 derrotado"], t0), None);
        let a = feed(&mut t, &[CAIU, "revive usado"], t0).unwrap();
        assert!(a.title.contains("Pokemon caiu") && a.message.contains("1 queda, 1 revive usado, que custam ouro"), "{a:?}");
        for s in (10..300).step_by(10) {
            assert_eq!(feed(&mut t, &[CAIU, "revive usado"], t0 + secs(s)), None);
        }
        // O resumo sai mesmo que nada tenha caído nesta leitura, e conta todas as quedas.
        let a = feed(&mut t, &[], t0 + secs(300)).unwrap();
        assert!(a.title.contains("Ciclo de revive") && a.message.contains("29 quedas, 29 revives usados"), "{a:?}");
        assert_eq!(feed(&mut t, &[], t0 + secs(900)), None);
    }

    #[test]
    fn time_todo_nao_espera_o_resumo() {
        let (mut t, t0) = (FaintTracker::default(), Instant::now());
        assert!(feed(&mut t, &[CAIU], t0).is_some());
        let a = feed(&mut t, &[CAIU, TIME], t0 + secs(10)).unwrap();
        assert!(a.title.contains("O time todo caiu") && a.message.contains("1 volta ao Centro"), "{a:?}");
        assert_eq!(feed(&mut t, &[CAIU, TIME], t0 + secs(20)), None);
        assert!(feed(&mut t, &[], t0 + secs(310)).unwrap().title.contains("O time todo caiu"));
    }

    #[test]
    fn voltar_ao_centro_ou_usar_revive_sozinho_nao_e_queda() {
        let (mut t, t0) = (FaintTracker::default(), Instant::now());
        assert_eq!(feed(&mut t, &["de volta ao Centro Pokemon", "revive usado"], t0), None);
        assert!(feed(&mut t, &[CAIU], t0 + secs(10)).unwrap().message.ends_with(": 1 queda."));
    }
}
