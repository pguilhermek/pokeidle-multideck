use crate::parser::SlotTelemetry;
use std::collections::HashMap;
use std::time::Instant;

/// Tempo preso (reconectando, tela branca ou página sem responder) até recarregar.
const STUCK_RELOAD_SECS: u64 = 60;
/// Uma página saudável responde em milésimos de segundo.
const NO_ANSWER_SECS: u64 = 3;
const DISCONNECT_ALERT_SECS: u64 = 20;
const RELOAD_COOLDOWN_SECS: u64 = 180;
/// Tempo para uma conta reaberta voltar a mostrar a hunt.
const HUNT_BACK_SECS: u64 = 120;

#[derive(Debug, Clone)]
pub struct WatchdogSettings {
    pub alert_conflict: bool,
    pub alert_disconnect: bool,
    pub auto_reload_stuck: bool,
    pub idle_alert_minutes: u64,
    pub min_potions: u32,
    pub min_pokeballs: u32,
    pub min_revives: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub level: &'static str, // "warn" | "err"
    pub title: String,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Decision {
    pub alerts: Vec<Alert>,
    pub reload: bool,
}

impl Decision {
    fn alert(&mut self, level: &'static str, title: String, message: String) {
        self.alerts.push(Alert { level, title, message });
    }
}

#[derive(Default)]
pub struct WatchdogSlot {
    last_xp_total: u64,
    last_xp_change: Option<Instant>,
    stuck_since: Option<Instant>,
    last_reload: Option<Instant>,
    last_alerts: HashMap<&'static str, Instant>,
    /// Leitura mais antiga pedida à página que ainda não teve resposta.
    waiting_since: Option<Instant>,
    /// A conta foi reaberta e caçava antes de o app fechar.
    hunt_expected_since: Option<Instant>,
}

impl WatchdogSlot {
    fn can_alert(&mut self, key: &'static str, cooldown_secs: u64, now: Instant) -> bool {
        if let Some(prev) = self.last_alerts.get(key) {
            if now.duration_since(*prev).as_secs() < cooldown_secs {
                return false;
            }
        }
        self.last_alerts.insert(key, now);
        true
    }

    fn try_reload(&mut self, now: Instant) -> bool {
        let ready = self
            .last_reload
            .map(|lr| now.duration_since(lr).as_secs() >= RELOAD_COOLDOWN_SECS)
            .unwrap_or(true);
        if ready {
            self.last_reload = Some(now);
            self.stuck_since = None;
            self.waiting_since = None;
        }
        ready
    }

    /// Chamar ao reabrir uma conta que estava caçando.
    pub fn expect_hunt(&mut self, now: Instant) {
        self.hunt_expected_since = Some(now);
    }

    pub fn is_silent(&self, now: Instant) -> bool {
        self.waiting_since.is_some_and(|since| now.duration_since(since).as_secs() >= NO_ANSWER_SECS)
    }

    /// As contas dividem um processo, então uma travada para as outras e todas voltam juntas.
    /// Chamar nas que foram recarregadas com ela, para não derrubarem o processo novo em seguida.
    pub fn reloaded_with_another(&mut self, now: Instant) {
        self.last_reload = Some(now);
        self.stuck_since = None;
        self.waiting_since = None;
    }

    /// Chamar toda vez que uma leitura é pedida à página.
    pub fn on_poll_sent(&mut self, now: Instant) {
        self.waiting_since.get_or_insert(now);
    }

    /// A página respondeu, mesmo que o app não tenha entendido: ela não está travada.
    pub fn on_answer(&mut self) {
        self.waiting_since = None;
    }

