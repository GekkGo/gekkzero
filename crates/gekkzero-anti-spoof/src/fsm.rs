//! Outage-aware Trust FSM with hysteresis, preserved exponential post-spoof backoff
//! across jams/outages, baseline-freezing discipline, and single-fix tunnel-exit gate
//! suppression (fixes Positioning Audit #5a, #5b, #5d!).

use gekkzero_core::types::IntegrityState;

use crate::detectors::{
    COUNT_INTERVAL_NS, DetectorEvidence, LAYER_0_BIT, LAYER_3_BIT, LAYER_4_BIT, LAYER_5_BIT,
};

/// Layers whose evidence contradicts the clock or the motion of the vehicle. The radio and the
/// ranges (layers 1 and 2) also change with the antenna, the device and its surroundings: on their
/// own they raise suspicion, but never confirm it.
const DECISIVE_LAYERS: u8 = LAYER_0_BIT | LAYER_3_BIT | LAYER_4_BIT | LAYER_5_BIT;

#[derive(Clone, Copy, Debug)]
pub struct RecoveryConfig {
    pub tunnel_dwell_ns: u64,
    pub spoof_base_dwell_ns: u64,
    pub spoof_max_dwell_ns: u64,
    pub outage_timeout_ns: u64,
    pub confirm_epochs: u8,
    pub multipath_clear_epochs: u8,
}

