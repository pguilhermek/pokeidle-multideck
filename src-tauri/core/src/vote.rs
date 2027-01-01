//! Lembrete do "Vote & Ganhe": descobre quando o voto de uma conta libera, só olhando a página.
//!
//! O jogo marca o botão quando há voto disponível, mas só confere isso ao conectar e ao abrir a
//! janela do voto. Numa conta ligada o dia todo a marca fica velha, então o app guarda o horário
//! em que o voto libera e avisa por conta própria.
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
/// O jogo diz que "só um voto por dia vale prêmio para cada nick".
const DAY: i64 = 24 * HOUR;
/// Ao entrar, o botão começa sem a marca até o servidor responder.
const SETTLE_SECS: i64 = MINUTE;

/// O que a página mostra sobre o voto.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VoteReading {
    /// Nome do treinador; vale mesmo com a ficha dele recolhida.
    pub nick: String,
    /// O botão do voto está marcado como disponível.
    pub open: bool,
    /// "Próximo voto em 5h 3m", que só existe depois de abrir a janela do voto.
    pub wait: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoteRecord {
    pub trainer: String,
    /// Quando o voto libera, em segundos desde 1970.
    pub opens_at: Option<i64>,
    /// O horário veio do jogo. Sem isso, é o limite de um dia.
    pub exact: bool,
    /// Já avisou desta vez; só volta a avisar depois de um novo período de espera.
    pub announced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VoteNotice {
    Open,
    /// Passou um dia sem o jogo dizer o horário.
    ProbablyOpen,
}

#[derive(Debug, Default)]
pub struct VoteTracker {
    pub record: VoteRecord,
    closed_since: Option<i64>,
    /// O texto da janela não anda sozinho, então só conta quando muda.
    last_wait: String,
    /// O jogo acabou de mostrar o voto liberado: para quando o app o esperava, e se o horário veio do jogo.
    pub opened: Option<(i64, bool)>,
}

/// Lê "1d 3h", "5h 3m", "3m 20s" ou "20s". O jogo corta o resto, e a folga evita avisar cedo.
fn parse_wait(text: &str) -> Option<i64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\b(\d+)([dhms])\b").unwrap());
    let parts: Vec<(i64, i64)> = re
        .captures_iter(text)
        .filter_map(|c| {
            let unit = match &c[2] {
                "d" => DAY,
                "h" => HOUR,
                "m" => MINUTE,
                _ => 1,
            };
            Some((c[1].parse().ok()?, unit))
        })
        .collect();
    let (_, smallest) = parts.last()?;
    Some(parts.iter().map(|(n, unit)| n * unit).sum::<i64>() + smallest)
}

impl VoteTracker {
    pub fn new(record: VoteRecord) -> Self {
        Self { record, ..Default::default() }
    }

    /// Chamar a cada leitura. `reading` é `None` quando a conta não está dentro do jogo.
    /// Com `enabled` falso continua acompanhando, para avisar se a opção for ligada depois.
    pub fn on_reading(&mut self, reading: Option<&VoteReading>, enabled: bool, now: i64) -> Option<VoteNotice> {
        let Some(reading) = reading.filter(|r| !matches!(r.nick.trim(), "" | "—")) else {
            self.closed_since = None;
            return None;
        };
        if self.record.trainer != reading.nick {
            *self = Self::new(VoteRecord { trainer: reading.nick.clone(), ..Default::default() });
        }
        let new_wait = reading.wait != self.last_wait;
        if new_wait {
            self.last_wait.clone_from(&reading.wait);
        }

        if reading.open {
            self.closed_since = None;
            self.opened = self.record.opens_at.take().map(|at| (at, self.record.exact));
            return self.announce(enabled, VoteNotice::Open);
        }

        let since = *self.closed_since.get_or_insert(now);
        if let Some(wait) = parse_wait(&reading.wait).filter(|_| new_wait) {
            self.wait_until(now + wait, true);
        } else if now - since < SETTLE_SECS {
            return None;
        } else if self.record.opens_at.is_none_or(|at| at <= since) {
            // A marca sumiu ou a conta entrou sem ela: o voto deste período já foi usado.
            self.wait_until(since + DAY, false);
        }
        if self.record.opens_at.is_some_and(|at| at <= now) {
            let notice = if self.record.exact { VoteNotice::Open } else { VoteNotice::ProbablyOpen };
            return self.announce(enabled, notice);
        }
        None
    }

    fn wait_until(&mut self, opens_at: i64, exact: bool) {
        self.record.opens_at = Some(opens_at);
        self.record.exact = exact;
        self.record.announced = false;
    }