    /// Uma página congelada ou que caiu nunca responde à leitura, então o silêncio
    /// precisa ser verificado aqui, fora do caminho normal da telemetria.
    pub fn check_unresponsive(
        &mut self,
        slot_id: u8,
        name: &str,
        cfg: &WatchdogSettings,
        now: Instant,
    ) -> Decision {
        let mut d = Decision::default();
        let Some(since) = self.waiting_since else {
            return d;
        };
        let elapsed = now.duration_since(since).as_secs();
        if elapsed < STUCK_RELOAD_SECS {
            return d;
        }
        if cfg.auto_reload_stuck && self.try_reload(now) {
            d.reload = true;
            d.alert(
                "warn",
                format!("↻ Auto-Reload seguro ({name})"),
                format!("Slot {slot_id} ({name}) recarregado: a página não respondia há {elapsed}s."),
            );
        } else if cfg.alert_disconnect && self.can_alert("unresponsive", 300, now) {
            d.alert(
                "err",
                format!("🔴 Página travada ({name})"),
                format!("Slot {slot_id} ({name}) não responde há {elapsed}s."),
            );
        }
        d
    }

    /// Chamar toda vez que a página responde.
    pub fn on_telemetry(
        &mut self,
        t: &SlotTelemetry,
        name: &str,
        cfg: &WatchdogSettings,
        now: Instant,
    ) -> Decision {
        let mut d = Decision::default();
        let slot = t.slot_id;
        self.on_answer();

        // 1. Conflito de sessão: só alerta, NUNCA clica em "Jogar aqui".
        if t.is_conflict {
            if cfg.alert_conflict && self.can_alert("conflict", 300, now) {
                d.alert(
                    "err",
                    format!("⚠️ Conta aberta em outro lugar ({name})"),
                    format!("Slot {slot} ({name}) foi pausado pois a conta abriu em outro aparelho/aba."),
                );
            }
            self.stuck_since = None;
        } else if t.is_reconnecting || t.is_blank {
            let since = *self.stuck_since.get_or_insert(now);
            let elapsed = now.duration_since(since).as_secs();

            if elapsed >= DISCONNECT_ALERT_SECS
                && cfg.alert_disconnect
                && self.can_alert("disconnect", 300, now)
            {
                let reason = if t.is_blank { "tela branca/travada" } else { "reconectando..." };
                d.alert(
                    "warn",
                    format!("🟡 Conexão instável ({name})"),
                    format!("Slot {slot} ({name}) está em '{reason}' há {elapsed}s."),
                );
            }
            if elapsed >= STUCK_RELOAD_SECS && cfg.auto_reload_stuck && self.try_reload(now) {
                d.reload = true;
                d.alert(
                    "warn",
                    format!("↻ Auto-Reload seguro ({name})"),
                    format!("Slot {slot} ({name}) recarregado automaticamente após {elapsed}s travado."),
                );
            }
        } else {
            self.stuck_since = None;
        }

        // 2. Produção parada: só conta o tempo em que o quadro de XP está visível.
        if !t.is_login && !t.is_blank && !t.is_conflict {
            if !t.xp_visible {
                self.last_xp_change = None;
            } else if t.xp_total != self.last_xp_total || self.last_xp_change.is_none() {
                self.last_xp_total = t.xp_total;
                self.last_xp_change = Some(now);
            } else if let Some(last) = self.last_xp_change {
                let idle_secs = now.duration_since(last).as_secs();
                if idle_secs >= cfg.idle_alert_minutes * 60 && self.can_alert("idle", 600, now) {
                    let hunt = if t.hunt.is_empty() { "desconhecida" } else { &t.hunt };
                    d.alert(
                        "warn",
                        format!("⏸️ Produção parada ({name})"),
                        format!(
                            "Slot {slot} ({name}) sem ganho de XP há {} min (Hunt: {hunt}).",
                            idle_secs / 60
                        ),
                    );
                }
            }
        }

        // 3. Conta reaberta que não voltou a caçar: só avisa, porque clicar no jogo é proibido.
        if let Some(since) = self.hunt_expected_since {
            if t.xp_visible || t.is_conflict {
                self.hunt_expected_since = None;
            } else if !t.is_blank && !t.is_reconnecting && now.duration_since(since).as_secs() >= HUNT_BACK_SECS {
                self.hunt_expected_since = None;
                let reason = if t.is_login { "pediu login de novo" } else { "não voltou para a hunt" };
                d.alert(
                    "warn",
                    format!("🎯 Hunt não voltou ({name})"),
                    format!("Slot {slot} ({name}) {reason} depois de reabrir. Confira a conta."),
                );
            }
        }

        // 4. Suprimentos baixos
        let supplies = [
            ("low_potions", t.potions, cfg.min_potions, "🧪 Poções baixas", "poções"),
            ("low_balls", t.pokeballs, cfg.min_pokeballs, "🔴 Pokébolas baixas", "pokébolas"),
            ("low_revives", t.revives, cfg.min_revives, "💎 Revives baixos", "revives"),
        ];
        for (key, amount, min, title, unit) in supplies {
            let Some(n) = amount else { continue };
            if min > 0 && n < min && self.can_alert(key, 600, now) {
                d.alert(
                    "warn",
                    format!("{title} ({name})"),
                    format!("Slot {slot} ({name}) está com apenas {n} {unit}."),
                );
            }
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resposta_que_o_app_nao_entende_nao_recarrega_a_conta() {
        let now = Instant::now();
        let at = |secs| now + Duration::from_secs(secs);
        let mut w = WatchdogSlot::default();
        for s in (0..200).step_by(10) {
            assert!(!w.is_silent(at(s)) && !w.check_unresponsive(1, "A", &cfg(), at(s)).reload);
            w.on_poll_sent(at(s));
            w.on_answer();
        }
    }

    #[test]
    fn conta_recarregada_junto_nao_recarrega_de_novo() {
        let now = Instant::now();
        let at = |secs| now + Duration::from_secs(secs);
        let mut w = WatchdogSlot::default();
        assert!(!w.is_silent(at(100)));
        w.on_poll_sent(now);
        assert!(!w.is_silent(at(1)));
        assert!(w.is_silent(at(5)));
        w.reloaded_with_another(at(58));
        w.on_poll_sent(at(60));
        assert!(!w.check_unresponsive(1, "A", &cfg(), at(125)).reload);
    }
    use crate::parser::parse_hud_snapshot;
    use std::time::Duration;

    const HUD: &str = "_kenai\nNv 407\nLarvitar · nível 290\nXP TREINADOR\n9.243.588\n69.873.525/h\n48\nPokebolas\n20\nPoções\n44\nRevives\n";

    fn cfg() -> WatchdogSettings {
        WatchdogSettings {
            alert_conflict: true,
            alert_disconnect: true,
            auto_reload_stuck: true,
            idle_alert_minutes: 5,
            min_potions: 5,
            min_pokeballs: 10,
            min_revives: 5,
        }
    }

    fn feed(w: &mut WatchdogSlot, body: &str, now: Instant) -> Decision {
        w.on_telemetry(&parse_hud_snapshot(1, "Poke Idle", body), "Main", &cfg(), now)
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn pagina_que_nao_responde_e_recarregada() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        w.on_poll_sent(t0);
        w.on_poll_sent(t0 + secs(50)); // novas leituras não podem reiniciar a contagem
        assert!(!w.check_unresponsive(1, "Main", &cfg(), t0 + secs(59)).reload);
        let d = w.check_unresponsive(1, "Main", &cfg(), t0 + secs(60));
        assert!(d.reload);
        assert_eq!(d.alerts.len(), 1);
    }

    #[test]
    fn pagina_que_responde_nao_e_recarregada() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        for i in 0..30 {
            let now = t0 + secs(i * 10);
            assert!(!w.check_unresponsive(1, "Main", &cfg(), now).reload);
            w.on_poll_sent(now);
            assert!(!feed(&mut w, HUD, now).reload);
        }
    }

    #[test]
    fn sem_auto_reload_pagina_travada_so_alerta() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        let c = WatchdogSettings { auto_reload_stuck: false, ..cfg() };
        w.on_poll_sent(t0);
        let d = w.check_unresponsive(1, "Main", &c, t0 + secs(60));
        assert!(!d.reload);
        assert_eq!(d.alerts[0].level, "err");
        assert!(w.check_unresponsive(1, "Main", &c, t0 + secs(70)).alerts.is_empty());
    }

