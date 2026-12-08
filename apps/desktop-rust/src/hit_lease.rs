use std::time::{Duration, Instant};

use crate::ipc::HitRect;

/// Default leave debounce before restoring click-through after cursor exits an interactive rect.
pub const DEFAULT_LEAVE_DEBOUNCE: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitLeaseDecision {
    pub click_through: bool,
    pub hovered_rect_id: Option<String>,
    pub modifier_unlock_held: bool,
    pub click_through_locked: bool,
    pub click_through_changed: bool,
    pub hover_changed: bool,
}

/// Manages hitbox click-through leasing in logical monitor coordinates.
#[derive(Debug, Clone)]
pub struct HitLeaseMachine {
    rects: Vec<HitRect>,
    leave_debounce: Duration,
    last_hit_at: Option<Instant>,
    hovered_rect_id: Option<String>,
    modifier_unlock_held: bool,
    click_through_lock: bool,
    input_focus_active: bool,
    click_through: bool,
}

impl Default for HitLeaseMachine {
    fn default() -> Self {
        Self::new(DEFAULT_LEAVE_DEBOUNCE)
    }
}

impl HitLeaseMachine {
    pub fn new(leave_debounce: Duration) -> Self {
        Self {
            rects: Vec::new(),
            leave_debounce,
            last_hit_at: None,
            hovered_rect_id: None,
            modifier_unlock_held: false,
            click_through_lock: false,
            input_focus_active: false,
            click_through: true,
        }
    }

    pub fn set_rects(&mut self, rects: Vec<HitRect>) {
        self.rects = rects;
    }

    #[allow(dead_code)]
    pub fn rects(&self) -> &[HitRect] {
        &self.rects
    }

    pub fn is_click_through(&self) -> bool {
        self.click_through
    }

    #[allow(dead_code)]
    pub fn hovered_rect_id(&self) -> Option<&str> {
        self.hovered_rect_id.as_deref()
    }

    #[allow(dead_code)]
    pub fn modifier_unlock_held(&self) -> bool {
        self.modifier_unlock_held
    }

    #[allow(dead_code)]
    pub fn click_through_lock(&self) -> bool {
        self.click_through_lock
    }

    pub fn set_modifier_unlock_held(&mut self, held: bool) {
        self.modifier_unlock_held = held;
    }

    pub fn set_click_through_lock(&mut self, locked: bool) {
        self.click_through_lock = locked;
    }

    pub fn set_input_focus_active(&mut self, active: bool) {
        self.input_focus_active = active;
    }

    /// Finds the topmost interactive rect containing `(logical_x, logical_y)`.
    /// Later rects in the list take precedence when overlapping.
    pub fn hit_test(&self, logical_x: f64, logical_y: f64) -> Option<&HitRect> {
        self.rects
            .iter()
            .rev()
            .find(|r| r.interactive && r.contains_logical(logical_x, logical_y))
    }

    /// Advances the state machine at `now` given an optional logical cursor position
    /// relative to the stage work area.
    pub fn evaluate(
        &mut self,
        cursor_logical: Option<(f64, f64)>,
        now: Instant,
    ) -> HitLeaseDecision {
        let next_hover = cursor_logical
            .and_then(|(x, y)| self.hit_test(x, y))
            .map(|r| r.id.clone());

        if next_hover.is_some() {
            self.last_hit_at = Some(now);
        }

        let hover_changed = next_hover != self.hovered_rect_id;
        self.hovered_rect_id = next_hover;

        let debounce_active = self
            .last_hit_at
            .map(|t| now.saturating_duration_since(t) < self.leave_debounce)
            .unwrap_or(false);

        let next_click_through = if self.click_through_lock {
            true
        } else if self.input_focus_active || self.modifier_unlock_held {
            false
        } else if self.hovered_rect_id.is_some() || debounce_active {
            false
        } else {
            true
        };

        let click_through_changed = next_click_through != self.click_through;
        self.click_through = next_click_through;

        HitLeaseDecision {
            click_through: self.click_through,
            hovered_rect_id: self.hovered_rect_id.clone(),
            modifier_unlock_held: self.modifier_unlock_held,
            click_through_locked: self.click_through_lock,
            click_through_changed,
            hover_changed,
        }
    }
}

