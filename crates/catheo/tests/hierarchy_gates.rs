//! The surface-migration gates — the §5.1 supertrait hierarchy over a
//! generic `Self`, deterministically.
//!
//! The plan line this file pins (docs/ARCHITECTURE.md §5.1, carried by the
//! §8 v0.5 row's gate as "surface migration still tracked against
//! `-Znext-solver`"):
//!
//! > Migration path: when `-Znext-solver` stabilizes, the split layer is
//! > superseded without breaking user code (the `run_bind` method
//! > signature is compatible with `Monad::bind`).
//!
//! What unblocked the work: the exact shape the wall refused — a GAT
//! supertrait hierarchy with default bodies over a generic `Self`, plus a
//! blanket delegation impl — compiles and runs on the supported toolchain
//! window (the rustc 1.99.1 that CI pins, and stable 1.100.1). The gates
//! pin the migration the §6.1 way (deterministic, no wall-clock
//! flakiness):
//!
//! 1. the hierarchy normalizes: `CategoricalMonad` carries the
//!    `CategoricalPointed` supertrait edge, and the provided `run_fmap`
//!    derivation (`run_bind ∘ run_pure`, §2.4) is pinned == `run_map` per
//!    witness over the xorshift sweep;
//! 2. the blanket strict `Monad`: a custom type constructor implementing
//!    **only** the split kernels IS a `Monad` — no per-witness delegation
//!    impl to write (the split layer superseded at the consumer seam),
//!    and the §2.1 "custom type constructor" extension promise is real on
//!    the strict seam;
//! 3. the end-to-end consumer slice: the same custom witness drives the
//!    `pipeline!` macro surface (fused == unfused oracle agreement) and
//!    the generic strict program — one container, both seams;
//! 4. the abstraction stays free: the blanket's allocation profile is the
//!    split-kernel spelling's, exactly;
//! 5. non-breaking: every pre-migration consumer shape still compiles and
//!    runs — a program bounding on the split pair, the built-in witnesses
//!    through the blanket, and the v0.5 law/allocation gates re-run
//!    unchanged underneath (`tests/v05_gates.rs`).

use catheo::{
    CategoricalFold, CategoricalFunctor, CategoricalIntoIter, CategoricalMonad, CategoricalPointed,
    HKT, Monad, OptionWitness, ResultWitness, VecWitness, pipeline, pipeline_unfused,
};
use catheo_counting_alloc::{Counting, counted};

#[global_allocator]
static COUNTING: Counting = Counting;

// ─── The custom type constructor (the §2.1 extension posture) ────────────

/// A list that is never empty — the invariant `Vec` cannot express, and
/// the reason a consumer extends the library to a custom type constructor
/// (§2.1: "users never write them by hand unless extending the library to
/// a custom type constructor"). The witness is the test-local ZST; the
/// container carries the proof.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NonEmpty<T>(Vec<T>);

impl<T> NonEmpty<T> {
    /// The minimal non-empty list: exactly one element — the `pure`
    /// denotation.
    fn one(value: T) -> Self {
        Self(vec![value])
    }

    /// An guarded constructor: `None` when the input is empty, so the
    /// invariant is established at the edge, not assumed.
    fn try_from_vec(xs: Vec<T>) -> Option<Self> {
        if xs.is_empty() { None } else { Some(Self(xs)) }
    }

    fn iter(&self) -> std::slice::Iter<'_, T> {
        self.0.iter()
    }
}

/// The witness for the [`NonEmpty`] type constructor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
struct NonEmptyWitness;

impl HKT for NonEmptyWitness {
    type Type<T> = NonEmpty<T>;
}

impl CategoricalFunctor for NonEmptyWitness {
    fn run_map<T, U, F>(container: Self::Type<T>, f: F) -> Self::Type<U>
    where
        F: Fn(T) -> U,
    {
        // Length-preserving: the non-empty invariant survives the arrow.
        NonEmpty(container.0.into_iter().map(f).collect())
    }
}

impl CategoricalPointed for NonEmptyWitness {
    fn run_pure<T>(value: T) -> Self::Type<T> {
        NonEmpty::one(value)
    }
}

impl CategoricalMonad for NonEmptyWitness {
    fn run_bind<T, U, F>(container: Self::Type<T>, f: F) -> Self::Type<U>
    where
        F: Fn(T) -> Self::Type<U>,
    {
        NonEmpty(container.0.into_iter().flat_map(|x| f(x).0).collect())
    }
}

