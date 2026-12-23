//! The §5.1 surface-migration benchmark suite — the hierarchy, measured.
//!
//! The migration's measurable claim: the supertrait hierarchy and the
//! blanket `Monad` are *free* — a generic program bounded only on the
//! migrated hierarchy (`CategoricalMonad`, which now carries
//! `CategoricalPointed`, with `run_fmap` derived over the generic `Self`)
//! monomorphizes into exactly the idiomatic spelling on the pointwise
//! witnesses, the same verdict `benches/monad.rs` records for the strict
//! layer's own bound. The deterministic consequences (the blanket ==
//! split-kernel allocation counts, the derivation's eager `Vec` floor)
//! live in `tests/hierarchy_gates.rs` and are kept in lockstep with these
//! closures.
//!
//! The §6.1 three-way comparison, over the pointwise witnesses — the
//! universe where the derivations *are* the idiomatic elimination:
//!
//! - **`hierarchy/pointwise_option_warm` / `_cold`** — the derived
//!   `run_fmap` (`run_bind ∘ run_pure`, §2.4) over `Option<i32>`
//!   (`Some(21)` / `None`); `A_naive` spells every step as its own match,
//!   `B_idiomatic` is the lazy `.map`, `C_hierarchy` is the generic
//!   program over the `CategoricalMonad` bound alone — a program the
//!   pre-migration split layer could not express (no edge, no derivation).
//! - **`hierarchy/pointwise_result_warm` / `_cold`** — the same derivation
//!   over the fallible effect `Result<i32, String>`: the arrow is total,
//!   the fallibility lives in the container — the edge's `run_pure` lifts
//!   into `Ok`, and the `run_bind` discriminant short-circuits the `Err`
//!   unchanged (cold: the short-circuit is the timed region).
//!
//! The eager `Vec` shape is deliberately not a wall-clock group here, for
//! the §4.4 reason: the `bind ∘ pure` derivation pays the per-element
//! `pure` floor on a container witness — that floor is pinned
//! deterministically by `tests/hierarchy_gates.rs` (the derivation's
//! count > the `run_map` kernel's, with the §2.3 rationale), and the
//! fused B-parity story it defers to is `benches/abc.rs`'s territory. The
//! pointwise groups carry the §6.1 verdict: after monomorphization the
//! hierarchy edges and the blanket are erased, so C is B's spelling.
//!
//! Run with:
//!
//! ```text
//! cargo bench --bench hierarchy
//! ```
use catheo::{CategoricalMonad, OptionWitness, ResultWitness};
use criterion::{BenchmarkGroup, Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use std::time::Duration;

type BenchRoutine = fn() -> i64;

/// The derived functor operation over the migrated hierarchy bound — the
/// generic program the pre-migration split layer refused to compile
/// (lockstep with `tests/hierarchy_gates.rs`).
fn hierarchy_fmap<M: CategoricalMonad>(input: M::Type<i32>) -> M::Type<i64> {
    <M as CategoricalMonad>::run_fmap(input, |x: i32| i64::from(x) * 2)
}

// ─── Option universes (the derived fmap) ──────────────────────────────────

/// A: every step is its own match, materializing its own intermediate.
fn option_warm_naive() -> i64 {
    match Some(21_i32) {
        Some(x) => i64::from(x) * 2,
        None => -1,
    }
}

/// B: the idiomatic one-pass chain.
fn option_warm_idiomatic() -> i64 {
    Some(21_i32).map_or(-1, |x: i32| i64::from(x) * 2)
}

/// C: the generic program over the migrated hierarchy bound.
fn option_warm_hierarchy() -> i64 {
    hierarchy_fmap::<OptionWitness>(Some(21_i32)).unwrap_or(-1)
}

fn option_cold_naive() -> i64 {
    match None::<i32> {
        Some(x) => i64::from(x) * 2,
        None => -1,
    }
}

fn option_cold_idiomatic() -> i64 {
    None::<i32>.map_or(-1, |x: i32| i64::from(x) * 2)
}

fn option_cold_hierarchy() -> i64 {
    hierarchy_fmap::<OptionWitness>(None).unwrap_or(-1)
}

// ─── Result universes (the derivation over the fallible effect) ──────────

fn result_warm_naive() -> i64 {
    match Ok::<i32, String>(21) {
        Ok(x) => i64::from(x) * 2,
        Err(_) => -1,
    }
}

fn result_warm_idiomatic() -> i64 {
    Ok::<i32, String>(21).map_or(-1, |x: i32| i64::from(x) * 2)
}

fn result_warm_hierarchy() -> i64 {
    hierarchy_fmap::<ResultWitness<String>>(Ok(21_i32)).unwrap_or(-1)
}

/// The effect rejects: the `Err` forwards unchanged, and the timed region
/// is the `run_bind` discriminant short-circuit.
fn result_cold_naive() -> i64 {
    match Err::<i32, String>("negative record".to_owned()) {
        Ok(x) => i64::from(x) * 2,
        Err(_) => -1,
    }
}

fn result_cold_idiomatic() -> i64 {
    Err::<i32, String>("negative record".to_owned()).map_or(-1, |x: i32| i64::from(x) * 2)
}

fn result_cold_hierarchy() -> i64 {
    hierarchy_fmap::<ResultWitness<String>>(Err("negative record".to_owned())).unwrap_or(-1)
}

/// The pointwise universe has no size dimension: the timed unit is one
/// program run (the §6.1 element sizes would just repeat the same
/// discriminant test) — the `benches/monad.rs` posture.
fn bench_pointwise_three_way(
    mut group: BenchmarkGroup<'_, criterion::measurement::WallTime>,
    routines: [(&str, BenchRoutine); 3],
) {
    group.sample_size(30);
    group.warm_up_time(Duration::from_millis(500));
    group.measurement_time(Duration::from_secs(2));
    for (name, routine) in routines {
        group.bench_function(name, |b| {
            b.iter(|| black_box(routine()));
        });
    }
}

fn bench_option_warm(c: &mut Criterion) {
    bench_pointwise_three_way(
        c.benchmark_group("hierarchy/pointwise_option_warm"),
        [
            ("A_naive", option_warm_naive),
            ("B_idiomatic", option_warm_idiomatic),
            ("C_hierarchy", option_warm_hierarchy),
        ],
    );
}

fn bench_option_cold(c: &mut Criterion) {
    bench_pointwise_three_way(
        c.benchmark_group("hierarchy/pointwise_option_cold"),
        [
            ("A_naive", option_cold_naive),
            ("B_idiomatic", option_cold_idiomatic),
            ("C_hierarchy", option_cold_hierarchy),
        ],
    );
}

fn bench_result_warm(c: &mut Criterion) {
    bench_pointwise_three_way(
        c.benchmark_group("hierarchy/pointwise_result_warm"),
        [
            ("A_naive", result_warm_naive),
            ("B_idiomatic", result_warm_idiomatic),
            ("C_hierarchy", result_warm_hierarchy),
        ],
    );
}

fn bench_result_cold(c: &mut Criterion) {
    bench_pointwise_three_way(
        c.benchmark_group("hierarchy/pointwise_result_cold"),
        [
            ("A_naive", result_cold_naive),
            ("B_idiomatic", result_cold_idiomatic),
            ("C_hierarchy", result_cold_hierarchy),
        ],
    );
}

criterion_group!(
    benches,
    bench_option_warm,
    bench_option_cold,
    bench_result_warm,
    bench_result_cold,
);
criterion_main!(benches);
