//! Unified shader & material policy state machine (budget, device-loss strikes,
//! and debounced crash-guard persistence).
use nana_ui::{DeviceGeneration, GpuContext};
use nanatype_wgsl::{ShaderCompileCost, ShaderCostError, ShaderDrawCost, checked_add_u64};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::super::effects::DeviceGenerations;
use super::super::shader_guard::{self, Guard};

/// What all skin programs together may cost in one second: per-pixel cost
/// (`ShaderProgram::compile_cost`) times covered pixels, summed over every draw.
/// This is a deterministic work-unit ceiling, not a measured GPU-time
/// guarantee: instruction latency, backend and device caps differ.
pub(super) const DEFAULT_COST_BUDGET: u64 = 3_000_000_000_000;
static COST_BUDGET: AtomicU64 = AtomicU64::new(DEFAULT_COST_BUDGET);
const BUDGET_WINDOW: Duration = Duration::from_secs(1);
/// Programs drawn this close to a device's last draw share its loss.
const LOSS_WINDOW: Duration = Duration::from_secs(2);
static POLICY_EPOCH: AtomicU64 = AtomicU64::new(0);
static HAS_NOTICES: AtomicBool = AtomicBool::new(false);

fn bump_policy_epoch() {
    POLICY_EPOCH.fetch_add(1, Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DisableReason {
    OverBudget,
    OverBudgetWhenFrozen,
    DeviceLostTwice,
    CompileFailed,
    CrashGuard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShaderPolicyState {
    Active,
    Throttled,
    Disabled(DisableReason),
}

#[derive(Default, Clone, Copy)]
pub(super) struct Spend {
    pub cost: u64,
    pub animated: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    Freeze,
    Disable,
}

/// When one window's draws together went over `budget`: the program that
/// spent most, frozen if it was playing and disabled if it already was not.
pub(super) fn budget_verdict(
    spent: &HashMap<String, Spend>,
    budget: u64,
) -> Option<(&str, Verdict)> {
    let total = spent
        .values()
        .try_fold(0u64, |total, s| checked_add_u64(total, s.cost));
    if matches!(total, Ok(total) if total <= budget) {
        return None;
    }
    let (hash, s) = spent.iter().max_by_key(|(hash, s)| (s.cost, *hash))?;
    Some((
        hash,
        if s.animated {
            Verdict::Freeze
        } else {
            Verdict::Disable
        },
    ))
}

pub(super) fn short(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

#[derive(Default)]
pub(super) struct PolicyStore {
    states: HashMap<String, ShaderPolicyState>,
    disable_reasons: HashMap<String, String>,
    device_losses: HashMap<String, u8>,
    generations: DeviceGenerations,
    /// Aligned with `generations` (max 4): `None` when only materials drew on it.
    devices: Vec<(DeviceGeneration, Option<GpuContext>)>,
    /// Interned program hashes. Repeated 60 fps draws clone a pointer rather
    /// than allocating a new key for `last_drawn`.
    shader_names: HashMap<String, Arc<str>>,
    last_drawn: HashMap<(DeviceGeneration, Arc<str>), Instant>,
    window: Option<Instant>,
    window_total: u64,
    spent: HashMap<String, Spend>,
    notices: Vec<String>,
    announces: bool,
    material_programs: HashMap<u64, (Arc<str>, ShaderCompileCost)>,
}

static POLICY: LazyLock<Mutex<PolicyStore>> = LazyLock::new(|| {
    Mutex::new(PolicyStore {
        announces: true,
        ..Default::default()
    })
});

pub(super) fn store() -> MutexGuard<'static, PolicyStore> {
    POLICY.lock().unwrap_or_else(|e| e.into_inner())
}

impl PolicyStore {
    pub fn state(&self, hash: &str) -> ShaderPolicyState {
        self.states
            .get(hash)
            .copied()
            .unwrap_or(ShaderPolicyState::Active)
    }

    pub fn is_stopped(&self, hash: &str) -> bool {
        !matches!(self.state(hash), ShaderPolicyState::Active)
    }

    pub fn is_throttled(&self, hash: &str) -> bool {
        matches!(self.state(hash), ShaderPolicyState::Throttled)
    }

    pub fn is_disabled(&self, hash: &str) -> bool {
        matches!(self.state(hash), ShaderPolicyState::Disabled(_))
    }

    fn push_notice(&mut self, notice: String) {
        self.notices.push(notice);
        if self.announces {
            HAS_NOTICES.store(true, Ordering::Release);
        }
    }

    pub fn disable_reason(&self, hash: &str) -> Option<&str> {
        self.disable_reasons
            .get(hash)
            .map(String::as_str)
            .or_else(|| match self.states.get(hash) {
                Some(ShaderPolicyState::Disabled(DisableReason::OverBudget)) => {
                    Some("over the GPU budget")
                }
                Some(ShaderPolicyState::Disabled(DisableReason::OverBudgetWhenFrozen)) => {
                    Some("over the GPU budget even when frozen")
                }
                Some(ShaderPolicyState::Disabled(DisableReason::DeviceLostTwice)) => {
                    Some("the GPU device was lost twice while it ran")
                }
                Some(ShaderPolicyState::Disabled(DisableReason::CompileFailed)) => {
                    Some("shader compilation failed")
                }
                Some(ShaderPolicyState::Disabled(DisableReason::CrashGuard)) => {
                    Some("blocked after an earlier GPU driver crash")
                }
                _ => None,
            })
    }

    pub fn take_notices(&mut self) -> Vec<String> {
        if self.announces {
            HAS_NOTICES.store(false, Ordering::Release);
        }
        std::mem::take(&mut self.notices)
    }

    fn set_disabled(&mut self, hash: &str, reason: DisableReason, why: Option<&str>) {
        let was_disabled = self.is_disabled(hash);
        if self
            .states
            .insert(hash.to_owned(), ShaderPolicyState::Disabled(reason))
            != Some(ShaderPolicyState::Disabled(reason))
        {
            bump_policy_epoch();
        }
        if let Some(why) = why {
            self.disable_reasons.insert(hash.to_owned(), why.to_owned());
            if !was_disabled {
                nanatype_diag::report!(crate::diag::SHADER_DISABLED; "{}: {why}", short(hash));
                self.push_notice(format!("Skin shader {} disabled: {why}", short(hash)));
            }
        }
    }

    pub fn disable(&mut self, hash: &str, reason: DisableReason, why: Option<&str>) {
        let losses = self.device_losses.entry(hash.to_owned()).or_default();
        *losses = (*losses).max(2);
        self.set_disabled(hash, reason, why);
    }

    pub fn record_compile_error(&mut self, hash: &str, err: &str) {
        let losses = self.device_losses.entry(hash.to_owned()).or_default();
        *losses += 1;
        self.set_disabled(hash, DisableReason::CompileFailed, Some(err));
    }

    pub fn init_guard(&mut self, path: PathBuf) {
        let (guard, crashed) = Guard::open(path);
        let crashed_set: HashSet<&String> = crashed.iter().collect();
        let blocked: Vec<String> = guard.blocked().cloned().collect();
        for hash in blocked {
            let why = crashed_set
                .contains(&hash)
                .then_some("it was running when NanaType or the GPU driver stopped");
            self.disable(&hash, DisableReason::CrashGuard, why);
        }
        *shader_guard::shared() = guard;
    }

    pub fn close_guard(&mut self) {
        shader_guard::shared().close();
    }

    pub fn flush_guard(&self) {
        shader_guard::shared().flush();
    }

    pub fn retry_disabled(&mut self) {
        shader_guard::shared().reset();
        if !self.states.is_empty() {
            bump_policy_epoch();
        }
        self.states.clear();
        self.disable_reasons.clear();
        self.device_losses.clear();
    }

    pub fn observe(
        &mut self,
        generation: DeviceGeneration,
        gpu: Option<&GpuContext>,
    ) -> Option<DeviceGeneration> {
        if let Some((_, slot)) = self.devices.iter_mut().find(|(g, _)| *g == generation) {
            if slot.is_none() {
                *slot = gpu.cloned();
            }
            return None;
        }
        let lost: Vec<DeviceGeneration> = self
            .devices
            .iter()
            .filter(|(_, d)| d.as_ref().is_some_and(GpuContext::is_lost))
            .map(|(g, _)| *g)
            .collect();
        for g in lost {
            self.attribute_loss(g);
        }
        let retired = self.generations.touch(generation);
        self.devices.push((generation, gpu.cloned()));
        if let Some(retired) = retired {
            self.devices.retain(|(g, _)| *g != retired);
            self.last_drawn.retain(|(g, _), _| *g != retired);
        }
        let before = self.states.len();
        self.states.retain(|hash, state| {
            !matches!(state, ShaderPolicyState::Disabled(_))
                || self.device_losses.get(hash).copied().unwrap_or(0) >= 2
        });
        self.disable_reasons.retain(|hash, _| {
            matches!(self.states.get(hash), Some(ShaderPolicyState::Disabled(_)))
        });
        if self.states.len() != before {
            bump_policy_epoch();
        }
        retired
    }

    fn attribute_loss(&mut self, generation: DeviceGeneration) {
        let drawn: Vec<(Arc<str>, Instant)> = self
            .last_drawn
            .iter()
            .filter(|((g, _), _)| *g == generation)
            .map(|((_, h), at)| (h.clone(), *at))
            .collect();
        self.last_drawn.retain(|(g, _), _| *g != generation);
        self.strike(drawn);
    }

    pub(super) fn strike<I, S>(&mut self, drawn: I)
    where
        I: IntoIterator<Item = (S, Instant)>,
        S: AsRef<str>,
    {
        let drawn: Vec<_> = drawn.into_iter().collect();
        let Some(latest) = drawn.iter().map(|(_, at)| *at).max() else {
            return;
        };
        for (hash, at) in drawn {
            if latest.duration_since(at) > LOSS_WINDOW {
                continue;
            }
            let hash = hash.as_ref();
            let failed = self.device_losses.entry(hash.to_owned()).or_default();
            *failed += 1;
            if *failed >= 2 {
                self.disable(
                    hash,
                    DisableReason::DeviceLostTwice,
                    Some("the GPU device was lost twice while it ran"),
                );
            }
        }
    }

    fn apply_budget_verdict(&mut self, hash: &str, verdict: Verdict) {
        let throttled = self.is_throttled(hash);
        match verdict {
            Verdict::Freeze if !throttled => {
                if self
                    .states
                    .insert(hash.to_owned(), ShaderPolicyState::Throttled)
                    != Some(ShaderPolicyState::Throttled)
                {
                    bump_policy_epoch();
                }
                let why = "over the GPU budget, now frozen";
                nanatype_diag::report!(crate::diag::SHADER_DISABLED; "{}: {why}", short(hash));
                self.push_notice(format!("Skin shader {} {why}", short(hash)));
            }
            _ => {
                let (reason, why) = if throttled {
                    (
                        DisableReason::OverBudgetWhenFrozen,
                        "over the GPU budget even when frozen",
                    )
                } else {
                    (DisableReason::OverBudget, "over the GPU budget")
                };
                self.disable(hash, reason, Some(why));
            }
        }
    }

    fn roll_window(&mut self, now: Instant) {
        let Some(start) = self.window else {
            self.window = Some(now);
            return;
        };
        if now.duration_since(start) < BUDGET_WINDOW {
            return;
        }
        let verdict = budget_verdict(&self.spent, COST_BUDGET.load(Ordering::Relaxed))
            .map(|(hash, verdict)| (hash.to_owned(), verdict));
        if let Some((hash, verdict)) = verdict {
            self.apply_budget_verdict(&hash, verdict);
        }
        self.spent.clear();
        self.window_total = 0;
        self.window = Some(now);
    }

    fn accept_cost(
        &mut self,
        hash: &str,
        cost: Result<ShaderDrawCost, ShaderCostError>,
        animated: bool,
        now: Instant,
        budget: u64,
    ) -> Option<(u64, u64)> {
        self.roll_window(now);
        if self.is_disabled(hash) {
            return None;
        }
        let cost = match cost {
            Ok(cost) => cost.get(),
            Err(error) => {
                let detail = error.to_string();
                self.disable(hash, DisableReason::OverBudget, Some(&detail));
                return None;
            }
        };
        match checked_add_u64(self.window_total, cost) {
            Ok(total) if total <= budget => Some((cost, total)),
            Ok(_) => {
                self.apply_over_budget(hash, cost, animated);
                None
            }
            Err(_) => {
                self.disable(
                    hash,
                    DisableReason::OverBudget,
                    Some("shader cost overflowed"),
                );
                None
            }
        }
    }

    /// Apply the over-budget verdict to whichever program would own the
    /// largest share after the candidate draw, not merely to the requester.
    /// The candidate is hypothetical until the caller commits it.
    fn apply_over_budget(&mut self, hash: &str, cost: u64, animated: bool) {
        let victim = self
            .spent
            .iter()
            .map(|(existing, spend)| {
                (
                    existing.as_str(),
                    if existing == hash {
                        spend.cost.saturating_add(cost)
                    } else {
                        spend.cost
                    },
                    spend.animated || (existing == hash && animated),
                )
            })
            .chain((!self.spent.contains_key(hash)).then_some((hash, cost, animated)))
            .max_by(|left, right| left.1.cmp(&right.1).then_with(|| left.0.cmp(right.0)))
            .map(|(hash, _, animated)| (hash.to_owned(), animated));
        if let Some((victim, animated)) = victim {
            self.apply_budget_verdict(
                &victim,
                if animated {
                    Verdict::Freeze
                } else {
                    Verdict::Disable
                },
            );
        }
    }

    fn commit_cost(&mut self, hash: &str, cost: u64, total: u64, animated: bool) -> bool {
        let s = if let Some(s) = self.spent.get_mut(hash) {
            s
        } else {
            self.spent.entry(hash.to_owned()).or_default()
        };
        match checked_add_u64(s.cost, cost) {
            Ok(next) => {
                s.cost = next;
                s.animated |= animated;
                self.window_total = total;
                true
            }
            Err(_) => {
                self.disable(
                    hash,
                    DisableReason::OverBudget,
                    Some("shader cost overflowed"),
                );
                false
            }
        }
    }

    pub fn watch_guard(&mut self, hash: &str) -> bool {
        shader_guard::watch(hash)
    }

    fn intern_hash(&mut self, hash: &str) -> Arc<str> {
        if let Some(interned) = self.shader_names.get(hash) {
            return Arc::clone(interned);
        }
        let interned = Arc::<str>::from(hash);
        self.shader_names
            .insert(hash.to_owned(), Arc::clone(&interned));
        interned
    }

    pub fn draw_guard(&mut self, hash: &str, now: Instant) -> bool {
        shader_guard::draw(hash, now)
    }

    /// Admit and pre-charge one draw before its GPU command is recorded.
    pub fn admit_draw(
        &mut self,
        generation: DeviceGeneration,
        hash: &str,
        cost: Result<ShaderDrawCost, ShaderCostError>,
        animated: bool,
        now: Instant,
    ) -> bool {
        let Some((cost, total)) = self.accept_cost(
            hash,
            cost,
            animated,
            now,
            COST_BUDGET.load(Ordering::Relaxed),
        ) else {
            return false;
        };
        if !self.draw_guard(hash, now) || !self.commit_cost(hash, cost, total, animated) {
            return false;
        }
        let interned = self.intern_hash(hash);
        self.last_drawn.insert((generation, interned), now);
        true
    }

    /// Charge a draw whose API already committed it (the NanaUI material path).
    pub fn charge_draw(
        &mut self,
        generation: Option<DeviceGeneration>,
        hash: &str,
        cost: Result<ShaderDrawCost, ShaderCostError>,
        animated: bool,
        now: Instant,
    ) {
        self.charge_draw_with_budget(
            generation,
            hash,
            cost,
            animated,
            now,
            COST_BUDGET.load(Ordering::Relaxed),
        );
    }

    fn charge_draw_with_budget(
        &mut self,
        generation: Option<DeviceGeneration>,
        hash: &str,
        cost: Result<ShaderDrawCost, ShaderCostError>,
        animated: bool,
        now: Instant,
        budget: u64,
    ) {
        if let Some(generation) = generation {
            let interned = self.intern_hash(hash);
            self.last_drawn.insert((generation, interned), now);
        }
        self.draw_guard(hash, now);
        self.roll_window(now);
        let cost = match cost {
            Ok(cost) => cost.get(),
            Err(error) => {
                let detail = error.to_string();
                self.disable(hash, DisableReason::OverBudget, Some(&detail));
                return;
            }
        };
        // This draw already reached the GPU, so its work can never be erased
        // from the window. Saturating accounting keeps the ledger honest even
        // after an overflow and lets the verdict pick the real top spender.
        self.window_total = self.window_total.saturating_add(cost);
        let spend = if let Some(spend) = self.spent.get_mut(hash) {
            spend
        } else {
            self.spent.entry(hash.to_owned()).or_default()
        };
        spend.cost = spend.cost.saturating_add(cost);
        spend.animated |= animated;
        if self.window_total > budget
            && let Some((victim, verdict)) = budget_verdict(&self.spent, budget)
        {
            let victim = victim.to_owned();
            self.apply_budget_verdict(&victim, verdict);
        }
    }

    pub fn register_material(&mut self, key: u64, hash: String, cost: ShaderCompileCost) {
        let interned = if let Some(existing) = self.shader_names.get(&hash) {
            Arc::clone(existing)
        } else {
            let interned = Arc::<str>::from(hash.as_str());
            self.shader_names.insert(hash, Arc::clone(&interned));
            interned
        };
        self.material_programs.insert(key, (interned, cost));
    }

    pub fn material_program(&self, key: u64) -> Option<(Arc<str>, ShaderCompileCost)> {
        self.material_programs.get(&key).cloned()
    }
}

/// Replace the GPU budget (for tests that drive programs over it); returns
/// the previous one.
#[doc(hidden)]
pub fn set_cost_budget(budget: u64) -> u64 {
    COST_BUDGET.swap(budget, Ordering::Relaxed)
}

/// Start the crash guard with its record at `path`. Programs that were on
/// trial when the last run ended are disabled, with a notice.
pub fn init_guard(path: PathBuf) {
    store().init_guard(path);
}

/// A clean exit: no program on trial crashed the process.
pub fn close_guard() {
    store().close_guard();
}

/// Wait for any queued background crash-guard writes to reach disk.
#[doc(hidden)]
pub fn flush_guard() {
    store().flush_guard();
}

/// The operator turned advanced effects back on: retry every disabled,
/// frozen or crash-blocked program.
pub fn retry_disabled() {
    store().retry_disabled();
    super::renderer::clear_reported();
}

pub fn has_notices() -> bool {
    HAS_NOTICES.load(Ordering::Acquire)
}

pub fn take_notices() -> Vec<String> {
    store().take_notices()
}

pub fn policy_epoch() -> u64 {
    POLICY_EPOCH.load(Ordering::Relaxed)
}

pub(super) fn stopped(hash: &str) -> bool {
    store().is_stopped(hash)
}

pub(super) fn throttled(hash: &str) -> bool {
    store().is_throttled(hash)
}

pub(super) fn disabled(hash: &str) -> bool {
    store().is_disabled(hash)
}

pub(super) fn disable_reason(hash: &str) -> Option<String> {
    store().disable_reason(hash).map(str::to_owned)
}

#[cfg(test)]
pub(in crate::ui) fn disable_for_test(hash: &str, detail: &str) {
    let mut s = store();
    s.disable(hash, DisableReason::CompileFailed, None);
    s.disable_reasons.insert(hash.to_owned(), detail.to_owned());
}

/// Put the material program keyed `key` under the effects' protection.
pub fn guard_material(key: u64, program: &nanatype_wgsl::ShaderProgram) {
    store().register_material(key, program.hash().to_owned(), program.compile_cost());
}

/// NanaUI asks before it compiles or draws a skin material and reports what
/// each draw shaded: materials share the effects' GPU budget, crash guard and
/// device-loss strikes (on devices an effect has drawn on, the only ones
/// whose loss NanaType can see). One over budget is disabled at once, since a static
/// material has nothing to freeze. Programs NanaType did not register (the
/// framework's own) always run.
///
/// `admit` rejects when even one covered pixel would exceed the window.
/// NanaUI reports the actual covered area through `charge`, whose trait
/// signature cannot veto the draw, so a first crossing above that lower bound
/// disables the material immediately for the next frame.
pub(super) struct MaterialGate;

impl nana_ui::MaterialPolicy for MaterialGate {
    fn admit(&self, generation: Option<DeviceGeneration>, program: u64) -> bool {
        let mut s = store();
        let Some((hash, cost)) = s.material_program(program) else {
            return true;
        };
        if let Some(generation) = generation {
            s.observe(generation, None);
        }
        if s.accept_cost(
            &hash,
            cost.runtime_draw_cost(1, 1),
            false,
            Instant::now(),
            COST_BUDGET.load(Ordering::Relaxed),
        )
        .is_none()
        {
            return false;
        }
        // watch, not draw: NanaUI also asks here before it compiles, and a
        // compile can outlast HEALTHY_AFTER. The healthy clock starts in charge.
        !s.is_disabled(&hash) && s.watch_guard(&hash)
    }

    fn charge(&self, generation: Option<DeviceGeneration>, program: u64, pixels: u64) {
        let mut s = store();
        let Some((hash, cost)) = s.material_program(program) else {
            return;
        };
        let now = Instant::now();
        s.charge_draw(
            generation,
            &hash,
            cost.runtime_draw_cost(pixels, 1),
            false,
            now,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_error_disables_the_program() {
        let mut policy = PolicyStore::default();
        assert!(
            policy
                .accept_cost(
                    "overflow",
                    Err(ShaderCostError::ArithmeticOverflow),
                    true,
                    Instant::now(),
                    u64::MAX,
                )
                .is_none()
        );
        assert!(policy.is_disabled("overflow"));
    }

    #[test]
    fn over_budget_cost_is_denied_before_it_is_charged() {
        let program = nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4(i.base.rgb, 1.); }",
        )
        .unwrap();
        let cost = program
            .compile_cost()
            .runtime_draw_cost(120 * 80, 1)
            .unwrap();
        let now = Instant::now();
        let mut policy = PolicyStore::default();

        assert!(
            policy
                .accept_cost("first", Ok(cost), true, now, 1)
                .is_none()
        );
        assert!(policy.spent.is_empty());
        assert_eq!(policy.window_total, 0);
        assert_eq!(policy.state("first"), ShaderPolicyState::Throttled);

        let (charged, total) = policy
            .accept_cost("second", Ok(cost), true, now, cost.get())
            .unwrap();
        assert!(policy.commit_cost("second", charged, total, true));
        assert_eq!(policy.window_total, cost.get());
        assert_eq!(policy.state("second"), ShaderPolicyState::Active);
        assert!(
            policy
                .accept_cost("third", Ok(cost), true, now, cost.get())
                .is_none()
        );
        assert_eq!(policy.window_total, cost.get());
        assert_eq!(policy.state("third"), ShaderPolicyState::Throttled);
        assert_eq!(
            budget_verdict(&policy.spent, cost.get()),
            None,
            "the denied draw was not charged"
        );
    }

    #[test]
    fn committed_material_work_is_never_erased_and_penalizes_the_top_spender() {
        let program = nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4(i.base.rgb, 1.); }",
        )
        .unwrap();
        let cost = program
            .compile_cost()
            .runtime_draw_cost(120 * 80, 1)
            .unwrap();
        let budget = cost.get().saturating_mul(2) + cost.get() / 2;
        let now = Instant::now();
        let mut policy = PolicyStore::default();

        policy.charge_draw_with_budget(None, "A", Ok(cost), false, now, budget);
        policy.charge_draw_with_budget(None, "A", Ok(cost), false, now, budget);
        assert_eq!(policy.state("A"), ShaderPolicyState::Active);
        assert_eq!(policy.state("B"), ShaderPolicyState::Active);

        policy.charge_draw_with_budget(None, "B", Ok(cost), false, now, budget);
        assert_eq!(policy.window_total, cost.get().saturating_mul(3));
        assert_eq!(policy.spent["A"].cost, cost.get().saturating_mul(2));
        assert_eq!(policy.spent["B"].cost, cost.get());
        assert!(
            policy.is_disabled("A"),
            "the program that already spent most must be disabled"
        );
        assert_eq!(
            policy.state("B"),
            ShaderPolicyState::Active,
            "the smaller requester must not take the blame"
        );
    }

    #[test]
    fn an_already_committed_draw_over_budget_is_still_recorded() {
        let program = nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4(i.base.rgb, 1.); }",
        )
        .unwrap();
        let cost = program
            .compile_cost()
            .runtime_draw_cost(120 * 80, 1)
            .unwrap();
        let mut policy = PolicyStore::default();
        policy.charge_draw_with_budget(None, "material", Ok(cost), false, Instant::now(), 1);
        assert_eq!(policy.window_total, cost.get());
        assert_eq!(policy.spent["material"].cost, cost.get());
        assert!(policy.is_disabled("material"));
    }
}