impl CategoricalFold for NonEmptyWitness {
    fn run_fold<T, A, F>(container: Self::Type<T>, init: A, f: F) -> A
    where
        F: Fn(A, T) -> A,
    {
        container.0.into_iter().fold(init, f)
    }
}

impl CategoricalIntoIter for NonEmptyWitness {
    type Item<T> = std::vec::IntoIter<T>;

    fn into_iter<T>(container: Self::Type<T>) -> Self::Item<T> {
        container.0.into_iter()
    }
}

// ─── The xorshift sweep (house harness, seed shared with the law gates) ──

struct XorShift(u64);

impl XorShift {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next_i32(&mut self) -> i32 {
        let raw = i64::from((self.next_u64() >> 33) as u32) % 1_000 - 500;
        i32::try_from(raw).unwrap_or(0)
    }
}

const XORSHIFT_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

fn sweep_vecs() -> Vec<Vec<i32>> {
    let mut rng = XorShift(XORSHIFT_SEED);
    let mut cases: Vec<Vec<i32>> = vec![
        vec![],
        vec![0],
        vec![1, 2],
        vec![-3, 0, 7],
        vec![499, -499, 1],
    ];
    for _ in 0..12 {
        let len = (rng.next_u64() % 6) as usize;
        cases.push((0..len).map(|_| rng.next_i32()).collect());
    }
    cases
}

fn sweep_options() -> Vec<Option<i32>> {
    sweep_vecs()
        .into_iter()
        .map(|xs| xs.into_iter().next())
        .collect()
}

// ─── 1. The hierarchy: the edge lands, `run_fmap` derives over `Self` ────

/// The generic consumer the pre-migration split layer could not express:
/// bounded on `CategoricalMonad` alone, it reaches BOTH required kernels —
/// `run_bind` through its own bound and `run_pure` through the
/// `CategoricalPointed` supertrait edge — and the provided `run_fmap`
/// derivation over the generic `Self`.
fn stretch<M: CategoricalMonad>(m: M::Type<i32>) -> M::Type<i32> {
    <M as CategoricalMonad>::run_fmap(m, |x: i32| x.wrapping_mul(2))
}

#[test]
fn the_hierarchy_edge_normalizes_and_run_fmap_derives_over_generic_self() {
    // The built-ins, through the hierarchy edge:
    for xs in sweep_vecs() {
        if xs.is_empty() {
            continue;
        }
        let ring = NonEmpty::try_from_vec(xs.clone()).expect("non-empty by filter above");
        assert_eq!(
            stretch::<NonEmptyWitness>(ring.clone()),
            <NonEmptyWitness as CategoricalFunctor>::run_map(ring, |x: i32| x * 2),
            "the derived run_fmap == run_map on the custom witness"
        );
    }
    for xs in sweep_vecs() {
        let expected = <VecWitness as CategoricalFunctor>::run_map(xs.clone(), |x: i32| x * 2);
        assert_eq!(stretch::<VecWitness>(xs.clone()), expected);
        let expected =
            <OptionWitness as CategoricalFunctor>::run_map(xs.first().copied(), |x: i32| x * 2);
        assert_eq!(stretch::<OptionWitness>(xs.first().copied()), expected);
    }
    // run_join rides the same hierarchy (already provided; now reachable
    // from a `CategoricalMonad`-only bound together with `run_pure`):
    let flat = <VecWitness as CategoricalMonad>::run_join(vec![vec![1, 2], vec![3]]);
    assert_eq!(flat, vec![1, 2, 3]);
}

// ─── 2. The blanket: the split pair is a `Monad` ──────────────────────────

/// The composed program over the single strict bound — the §4.4 shape,
/// now instantiated for a witness its author never wrote a `Monad` impl
/// for. Before the migration this function had exactly three
/// instantiations (the per-witness delegation impls); the blanket makes
/// every split-pair witness one.
fn labels<M: Monad>(m: M::Type<i32>) -> M::Type<String> {
    M::fmap(m, |x: i32| format!("x={x}"))
}

