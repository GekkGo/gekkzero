//! Outage-aware Trust FSM with hysteresis, exponential post-spoof backoff,
//! baseline-freezing discipline, and tunnel-exit re-acquisition (fixes C3!).

use gekkzero_core::types::IntegrityState;

use crate::detectors::DetectorEvidence;

#[derive(Clone, Copy, Debug)]
pub struct RecoveryConfig {
    /// Post-tunnel / post-jam clean dwell (ns).
    pub tunnel_dwell_ns: u64,
    /// Initial post-spoof recovery dwell (ns); doubles on flapping up to max.
    pub spoof_base_dwell_ns: u64,
    pub spoof_max_dwell_ns: u64,
    /// GNSS outage timeout before entering `JammedDenied` (ns).
    pub outage_timeout_ns: u64,
    /// Required consecutive suspicious epochs to promote `SuspectSpoof -> ConfirmedSpoof`.
    pub confirm_epochs: u8,
    /// Clean consecutive epochs to leave `DegradedMultipath -> Nominal`.
    pub multipath_clear_epochs: u8,
}

impl Default for RecoveryConfig {
    fn default() -> Self {
        Self {
            tunnel_dwell_ns: 6_000_000_000,      // 6 s
            spoof_base_dwell_ns: 15_000_000_000, // 15 s
            spoof_max_dwell_ns: 120_000_000_000, // 120 s cap
            outage_timeout_ns: 2_000_000_000,    // 2 s
            confirm_epochs: 3,
            multipath_clear_epochs: 6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrustAction {
    pub state: IntegrityState,
    /// Should the ESKF apply GNSS position updates?
    pub accept_gnss_pos: bool,
    /// Should the ESKF apply GNSS velocity/Doppler updates?
    pub accept_gnss_vel: bool,
    /// Should AGC/`C/N0`/TCO baselines adapt? (`true` ONLY in `Nominal`!)
    pub adapt_baselines: bool,
    /// Suppress single-epoch raw `p` NIS gate (tunnel exit re-acquisition — fixes C3!).
    pub suppress_raw_pos_gate: bool,
    /// Re-anchor position cleanly on promotion out of `RecoveryAcquisition`.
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
            last_fault_reasons: 0,
        }
    }

    pub fn notify_initialized(&mut self, mono_ns: u64) {
        self.state = IntegrityState::Nominal;
        self.last_gnss_ns = mono_ns;
    }

    /// Check GNSS timeout on every 100 Hz IMU tick (detects tunnels & broadband jamming).
    pub fn on_tick(&mut self, now_ns: u64) -> TrustAction {
        if self.state != IntegrityState::Uninit
            && self.state != IntegrityState::ConfirmedSpoof
            && self.last_gnss_ns > 0
            && now_ns.saturating_sub(self.last_gnss_ns) > self.cfg.outage_timeout_ns
            && self.state != IntegrityState::JammedDenied
        {
            self.state = IntegrityState::JammedDenied;
            self.clear_streak = 0;
        }
        self.current_action(false)
    }

    /// Advance the Trust FSM on each GNSS fix + fused Layer 0–6 evidence.
    pub fn on_gnss_evidence(&mut self, mono_ns: u64, ev: &DetectorEvidence) -> TrustAction {
        self.last_gnss_ns = mono_ns;
        self.last_fault_reasons = ev.fault_reasons;
        let mut promote_reanchor = false;

        if self.state == IntegrityState::Uninit {
            if ev.hard_veto {
                self.state = IntegrityState::ConfirmedSpoof;
                self.from_spoof_recovery = true;
            } else {
                self.state = IntegrityState::Nominal;
            }
            return self.current_action(false);
        }

        // Hard veto jumps straight to ConfirmedSpoof from any state.
        if ev.hard_veto {
            self.state = IntegrityState::ConfirmedSpoof;
            self.from_spoof_recovery = true;
            self.suspect_streak = self.cfg.confirm_epochs;
            self.clear_streak = 0;
            self.recovery_start_ns = 0;
            return self.current_action(false);
        }

        // Pure jamming routes to JammedDenied (unless already in ConfirmedSpoof).
        if ev.jamming_detected && ev.independent_layers_tripped == 0 {
            if self.state != IntegrityState::ConfirmedSpoof {
                self.state = IntegrityState::JammedDenied;
            }
            self.clear_streak = 0;
            return self.current_action(false);
        }

        match self.state {
            IntegrityState::Uninit => {}
            IntegrityState::Nominal => {
                if ev.independent_layers_tripped >= 1 {
                    self.state = IntegrityState::SuspectSpoof;
                    self.suspect_streak = 1;
                    self.clear_streak = 0;
                } else if ev.multipath_detected {
                    self.state = IntegrityState::DegradedMultipath;
                    self.clear_streak = 0;
                }
            }
            IntegrityState::DegradedMultipath => {
                if ev.independent_layers_tripped >= 1 {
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
                // C3 fix: NEVER jump directly to Nominal or ConfirmedSpoof on a raw post-tunnel fix!
                self.state = IntegrityState::RecoveryAcquisition;
                self.from_spoof_recovery = false;
                self.recovery_start_ns = mono_ns;
                self.clear_streak = 0;
            }
            IntegrityState::SuspectSpoof => {
                if ev.independent_layers_tripped >= 2 {
                    self.suspect_streak = self.suspect_streak.saturating_add(1);
                    if self.suspect_streak >= self.cfg.confirm_epochs {
                        self.state = IntegrityState::ConfirmedSpoof;
                        self.from_spoof_recovery = true;
                        self.spoof_backoff_level = self.spoof_backoff_level.min(3);
                        self.recovery_start_ns = 0;
                    }
                } else if ev.independent_layers_tripped == 1 {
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
                        self.from_spoof_recovery = false;
                        self.recovery_start_ns = mono_ns;
                        self.suspect_streak = 0;
                        self.clear_streak = 0;
                    }
                }
            }
            IntegrityState::ConfirmedSpoof => {
                if ev.independent_layers_tripped == 0 && !ev.jamming_detected {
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
                if ev.independent_layers_tripped >= 1 {
                    if self.from_spoof_recovery {
                        self.spoof_backoff_level = self.spoof_backoff_level.saturating_add(1).min(3);
                        self.state = IntegrityState::ConfirmedSpoof;
                    } else {
                        self.state = IntegrityState::SuspectSpoof;
                        self.suspect_streak = 1;
                    }
                    self.clear_streak = 0;
                    self.recovery_start_ns = 0;
                } else {
                    let required = if self.from_spoof_recovery {
                        (self.cfg.spoof_base_dwell_ns << self.spoof_backoff_level)
                            .min(self.cfg.spoof_max_dwell_ns)
                    } else {
                        self.cfg.tunnel_dwell_ns
                    };
                    if mono_ns.saturating_sub(self.recovery_start_ns) >= required {
                        self.state = IntegrityState::Nominal;
                        self.from_spoof_recovery = false;
                        self.spoof_backoff_level = 0;
                        self.suspect_streak = 0;
                        self.clear_streak = 0;
                        promote_reanchor = true;
                    }
                }
            }
        }

        self.current_action(promote_reanchor)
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
                accept_gnss_pos: true, // caller inflates anisotropic R_k!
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
                suppress_raw_pos_gate: true,
                promote_reanchor: false,
            },
            IntegrityState::SuspectSpoof => TrustAction {
                state: self.state,
                accept_gnss_pos: false,
                accept_gnss_vel: false,
                adapt_baselines: false,
                suppress_raw_pos_gate: false,
                promote_reanchor: false,
            },
            IntegrityState::ConfirmedSpoof => TrustAction {
                state: self.state,
                accept_gnss_pos: false,
                accept_gnss_vel: false,
                adapt_baselines: false,
                suppress_raw_pos_gate: false,
                promote_reanchor: false,
            },
            IntegrityState::RecoveryAcquisition => TrustAction {
                state: self.state,
                accept_gnss_pos: false, // quarantined until burn-in clears!
                accept_gnss_vel: true,  // velocity validates post-tunnel direction safely
                adapt_baselines: false,
                suppress_raw_pos_gate: !self.from_spoof_recovery,
                promote_reanchor,
            },
        }
    }
}