impl Default for RecoveryConfig {
    fn default() -> Self {
        Self {
            tunnel_dwell_ns: 6_000_000_000,
            spoof_base_dwell_ns: 15_000_000_000,
            spoof_max_dwell_ns: 120_000_000_000,
            outage_timeout_ns: 2_000_000_000,
            confirm_epochs: 3,
            multipath_clear_epochs: 6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrustAction {
    pub state: IntegrityState,
    pub accept_gnss_pos: bool,
    pub accept_gnss_vel: bool,
    pub adapt_baselines: bool,
    pub suppress_raw_pos_gate: bool,
    pub promote_reanchor: bool,
}

/// Epochs in a row, counting at most one per [`COUNT_INTERVAL_NS`].
#[derive(Clone, Copy, Debug)]
struct Streak {
    epochs: u8,
    last_ns: u64,
}

impl Streak {
    const NONE: Self = Self {
        epochs: 0,
        last_ns: 0,
    };

    const fn first(mono_ns: u64) -> Self {
        Self {
            epochs: 1,
            last_ns: mono_ns,
        }
    }

    fn grow(&mut self, mono_ns: u64) -> u8 {
        if self.epochs == 0 || mono_ns.saturating_sub(self.last_ns) >= COUNT_INTERVAL_NS {
            self.epochs = self.epochs.saturating_add(1);
            self.last_ns = mono_ns;
        }
        self.epochs
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TrustFsm {
    pub cfg: RecoveryConfig,
    pub state: IntegrityState,
    last_gnss_ns: u64,
    suspect_streak: Streak,
    clear_streak: Streak,
    recovery_start_ns: u64,
    from_spoof_recovery: bool,
    spoof_backoff_level: u8,
    osnma_verified_streak: Streak,
    /// Suppress raw `p` NIS & `TELEPORT_VELOCITY` ONLY on the first fix exiting an outage.
    suppress_next_pos_gate: bool,
    pub last_fault_reasons: u64,
}

impl TrustFsm {
    pub const fn new(cfg: RecoveryConfig) -> Self {
        Self {
            cfg,
            state: IntegrityState::Uninit,
            last_gnss_ns: 0,
            suspect_streak: Streak::NONE,
            clear_streak: Streak::NONE,
            recovery_start_ns: 0,
            from_spoof_recovery: false,
            spoof_backoff_level: 0,
            osnma_verified_streak: Streak::NONE,
            suppress_next_pos_gate: false,
            last_fault_reasons: 0,
        }
    }

    pub fn notify_initialized(&mut self, mono_ns: u64) {
        self.state = IntegrityState::Nominal;
        self.last_gnss_ns = mono_ns;
    }

    /// Dead reckoning was lost and starts afresh from a signal that still has to prove itself.
    pub fn notify_restarted(&mut self, mono_ns: u64) {
        self.state = IntegrityState::RecoveryAcquisition;
        self.recovery_start_ns = mono_ns;
        self.suspect_streak = Streak::NONE;
        self.clear_streak = Streak::NONE;
    }

    pub fn on_tick(&mut self, now_ns: u64) -> TrustAction {
        if self.state != IntegrityState::Uninit
            && self.state != IntegrityState::ConfirmedSpoof
            && self.last_gnss_ns > 0
            && now_ns.saturating_sub(self.last_gnss_ns) > self.cfg.outage_timeout_ns
            && self.state != IntegrityState::JammedDenied
        {
            // Preserve `from_spoof_recovery` and `spoof_backoff_level` across outages (fixes #5a)!
            self.state = IntegrityState::JammedDenied;
            self.clear_streak = Streak::NONE;
            self.suppress_next_pos_gate = !self.from_spoof_recovery;
        }
        self.current_action(false)
    }

    pub fn on_gnss_evidence(&mut self, mono_ns: u64, ev: &DetectorEvidence) -> TrustAction {
        self.last_gnss_ns = mono_ns;
        self.last_fault_reasons = ev.fault_reasons;
        let mut promote_reanchor = false;
        let n_layers = ev.independent_layers_tripped();

        // Consuming the single-fix post-outage gate suppression flag (fixes #5d).
        let suppressed_this_fix = self.suppress_next_pos_gate;
        self.suppress_next_pos_gate = false;

        if self.state == IntegrityState::Uninit {
            if ev.hard_veto {
                self.state = IntegrityState::ConfirmedSpoof;
                self.from_spoof_recovery = true;
            } else if ev.jamming_detected || ev.gnss_outage_no_agc {
                self.state = IntegrityState::JammedDenied;
            } else {
                self.state = IntegrityState::Nominal;
            }
            return self.current_action(false);
        }

        // Hard veto escalates immediately (and bumps backoff if flapping in RecoveryAcquisition!).
        if ev.hard_veto {
            if self.state == IntegrityState::RecoveryAcquisition && self.from_spoof_recovery {
                self.spoof_backoff_level = self.spoof_backoff_level.saturating_add(1).min(3);
            }
            self.state = IntegrityState::ConfirmedSpoof;
            self.from_spoof_recovery = true;
            self.suspect_streak = Streak::NONE;
            self.clear_streak = Streak::NONE;
            self.recovery_start_ns = 0;
            return self.current_action(false);
        }

        if (ev.jamming_detected || ev.gnss_outage_no_agc) && n_layers == 0 {
            if self.state != IntegrityState::ConfirmedSpoof {
                // Keep `from_spoof_recovery` sticky so a 1 s jam can never erase spoof backoff!
                self.state = IntegrityState::JammedDenied;
                self.suppress_next_pos_gate = !self.from_spoof_recovery;
            }
            self.clear_streak = Streak::NONE;
            return self.current_action(false);
        }

        match self.state {
            IntegrityState::Uninit => {}
            IntegrityState::Nominal => {
                if n_layers >= 1 {
                    self.state = IntegrityState::SuspectSpoof;
                    self.suspect_streak = Streak::first(mono_ns);
                    self.clear_streak = Streak::NONE;
                } else if ev.multipath_detected {
                    self.state = IntegrityState::DegradedMultipath;
                    self.clear_streak = Streak::NONE;
                }
            }
            IntegrityState::DegradedMultipath => {
                if n_layers >= 1 {
                    self.state = IntegrityState::SuspectSpoof;
                    self.suspect_streak = Streak::first(mono_ns);
                    self.clear_streak = Streak::NONE;
                } else if !ev.multipath_detected {
                    if self.clear_streak.grow(mono_ns) >= self.cfg.multipath_clear_epochs {
                        self.state = IntegrityState::Nominal;
                        self.clear_streak = Streak::NONE;
                    }
                } else {
                    self.clear_streak = Streak::NONE;
                }
            }
            IntegrityState::JammedDenied => {
                // Preserve `from_spoof_recovery` across jams/outages!
                self.clear_streak = Streak::NONE;
                if n_layers == 0 {
                    self.state = IntegrityState::RecoveryAcquisition;
                    self.recovery_start_ns = mono_ns;
                } else if self.from_spoof_recovery {
                    self.spoof_backoff_level = self.spoof_backoff_level.saturating_add(1).min(3);
                    self.state = IntegrityState::ConfirmedSpoof;
                } else {
                    self.state = IntegrityState::SuspectSpoof;
                    self.suspect_streak = Streak::first(mono_ns);
                }
            }
            IntegrityState::SuspectSpoof => {
                if n_layers >= 1 {
                    self.clear_streak = Streak::NONE;
                    let decisive = n_layers >= 2 || (ev.layers_mask & DECISIVE_LAYERS) != 0;
                    let needed = match n_layers {
                        1 => self.cfg.confirm_epochs.saturating_add(2),
                        _ => self.cfg.confirm_epochs,
                    };
                    if decisive && self.suspect_streak.grow(mono_ns) >= needed {
                        self.state = IntegrityState::ConfirmedSpoof;
                        self.from_spoof_recovery = true;
                        self.recovery_start_ns = 0;
                    }
                } else if self.clear_streak.grow(mono_ns) >= 4 {
                    self.state = IntegrityState::RecoveryAcquisition;
                    self.recovery_start_ns = mono_ns;
                    self.suspect_streak = Streak::NONE;
                    self.clear_streak = Streak::NONE;
                }
            }
            IntegrityState::ConfirmedSpoof => {
                if ev.osnma_verified {
                    self.osnma_verified_streak.grow(mono_ns);
                } else {
                    self.osnma_verified_streak = Streak::NONE;
                }
                let crypto_cleared = self.osnma_verified_streak.epochs >= 3;
                if n_layers == 0
                    && !ev.jamming_detected
                    && !ev.multipath_detected
                    && (!ev.unresolved || crypto_cleared)
                {
                    if self.clear_streak.grow(mono_ns) >= 3 {
                        self.state = IntegrityState::RecoveryAcquisition;
                        self.from_spoof_recovery = true;
                        self.recovery_start_ns = mono_ns;
                        self.clear_streak = Streak::NONE;
                    }
                } else {
                    self.clear_streak = Streak::NONE;
                }
            }
            IntegrityState::RecoveryAcquisition => {
                if n_layers >= 1 {
                    if self.from_spoof_recovery {
                        self.spoof_backoff_level =
                            self.spoof_backoff_level.saturating_add(1).min(3);
                        self.state = IntegrityState::ConfirmedSpoof;
                    } else {
                        self.state = IntegrityState::SuspectSpoof;
                        self.suspect_streak = Streak::first(mono_ns);
                    }
                    self.clear_streak = Streak::NONE;
                    self.recovery_start_ns = 0;
                } else {
                    if ev.osnma_verified {
                        self.osnma_verified_streak.grow(mono_ns);
                    } else {
                        self.osnma_verified_streak = Streak::NONE;
                    }
                    if !ev.multipath_detected {
                        let required = if self.from_spoof_recovery {
                            let base = (self.cfg.spoof_base_dwell_ns << self.spoof_backoff_level)
                                .min(self.cfg.spoof_max_dwell_ns);
                            // Sustained Galileo OSNMA cryptographic pass may shorten dwell down to 6 s.
                            if self.osnma_verified_streak.epochs >= 3 {
                                base.min(self.cfg.tunnel_dwell_ns)
                            } else {
                                base
                            }
                        } else {
                            self.cfg.tunnel_dwell_ns
                        };
                        if mono_ns.saturating_sub(self.recovery_start_ns) >= required {
                            self.state = IntegrityState::Nominal;
                            self.from_spoof_recovery = false;
                            self.spoof_backoff_level = 0;
                            self.osnma_verified_streak = Streak::NONE;
                            self.suspect_streak = Streak::NONE;
                            self.clear_streak = Streak::NONE;
                            promote_reanchor = true;
                        }
                    } else {
                        // Hold promotion until multipath clears.
                        self.recovery_start_ns = mono_ns;
                    }
                }
            }
        }

        let mut act = self.current_action(promote_reanchor);
        act.suppress_raw_pos_gate = act.suppress_raw_pos_gate || suppressed_this_fix;
        act
    }

    pub fn current_action(&self, promote_reanchor: bool) -> TrustAction {
        match self.state {
            IntegrityState::Uninit => TrustAction {
                state: self.state,
                accept_gnss_pos: false,
                accept_gnss_vel: false,
                adapt_baselines: false,
                suppress_raw_pos_gate: false,
                promote_reanchor: false,
            },
            IntegrityState::Nominal => TrustAction {
                state: self.state,
                accept_gnss_pos: true,
                accept_gnss_vel: true,
                adapt_baselines: true,
                suppress_raw_pos_gate: false,
                promote_reanchor,
            },
            IntegrityState::DegradedMultipath => TrustAction {
                state: self.state,
                accept_gnss_pos: true,
                accept_gnss_vel: true,
                adapt_baselines: false,
                suppress_raw_pos_gate: false,
                promote_reanchor: false,
            },
            IntegrityState::JammedDenied => TrustAction {
                state: self.state,
                accept_gnss_pos: false,
                accept_gnss_vel: false,
                adapt_baselines: false,
                suppress_raw_pos_gate: self.suppress_next_pos_gate,
                promote_reanchor: false,
            },
            IntegrityState::SuspectSpoof | IntegrityState::ConfirmedSpoof => TrustAction {
                state: self.state,
                accept_gnss_pos: false,
                accept_gnss_vel: false,
                adapt_baselines: false,
                suppress_raw_pos_gate: false,
                promote_reanchor: false,
            },
            IntegrityState::RecoveryAcquisition => TrustAction {
                state: self.state,
                accept_gnss_pos: false,
                accept_gnss_vel: true,
                adapt_baselines: false,
                suppress_raw_pos_gate: self.suppress_next_pos_gate,
                promote_reanchor,
            },
        }
    }

    /// Consecutive epochs authenticated by Galileo OSNMA (or equivalent cryptographic proof).
    #[inline]
    pub fn osnma_verified_epochs(&self) -> u8 {
        self.osnma_verified_streak.epochs
    }

    /// Suppress `TELEPORT_VELOCITY` ONLY on the very first fix exiting a non-spoof outage.
    #[inline]
    pub fn should_suppress_raw_pos_gate(&self) -> bool {
        self.suppress_next_pos_gate
    }

    /// Suppress raw `pos_nis` against the drifted pre-tunnel `eskf.p` while dwelling in
    /// non-spoof `RecoveryAcquisition` (caller checks incremental `Δp_GNSS vs Δp_INS` instead!).
    #[inline]
    pub fn should_suppress_pos_nis_for_recovery(&self) -> bool {
        self.suppress_next_pos_gate
            || (self.state == IntegrityState::RecoveryAcquisition && !self.from_spoof_recovery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::{LAYER_1_BIT, LAYER_2_BIT};

    const SECOND: u64 = 1_000_000_000;

    fn evidence(layers_mask: u8) -> DetectorEvidence {
        DetectorEvidence {
            layers_mask,
            ..DetectorEvidence::default()
        }
    }

    fn nominal_fsm() -> TrustFsm {
        let mut fsm = TrustFsm::new(RecoveryConfig::default());
        fsm.notify_initialized(SECOND);
        fsm
    }

    /// Seconds until a lasting anomaly is confirmed, and then until a clean signal is trusted.
    fn seconds_to_confirm_and_return(interval_ns: u64) -> (f64, f64) {
        let mut fsm = nominal_fsm();
        let mut t = 2 * SECOND;
        let mut run_until = |state, layers_mask| {
            let start = t;
            loop {
                fsm.on_gnss_evidence(t, &evidence(layers_mask));
                if fsm.state == state {
                    return (t - start) as f64 * 1e-9;
                }
                t += interval_ns;
            }
        };
        (
            run_until(IntegrityState::ConfirmedSpoof, LAYER_4_BIT),
            run_until(IntegrityState::Nominal, 0),
        )
    }

    #[test]
    fn a_fast_receiver_neither_accuses_nor_acquits_sooner() {
        let (confirm, back) = seconds_to_confirm_and_return(SECOND);
        assert_eq!(confirm, 4.0);
        for interval_ns in [SECOND / 5, SECOND / 10] {
            let (fast_confirm, fast_back) = seconds_to_confirm_and_return(interval_ns);
            assert!((fast_confirm - confirm).abs() < 1.0, "{fast_confirm}");
            assert!((fast_back - back).abs() < 1.0, "{fast_back} vs {back}");
        }
    }

    #[test]
    fn radio_and_ranges_confirm_only_together() {
        for (mask, confirms) in [
            (LAYER_1_BIT, false),
            (LAYER_2_BIT, false),
            (LAYER_1_BIT | LAYER_2_BIT, true),
        ] {
            let mut fsm = nominal_fsm();
            for t in 2..60 {
                fsm.on_gnss_evidence(t * SECOND, &evidence(mask));
                assert_ne!(fsm.state, IntegrityState::Nominal);
            }
            assert_eq!(fsm.state == IntegrityState::ConfirmedSpoof, confirms);
        }
    }

    #[test]
    fn suspicion_ends_after_clean_epochs_in_a_row() {
        let mut fsm = nominal_fsm();
        for (k, flagged) in [true, false, false, true, false, false, false]
            .into_iter()
            .enumerate()
        {
            let mask = if flagged { LAYER_4_BIT } else { 0 };
            fsm.on_gnss_evidence((2 + k as u64) * SECOND, &evidence(mask));
            assert_eq!(fsm.state, IntegrityState::SuspectSpoof, "epoch {k}");
        }
        fsm.on_gnss_evidence(9 * SECOND, &evidence(0));
        assert_eq!(fsm.state, IntegrityState::RecoveryAcquisition);
    }

    #[test]
    fn a_flagged_fix_is_no_recovery() {
        let mut fsm = TrustFsm::new(RecoveryConfig::default());
        fsm.notify_initialized(SECOND);
        fsm.on_tick(10 * SECOND);
        assert_eq!(fsm.state, IntegrityState::JammedDenied);
        let action = fsm.on_gnss_evidence(11 * SECOND, &evidence(LAYER_3_BIT));
        assert_eq!(action.state, IntegrityState::SuspectSpoof);
        assert!(!action.accept_gnss_pos && !action.accept_gnss_vel);
        for k in 12..=15 {
            fsm.on_gnss_evidence(k * SECOND, &evidence(LAYER_3_BIT));
        }
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
    }

    #[test]
    fn osnma_proof_clears_unresolved_confirmed_spoof() {
        let mut fsm = nominal_fsm();
        let mut veto = evidence(0);
        veto.hard_veto = true;
        fsm.on_gnss_evidence(2 * SECOND, &veto);
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
        let mut verified = evidence(0);
        verified.unresolved = true;
        verified.osnma_verified = true;
        // Epochs 3 & 4 stay in ConfirmedSpoof; epoch 5 reaches 3 verified epochs and clears.
        fsm.on_gnss_evidence(3 * SECOND, &verified);
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
        fsm.on_gnss_evidence(4 * SECOND, &verified);
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
        fsm.on_gnss_evidence(5 * SECOND, &verified);
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
        fsm.on_gnss_evidence(6 * SECOND, &verified);
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
        fsm.on_gnss_evidence(7 * SECOND, &verified);
        assert_eq!(fsm.state, IntegrityState::RecoveryAcquisition);
        assert!(fsm.osnma_verified_epochs() >= 3);
    }

    #[test]
    fn jam_after_spoof_with_flagged_fix_steps_backoff() {
        let mut fsm = nominal_fsm();
        let mut veto = evidence(0);
        veto.hard_veto = true;
        fsm.on_gnss_evidence(2 * SECOND, &veto);
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
        assert_eq!(fsm.spoof_backoff_level, 0);
        for t in 3..=5 {
            fsm.on_gnss_evidence(t * SECOND, &evidence(0));
        }
        assert_eq!(fsm.state, IntegrityState::RecoveryAcquisition);
        fsm.on_tick(10 * SECOND);
        assert_eq!(fsm.state, IntegrityState::JammedDenied);
        fsm.on_gnss_evidence(11 * SECOND, &evidence(LAYER_3_BIT));
        assert_eq!(fsm.state, IntegrityState::ConfirmedSpoof);
        assert_eq!(fsm.spoof_backoff_level, 1);
    }
}