#[test]
fn the_blanket_grants_monad_to_a_custom_split_pair_witness() {
    // pure, through the blanket, onto the custom container:
    let lifted = <NonEmptyWitness as Monad>::pure(7_i32);
    assert_eq!(lifted, NonEmpty::one(7), "pure is the one-element list");

    // bind, through the blanket, delegating to the split kernel:
    let bound =
        <NonEmptyWitness as Monad>::bind(NonEmpty::one(21_i32), |x: i32| NonEmpty(vec![x, x + 1]));
    assert_eq!(bound, NonEmpty(vec![21, 22]));

    // the composed program, no `impl Monad for NonEmptyWitness` anywhere:
    assert_eq!(
        labels::<NonEmptyWitness>(NonEmpty::one(21)),
        NonEmpty::one("x=21".to_string())
    );
    assert_eq!(
        labels::<VecWitness>(vec![1, 2]),
        vec!["x=1".to_string(), "x=2".to_string()]
    );
    assert_eq!(labels::<OptionWitness>(Some(-4)), Some("x=-4".to_string()));
    assert_eq!(
        labels::<ResultWitness<String>>(Ok::<i32, String>(5)),
        Ok::<String, String>("x=5".to_string())
    );

    // join, provided over the blanket:
    let flattened = <NonEmptyWitness as Monad>::join(NonEmpty::one(NonEmpty::one(3_i32)));
    assert_eq!(flattened, NonEmpty::one(3));
}

// ─── 3. The end-to-end slice: the custom witness drives both seams ────────

#[test]
fn the_custom_witness_drives_the_macro_surface_and_the_strict_seam() {
    // The macro surface: the fused lowering over the custom witness —
    // kernel-qualified calls the §3.4 codegen spells against the split
    // traits, which the custom witness implements. The adapter-chain
    // shapes (map-absorbing fold, filter barrier) are the ones the
    // §3.4 lowering spells generically; a `bind:` stage renders as
    // `.flat_map`, which assumes the closure output is `IntoIterator` —
    // true only for the built-in `Vec` (the pre-existing custom-witness
    // limitation, recorded in the PR notes).
    let ring = NonEmpty::try_from_vec(vec![1_i32, 2, 3, 4]).expect("non-empty");
    let fused: i64 = pipeline! {
        witness: NonEmptyWitness,
        source: ring.clone(),
        map: |x: i32| x * 10,
        fold: (0_i64, |acc: i64, x: i32| acc + i64::from(x)),
    };
    // The §6.2 oracle: the unfused lowering agrees value-for-value.
    let unfused: i64 = pipeline_unfused! {
        witness: NonEmptyWitness,
        source: ring.clone(),
        map: |x: i32| x * 10,
        fold: (0_i64, |acc: i64, x: i32| acc + i64::from(x)),
    };
    assert_eq!(fused, unfused, "fused == unfused (§6.2)");
    assert_eq!(fused, 100); // 10 + 20 + 30 + 40
    // (No `filter:`/`bind:` stage here on purpose: a drop stage is not
    // lawful for a non-empty container — the drop-all case has no
    // denotation, the same structural reason `ResultWitness` refuses
    // `filter` (§4.3.3) — and a `bind:` stage renders as `.flat_map` in
    // the adapter chain, which assumes the closure output is
    // `IntoIterator`, true only for the built-in `Vec`. Both are the
    // pre-existing custom-witness limitations, recorded in the PR notes.)

    // The strict seam over the same container, same program shape as the
    // macro's fused elimination — one witness, both seams:
    let strict: i64 =
        <NonEmptyWitness as Monad>::bind(labels::<NonEmptyWitness>(ring2()), |s: String| {
            NonEmpty::one(i64::try_from(s.len()).expect("short labels"))
        })
        .iter()
        .sum();
    assert_eq!(strict, 6); // "x=1", "x=2": len 3 + 3
}

fn ring2() -> NonEmpty<i32> {
    NonEmpty::try_from_vec(vec![1_i32, 2]).expect("non-empty")
}

// ─── 4. The allocation profile: the blanket is free ──────────────────────