    fn announce(&mut self, enabled: bool, notice: VoteNotice) -> Option<VoteNotice> {
        if !enabled || self.record.announced {
            return None;
        }
        self.record.announced = true;
        Some(notice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000;
    const OPEN: Option<VoteNotice> = Some(VoteNotice::Open);

    fn read(v: &mut VoteTracker, open: bool, wait: &str, now: i64) -> Option<VoteNotice> {
        v.on_reading(Some(&VoteReading { nick: "ana".into(), open, wait: wait.into() }), true, now)
    }

    /// Lê a cada 10 segundos, como o app, e devolve os avisos com o horário.
    fn run(v: &mut VoteTracker, open: bool, wait: &str, from: i64, to: i64) -> Vec<(i64, VoteNotice)> {
        (from..=to).step_by(10).filter_map(|now| Some((now, read(v, open, wait, now)?))).collect()
    }

    #[test]
    fn le_o_tempo_que_falta_sem_adiantar() {
        assert_eq!(parse_wait("Próximo voto em 5h 3m"), Some(5 * HOUR + 4 * MINUTE));
        assert_eq!(parse_wait("Next vote in 1d 3h"), Some(DAY + 4 * HOUR));
        assert_eq!(parse_wait("Próximo voto en 3m 20s"), Some(201));
        assert_eq!(parse_wait("20s"), Some(21));
        assert_eq!(parse_wait(""), None);
    }

    #[test]
    fn voto_disponivel_avisa_uma_vez_so() {
        let mut v = VoteTracker::default();
        assert_eq!(run(&mut v, true, "", T0, T0 + 2 * DAY), [(T0, VoteNotice::Open)]);
    }

    #[test]
    fn recarregar_ou_reabrir_o_app_nao_repete_o_aviso() {
        let mut v = VoteTracker::default();
        assert_eq!(read(&mut v, true, "", T0), OPEN);
        // Recarregou: a marca some por um instante até o servidor responder.
        assert_eq!(v.on_reading(None, true, T0 + 10), None);
        assert!(run(&mut v, false, "", T0 + 20, T0 + 50).is_empty());
        assert_eq!(read(&mut v, true, "", T0 + 60), None);
        let mut v = VoteTracker::new(v.record);
        assert!(run(&mut v, false, "", T0 + 100, T0 + 130).is_empty());
        assert_eq!(read(&mut v, true, "", T0 + 140), None);
    }

    #[test]
    fn depois_de_votar_avisa_no_horario_do_jogo_sem_a_marca_voltar() {
        let mut v = VoteTracker::default();
        read(&mut v, true, "", T0);
        // A janela fica aberta com o mesmo texto: o horário não pode ser empurrado.
        let notices = run(&mut v, false, "Próximo voto em 20h 0m", T0 + 10, T0 + 2 * DAY);
        assert_eq!(notices, [(T0 + 10 + 20 * HOUR + MINUTE, VoteNotice::Open)]);
        // A marca do jogo aparece mais tarde, na próxima conexão: é o mesmo voto.
        assert_eq!(read(&mut v, true, "", T0 + 2 * DAY + 10), None);
    }

    #[test]
    fn queda_de_conexao_com_a_janela_aberta_nao_empurra_o_horario() {
        let mut v = VoteTracker::default();
        read(&mut v, false, "Próximo voto em 1h 0m", T0);
        v.on_reading(None, true, T0 + 1800);
        read(&mut v, false, "Próximo voto em 1h 0m", T0 + 1810);
        assert_eq!(v.record.opens_at, Some(T0 + HOUR + MINUTE));
    }

    #[test]
    fn horario_guardado_vale_depois_de_reabrir_o_app() {
        let mut v = VoteTracker::default();
        read(&mut v, false, "Próximo voto em 2h 0m", T0);
        let mut v = VoteTracker::new(v.record);
        assert_eq!(run(&mut v, false, "", T0 + HOUR, T0 + 5 * HOUR), [(T0 + 2 * HOUR + MINUTE, VoteNotice::Open)]);
    }

    #[test]
    fn voto_dado_em_outro_lugar_com_o_app_fechado_nao_gera_aviso_falso() {
        let mut v = VoteTracker::default();
        read(&mut v, false, "Próximo voto em 2h 0m", T0);
        // Reabriu depois do horário, e o jogo diz que não há voto disponível.
        let mut v = VoteTracker::new(v.record);
        assert!(run(&mut v, false, "", T0 + 5 * HOUR, T0 + 20 * HOUR).is_empty());
    }

    #[test]
    fn sem_saber_o_horario_avisa_um_dia_depois() {
        let mut v = VoteTracker::default();
        assert_eq!(run(&mut v, false, "", T0, T0 + 4 * DAY), [(T0 + DAY, VoteNotice::ProbablyOpen)]);
    }

    #[test]
    fn cada_novo_periodo_gera_um_novo_aviso() {
        let mut v = VoteTracker::default();
        assert_eq!(read(&mut v, true, "", T0), OPEN);
        assert!(run(&mut v, false, "", T0 + 10, T0 + HOUR).is_empty());
        assert_eq!(read(&mut v, true, "", T0 + 3 * HOUR), OPEN);
    }

    #[test]
    fn opcao_desligada_nao_avisa_e_ligada_depois_avisa() {
        let mut v = VoteTracker::default();
        let open = VoteReading { nick: "ana".into(), open: true, wait: String::new() };
        assert_eq!(v.on_reading(Some(&open), false, T0), None);
        assert_eq!(v.on_reading(Some(&open), true, T0 + 10), OPEN);
    }

    #[test]
    fn outra_conta_no_mesmo_slot_comeca_do_zero() {
        let mut v = VoteTracker::default();
        let open = |nick: &str| VoteReading { nick: nick.into(), open: true, wait: String::new() };
        assert_eq!(v.on_reading(Some(&open("ana")), true, T0), OPEN);
        // Enquanto o jogo carrega, o nome é um traço: não é outra conta.
        assert_eq!(v.on_reading(Some(&open("—")), true, T0 + 5), None);
        assert_eq!(v.on_reading(Some(&open("ana")), true, T0 + 10), None);
        assert_eq!(v.on_reading(Some(&open("bia")), true, T0 + 20), OPEN);
    }
}
