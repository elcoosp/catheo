//! Layer 1.5 — the strict `Monad` unification (ARCHITECTURE.md §2.4, v0.5).
//!
//! The classical definition — `pure` and `bind` in **one** trait. Every
//! witness implements [`Monad`] through a single **blanket impl over the
//! generic `Self`**: any `W: CategoricalMonad` (which, since the §5.1
//! surface migration, carries the `CategoricalPointed` edge) is a `Monad`,
//! its required kernels delegating to the split kernels of §2.2, which
//! remain the single lowering. The per-witness delegation impls are gone:
//! a custom type constructor (§2.1) that implements the split pair IS a
//! `Monad`, with no code of its own. No codegen churn: the `pipeline!`
//! grammar and the emitted kernels are untouched, and the §6.1 gates
//! re-apply unchanged.
//!
//! The v0.2-era caveat is retired by the §5.1 surface migration: the
//! shape-generic wall (`E0276`/`E0277` on the hierarchy over a generic
//! `Self`) no longer fires on the supported toolchain window (rustc 1.99.1,
//! the version CI pins, and stable 1.100.1), so the split layer is
//! superseded at the consumer seam. What remains strict: one trait to
//! bound on, laws-tested per witness (`tests/v05_gates.rs`, re-run through
//! the blanket), with [`Monad::join`] provided and [`Monad::fmap`]
//! derived from `bind ∘ pure` — the derivation pinned against the split
//! kernels (`fmap == run_map`) by the same gates.
//!
//! The §5.1 shape-generic traverse signature is the one projection the
//! migrated solver still refuses (`Self::Type<W::Type<U>>` over a bare
//! effect-witness parameter — §7 limitation 4); the traversal kernel keeps
//! its pinned shape.

use crate::categorical::{CategoricalMonad, CategoricalPointed};
use crate::hkt::HKT;

/// The strict monad: `pure` and `bind` in one trait (ARCHITECTURE.md
/// §4.4, v0.5).
///
/// Every monad is a pointed functor — [`Monad::fmap`] derives `map` as
/// `bind(m, |x| pure(f(x)))` and [`Monad::join`] stays `bind(m, identity)`
/// (§4.3.2) — but the trait carries exactly the two required kernels;
/// everything else is provided and law-checked (`tests/v05_gates.rs`).
///
/// The required-kernel signatures are the split layer's, verbatim: a
/// consumer that today bounds on `CategoricalMonad` +
/// `CategoricalPointed` moves to the single bound without rewriting a
/// call site (§5.1's non-breaking-migration posture, delivered at the
/// consumer seam).
///
/// The impl is the §5.1 migration itself: **one blanket over the generic
/// `Self`**, requiring exactly the split pair. The three pre-migration
/// per-witness delegation impls would conflict with it — coherence is the
/// ratchet: no per-witness `Monad` impl can drift back in, and a custom
/// witness (§2.1) inherits the strict surface from its split impls.
pub trait Monad: HKT {
    /// Lift `value` into the witness's minimal container (§4.3 `pure`).
    fn pure<T>(value: T) -> Self::Type<T>;

    /// Monadic sequence: element-to-container transformation, flattened.
    fn bind<T, U, F>(container: Self::Type<T>, f: F) -> Self::Type<U>
    where
        F: Fn(T) -> Self::Type<U>;

    /// Squash a doubled container: `join(m)` is `bind(m, identity)`
    /// (§4.3.2). Provided, mirroring [`CategoricalMonad::run_join`]: a
    /// single default body shared by every witness is the specification
    /// (§2.3), and it monomorphizes per `(witness, T)` exactly like a
    /// required kernel.
    fn join<T>(container: Self::Type<Self::Type<T>>) -> Self::Type<T> {
        Self::bind(container, |inner| inner)
    }

    /// The functor operation, derived: `fmap(m, f)` is
    /// `bind(m, |x| pure(f(x)))`. The derivation is pinned against the
    /// split functor kernel by `tests/v05_gates.rs` (`fmap == run_map`).
    fn fmap<T, U, F>(container: Self::Type<T>, f: F) -> Self::Type<U>
    where
        F: Fn(T) -> U,
    {
        Self::bind(container, |x| Self::pure(f(x)))
    }
}

impl<W> Monad for W
where
    W: CategoricalMonad,
{
    fn pure<T>(value: T) -> Self::Type<T> {
        <Self as CategoricalPointed>::run_pure(value)
    }

    fn bind<T, U, F>(container: Self::Type<T>, f: F) -> Self::Type<U>
    where
        F: Fn(T) -> Self::Type<U>,
    {
        <Self as CategoricalMonad>::run_bind(container, f)
    }
}

// The delegation sites carry no `#[inline(always)]` of their own: §2.2
// mandates the attribute on the *kernels* (every split-impl site), and the
// delegation monomorphizes into those kernels — the abstraction is erased
// by construction, which is exactly what the v0.5 allocation gate pins
// (`tests/v05_gates.rs`: strict == split-kernel counts).