/// Headless verification of hitbox click-through leasing (`--selftest-hitlease`).
pub fn selftest_hitlease() -> Result<(), String> {
    let mut machine = HitLeaseMachine::default();
    machine.set_rects(vec![
        HitRect {
            id: "bg-non-interactive".into(),
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
            interactive: false,
        },
        HitRect {
            id: "hud-bar".into(),
            x: 400.0,
            y: 8.0,
            w: 440.0,
            h: 56.0,
            interactive: true,
        },
        HitRect {
            id: "pip-pet".into(),
            x: 1000.0,
            y: 900.0,
            w: 84.0,
            h: 84.0,
            interactive: true,
        },
    ]);

    let t0 = Instant::now();

    // 1. Outside interactive rects (even inside non-interactive rect) -> click-through remains true
    let d1 = machine.evaluate(Some((100.0, 100.0)), t0);
    if !d1.click_through || d1.hovered_rect_id.is_some() {
        return Err("expected click-through=true outside interactive rects".into());
    }

    // 2. Cursor enters hud-bar -> lifts click-through immediately
    let d2 = machine.evaluate(Some((450.0, 24.0)), t0 + Duration::from_millis(10));
    if d2.click_through || d2.hovered_rect_id.as_deref() != Some("hud-bar") {
        return Err("expected click-through=false while hovering hud-bar".into());
    }

    // 3. Cursor leaves hud-bar -> 180ms debounce keeps click-through=false at +100ms
    let d3 = machine.evaluate(Some((100.0, 100.0)), t0 + Duration::from_millis(110));
    if d3.click_through || d3.hovered_rect_id.is_some() {
        return Err("expected 180ms leave debounce to hold click-through=false at +100ms".into());
    }

    // 4. After 180ms elapsed since last hit (+195ms from t0+10ms) -> restores click-through=true
    let d4 = machine.evaluate(Some((100.0, 100.0)), t0 + Duration::from_millis(195));
    if !d4.click_through {
        return Err("expected click-through=true after 180ms leave debounce".into());
    }

    // 5. Temporary modifier unlock lifts click-through anywhere
    machine.set_modifier_unlock_held(true);
    let d5 = machine.evaluate(Some((100.0, 100.0)), t0 + Duration::from_millis(210));
    if d5.click_through || !d5.modifier_unlock_held {
        return Err("expected modifier_unlock_held to disable click-through".into());
    }

    // 6. click_through_lock overrides modifier unlock & hover
    machine.set_click_through_lock(true);
    let d6 = machine.evaluate(Some((450.0, 24.0)), t0 + Duration::from_millis(220));
    if !d6.click_through || !d6.click_through_locked {
        return Err("expected click_through_lock to enforce click-through=true".into());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_ignores_non_interactive_and_respects_order() {
        let mut m = HitLeaseMachine::default();
        m.set_rects(vec![
            HitRect {
                id: "passive".into(),
                x: 0.0,
                y: 0.0,
                w: 500.0,
                h: 500.0,
                interactive: false,
            },
            HitRect {
                id: "back".into(),
                x: 50.0,
                y: 50.0,
                w: 100.0,
                h: 100.0,
                interactive: true,
            },
            HitRect {
                id: "front".into(),
                x: 80.0,
                y: 80.0,
                w: 40.0,
                h: 40.0,
                interactive: true,
            },
        ]);

        assert!(m.hit_test(10.0, 10.0).is_none());
        assert_eq!(m.hit_test(60.0, 60.0).unwrap().id, "back");
        assert_eq!(m.hit_test(90.0, 90.0).unwrap().id, "front");
    }

    #[test]
    fn debounce_180ms_and_overrides_behave_deterministically() {
        let mut m = HitLeaseMachine::default();
        m.set_rects(vec![HitRect {
            id: "pet".into(),
            x: 100.0,
            y: 100.0,
            w: 84.0,
            h: 84.0,
            interactive: true,
        }]);

        let t0 = Instant::now();
        let d = m.evaluate(Some((120.0, 120.0)), t0);
        assert!(!d.click_through);
        assert!(d.click_through_changed);
        assert!(d.hover_changed);

        // Leave at t0 + 20ms -> still within 180ms from t0
        let d = m.evaluate(Some((10.0, 10.0)), t0 + Duration::from_millis(20));
        assert!(!d.click_through);
        assert!(!d.click_through_changed);
        assert!(d.hover_changed);

        // At t0 + 179ms -> still debounced
        let d = m.evaluate(Some((10.0, 10.0)), t0 + Duration::from_millis(179));
        assert!(!d.click_through);

        // At t0 + 180ms -> restores click-through
        let d = m.evaluate(Some((10.0, 10.0)), t0 + Duration::from_millis(180));
        assert!(d.click_through);
        assert!(d.click_through_changed);

        // Modifier unlock opens click-through; releasing restores it
        m.set_modifier_unlock_held(true);
        let d = m.evaluate(Some((10.0, 10.0)), t0 + Duration::from_millis(200));
        assert!(!d.click_through);
        m.set_modifier_unlock_held(false);
        let d = m.evaluate(Some((10.0, 10.0)), t0 + Duration::from_millis(210));
        assert!(d.click_through);

        // Lock overrides even direct hover & input focus
        m.set_click_through_lock(true);
        m.set_input_focus_active(true);
        let d = m.evaluate(Some((120.0, 120.0)), t0 + Duration::from_millis(220));
        assert!(d.click_through);
    }

    #[test]
    fn selftest_hitlease_passes() {
        assert!(selftest_hitlease().is_ok());
    }
}
