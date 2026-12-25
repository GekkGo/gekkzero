//! Outage-aware Trust FSM with hysteresis, preserved exponential post-spoof backoff
//! across jams/outages, baseline-freezing discipline, and single-fix tunnel-exit gate
//! suppression (fixes Positioning Audit #5a, #5b, #5d!).

use gekkzero_core::types::IntegrityState;

use crate::detectors::DetectorEvidence;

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

#[derive(Clone, Copy, Debug)]
pub struct TrustFsm {
    pub cfg: RecoveryConfig,
    pub state: IntegrityState,
    last_gnss_ns: u64,
    suspect_streak: u8,
    clear_streak: u8,
    recovery_start_ns: u64,
    from_spoof_recovery: bool,
    spoof_backoff_level: u8,
    osnma_verified_streak: u8,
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
            suspect_streak: 0,
            clear_streak: 0,
            recovery_start_ns: 0,
            from_spoof_recovery: false,
            spoof_backoff_level: 0,
            osnma_verified_streak: 0,
            suppress_next_pos_gate: false,
            last_fault_reasons: 0,
        }
    }

    pub fn notify_initialized(&mut self, mono_ns: u64) {
        self.state = IntegrityState::Nominal;
        self.last_gnss_ns = mono_ns;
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
            self.clear_streak = 0;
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
            self.suspect_streak = self.cfg.confirm_epochs;
            self.clear_streak = 0;
            self.recovery_start_ns = 0;
            return self.current_action(false);
        }

        if (ev.jamming_detected || ev.gnss_outage_no_agc) && n_layers == 0 {
            if self.state != IntegrityState::ConfirmedSpoof {
                // Keep `from_spoof_recovery` sticky so a 1 s jam can never erase spoof backoff!
                self.state = IntegrityState::JammedDenied;
                self.suppress_next_pos_gate = !self.from_spoof_recovery;
            }
            self.clear_streak = 0;
            return self.current_action(false);
        }

        match self.state {
            IntegrityState::Uninit => {}
            IntegrityState::Nominal => {
                if n_layers >= 1 {
                    self.state = IntegrityState::SuspectSpoof;
                    self.suspect_streak = 1;
                    self.clear_streak = 0;
                } else if ev.multipath_detected {
                    self.state = IntegrityState::DegradedMultipath;
                    self.clear_streak = 0;
                }
            }
            IntegrityState::DegradedMultipath => {
                if n_layers >= 1 {
                    self.state = IntegrityState::SuspectSpoof;
                    self.suspect_streak = 1;
                    self.clear_streak = 0;
                } else if !ev.multipath_detected {
                    self.clear_streak = self.clear_streak.saturating_add(1);
                    if self.clear_streak >= self.cfg.multipath_clear_epochs {
                        self.state = IntegrityState::Nominal;
                        self.clear_streak = 0;
                    }
                } else {
                    self.clear_streak = 0;
                }
            }
            IntegrityState::JammedDenied => {
                // Preserve `from_spoof_recovery` across jams/outages!
                self.state = IntegrityState::RecoveryAcquisition;
                self.recovery_start_ns = mono_ns;
                self.clear_streak = 0;
                self.suppress_next_pos_gate = false;
            }
            IntegrityState::SuspectSpoof => {
                if n_layers >= 2 {
                    self.suspect_streak = self.suspect_streak.saturating_add(1);
                    if self.suspect_streak >= self.cfg.confirm_epochs {
                        self.state = IntegrityState::ConfirmedSpoof;
                        self.from_spoof_recovery = true;
                        self.recovery_start_ns = 0;
                    }
                } else if n_layers == 1 {
                    self.suspect_streak = self.suspect_streak.saturating_add(1);
                    if self.suspect_streak >= self.cfg.confirm_epochs.saturating_add(2) {
                        self.state = IntegrityState::ConfirmedSpoof;
                        self.from_spoof_recovery = true;
                        self.recovery_start_ns = 0;
                    }
                } else {
                    self.clear_streak = self.clear_streak.saturating_add(1);
                    if self.clear_streak >= 4 {
                        self.state = IntegrityState::RecoveryAcquisition;
                        self.recovery_start_ns = mono_ns;
                        self.suspect_streak = 0;
                        self.clear_streak = 0;
                    }
                }
            }
            IntegrityState::ConfirmedSpoof => {
                if n_layers == 0 && !ev.jamming_detected && !ev.multipath_detected {
                    self.clear_streak = self.clear_streak.saturating_add(1);
                    if self.clear_streak >= 3 {
                        self.state = IntegrityState::RecoveryAcquisition;
                        self.from_spoof_recovery = true;
                        self.recovery_start_ns = mono_ns;
                        self.clear_streak = 0;
                    }
                } else {
                    self.clear_streak = 0;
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
                        self.suspect_streak = 1;
                    }
                    self.clear_streak = 0;
                    self.recovery_start_ns = 0;
                } else {
                    if ev.osnma_verified {
                        self.osnma_verified_streak = self.osnma_verified_streak.saturating_add(1);
                    } else {
                        self.osnma_verified_streak = 0;
                    }
                    if !ev.multipath_detected {
                        let required = if self.from_spoof_recovery {
                            let base = (self.cfg.spoof_base_dwell_ns << self.spoof_backoff_level)
                                .min(self.cfg.spoof_max_dwell_ns);
                            // Sustained Galileo OSNMA cryptographic pass may shorten dwell down to 6 s.
                            if self.osnma_verified_streak >= 3 {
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
                            self.osnma_verified_streak = 0;
                            self.suspect_streak = 0;
                            self.clear_streak = 0;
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