    #[test]
    fn reload_respeita_intervalo_minimo() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        w.on_poll_sent(t0);
        assert!(w.check_unresponsive(1, "Main", &cfg(), t0 + secs(60)).reload);
        w.on_poll_sent(t0 + secs(70));
        assert!(!w.check_unresponsive(1, "Main", &cfg(), t0 + secs(140)).reload);
        assert!(w.check_unresponsive(1, "Main", &cfg(), t0 + secs(240)).reload);
    }

    #[test]
    fn reconectando_por_um_minuto_recarrega() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        let body = format!("{HUD}7:56 reconectando...\n");
        assert!(!feed(&mut w, &body, t0).reload);
        assert!(feed(&mut w, &body, t0 + secs(60)).reload);
    }

    #[test]
    fn conversa_no_chat_nao_alerta_nem_recarrega() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        for i in 0..20 {
            let body = format!(
                "{}09:33 fulano [12]: fui desconectado, fica reconectando...\n",
                HUD.replace("588", &format!("{}", 100 + i))
            );
            let d = feed(&mut w, &body, t0 + secs(i * 10));
            assert!(!d.reload && d.alerts.is_empty());
        }
    }

    #[test]
    fn conflito_alerta_mas_nunca_recarrega() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        let body = format!("{HUD}CONTA ABERTA EM OUTRO LUGAR\nJogar aqui\n");
        assert_eq!(feed(&mut w, &body, t0).alerts[0].level, "err");
        assert!(!feed(&mut w, &body, t0 + secs(400)).reload);
    }

    #[test]
    fn quadro_de_xp_escondido_nao_e_producao_parada() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        let hidden = HUD.replace("XP TREINADOR\n9.243.588\n69.873.525/h\n", "");
        feed(&mut w, HUD, t0);
        assert!(feed(&mut w, &hidden, t0 + secs(600)).alerts.is_empty());
        // Ao reaparecer, a contagem recomeça do zero.
        assert!(feed(&mut w, HUD, t0 + secs(610)).alerts.is_empty());
    }

    #[test]
    fn xp_parado_com_quadro_visivel_alerta() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        feed(&mut w, HUD, t0);
        assert!(feed(&mut w, HUD, t0 + secs(299)).alerts.is_empty());
        let d = feed(&mut w, HUD, t0 + secs(300));
        assert!(d.alerts[0].title.contains("Produção parada"));
    }

    #[test]
    fn conta_reaberta_avisa_se_a_hunt_nao_voltar() {
        let center = "_kenai\nNv 407\nCentro Pokémon\nEquipe\nAutomações\n";
        let t0 = Instant::now();

        let mut w = WatchdogSlot::default();
        w.expect_hunt(t0);
        assert!(feed(&mut w, center, t0 + secs(119)).alerts.is_empty());
        assert!(feed(&mut w, center, t0 + secs(120)).alerts[0].title.contains("Hunt não voltou"));
        assert!(feed(&mut w, center, t0 + secs(900)).alerts.is_empty()); // uma vez só

        let mut w = WatchdogSlot::default();
        w.expect_hunt(t0);
        feed(&mut w, HUD, t0 + secs(10));
        assert!(feed(&mut w, center, t0 + secs(300)).alerts.is_empty());

        // Conta ligada à mão, sem hunt anterior, não gera aviso.
        assert!(feed(&mut WatchdogSlot::default(), center, t0 + secs(300)).alerts.is_empty());
    }

    #[test]
    fn suprimento_baixo_alerta_uma_vez_por_periodo() {
        let (mut w, t0) = (WatchdogSlot::default(), Instant::now());
        let low = HUD.replace("20\nPoções", "2\nPoções");
        assert_eq!(feed(&mut w, &low, t0).alerts.len(), 1);
        assert!(feed(&mut w, &low, t0 + secs(10)).alerts.is_empty());
    }
}