#[test]
fn the_blanket_spelling_allocates_exactly_like_the_split_kernels() {
    // C: the strict blanket program (fmap = bind ∘ pure, delegated).
    // K: the same program hand-spelled against the split kernels.
    for xs in sweep_vecs() {
        if xs.is_empty() {
            continue;
        }
        let (c_value, c_count) = counted(|| labels::<VecWitness>(xs.clone()));
        let (k_value, k_count) = counted(|| {
            <VecWitness as CategoricalMonad>::run_bind(xs.clone(), |x: i32| {
                <VecWitness as CategoricalPointed>::run_pure(format!("x={x}"))
            })
        });
        assert_eq!(c_value, k_value, "three-way value agreement");
        assert_eq!(
            c_count, k_count,
            "the blanket allocates exactly like the split-kernel spelling — \
             the abstraction is free (§2.3)"
        );
    }
    // The pointwise witness: the blanket chain == the idiomatic chain.
    for input in sweep_options() {
        let (c_value, c_count) = counted(|| {
            <OptionWitness as Monad>::bind(
                <OptionWitness as Monad>::bind(input, |x: i32| {
                    <OptionWitness as Monad>::pure(x * 2)
                }),
                |x: i32| <OptionWitness as Monad>::pure(i64::from(x) + 1),
            )
        });
        let (b_value, b_count) =
            counted(|| input.and_then(|x| (x * 2).checked_add(1)).map(i64::from));
        assert_eq!(c_value, b_value);
        assert_eq!(c_count, b_count, "pointwise: strict == idiomatic");
    }
}

// ─── 4b. The eager-derivation honesty gate: the derivation has a floor ───

#[test]
fn the_run_fmap_derivation_publishes_its_eager_vec_floor() {
    // `run_fmap` is `run_bind ∘ run_pure` (§2.4): on a container witness
    // every element's `pure` allocates its single-element container
    // (§2.3) — so the derivation allocates MORE than the direct
    // `run_map` kernel on `Vec`. That gap is the eager floor the §4.4
    // posture already documents for the strict layer: the compile-time
    // answer is the macro's fusion pass, and the derivation exists for
    // the generic-program seam, not to replace the kernel on containers.
    for xs in sweep_vecs() {
        if xs.is_empty() {
            continue;
        }
        let (_, derived_count) =
            counted(|| <VecWitness as CategoricalMonad>::run_fmap(xs.clone(), |x: i32| x * 2));
        let (_, kernel_count) =
            counted(|| <VecWitness as CategoricalFunctor>::run_map(xs.clone(), |x: i32| x * 2));
        assert!(
            derived_count > kernel_count,
            "the bind∘pure derivation pays the per-element pure floor on a \
             container witness (derived = {derived_count}, kernel = \
             {kernel_count}, {xs:?}) — the fused path is the macro's job, \
             the derivation is the generic-program seam"
        );
    }
    // On the pointwise witnesses the derivation IS the idiomatic
    // one-discrimant elimination — the per-element pure floor is a
    // register-sized enum, so C == B exactly (§6.1 M4 posture):
    for input in sweep_options() {
        let (_, derived_count) = counted(|| {
            <OptionWitness as CategoricalMonad>::run_fmap(input, |x: i32| i64::from(x) * 2)
        });
        let (_, idiomatic_count) = counted(|| input.map(|x: i32| i64::from(x) * 2));
        assert_eq!(
            derived_count, idiomatic_count,
            "pointwise: the derivation erases into the idiomatic map \
             (derived = {derived_count}, idiomatic = {idiomatic_count})"
        );
    }
}

// ─── 5. Non-breaking: every pre-migration consumer shape runs ────────────

/// The pre-migration spelling: a consumer bounding the split pair
/// separately — exactly the shape §5.1 promises not to break.
fn old_shape<W: CategoricalMonad + CategoricalPointed>(m: W::Type<i32>) -> W::Type<i64> {
    <W as CategoricalMonad>::run_bind(m, |x| <W as CategoricalPointed>::run_pure(i64::from(x)))
}

#[test]
fn pre_migration_consumer_shapes_still_compile_and_run() {
    assert_eq!(old_shape::<VecWitness>(vec![1, 2]), vec![1, 2]);
    assert_eq!(old_shape::<OptionWitness>(Some(9)), Some(9));
    assert_eq!(
        old_shape::<ResultWitness<String>>(Ok::<i32, String>(4)),
        Ok::<i64, String>(4)
    );
    assert_eq!(
        old_shape::<NonEmptyWitness>(NonEmpty::one(3)),
        NonEmpty::one(3)
    );
    // The standalone Kleisli composition keeps its signature and behavior:
    let composed = catheo::kleisli(
        VecWitness,
        |x: i32| vec![x, x],
        |x: i32| vec![i64::from(x) * 10],
    );
    assert_eq!(composed(3), vec![30, 30]);
}
