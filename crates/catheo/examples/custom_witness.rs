//! The custom type constructor — the §2.1 extension seam, end to end.
//!
//! ```text
//! cargo run -p catheo --example custom_witness
//! ```
//!
//! §2.1: "The macro generates or validates witnesses; users never write
//! them by hand unless extending the library to a custom type
//! constructor." This demo IS that extension, runnable: a container the
//! built-in witnesses cannot express — a list that is **never empty**,
//! carrying its invariant in the type — implements the split kernels of
//! §2.2 (`run_map`, `run_pure`, `run_bind`, plus `CategoricalIntoIter`
//! and `CategoricalFold` for the macro's terminals), and the migrated
//! seams pick it up with **no further code**:
//!
//! - the `pipeline!` macro surface lowers against the split traits the
//!   custom witness implements (the fused `map → fold` elimination —
//!   one adapter pass, no intermediate container);
//! - the strict `Monad` layer is a single blanket over the split pair
//!   (the §5.1 surface migration): the generic program below bounds on
//!   `Monad` alone and instantiates for the custom witness without a
//!   hand-written `impl Monad`;
//! - the hierarchy derivations over the generic `Self` — `run_fmap`
//!   (`run_bind ∘ run_pure`, §2.4) and `run_join` (`bind(id)`, §4.3.2) —
//!   work for it through the `CategoricalMonad` bound alone.
//!
//! The gates pin all of this deterministically
//! (`tests/hierarchy_gates.rs`); this demo runs the same shapes in the
//! observable posture the house demos share: `tracing` spans around each
//! section, `miette` help text on the fallible construction path.
use catheo::{
    CategoricalFold, CategoricalFunctor, CategoricalIntoIter, CategoricalMonad, CategoricalPointed,
    HKT, Monad, pipeline,
};
use miette::Diagnostic;
use thiserror::Error;
use tracing::instrument;

// ─── The custom type constructor ──────────────────────────────────────────

/// A list that is never empty. The invariant is established at the
/// guarded constructor, never assumed — the drop-all question a filter
/// would raise has **no denotation** here, which is why the witness
/// deliberately implements no `CategoricalFilter`/`CategoricalFilterMap`
/// (the §4.3.3 posture that refuses to fabricate values the user never
/// produced).
#[derive(Debug, Clone, PartialEq, Eq)]
struct NonEmpty<T>(Vec<T>);

impl<T> NonEmpty<T> {
    /// The minimal non-empty list: exactly one element — the `pure`
    /// denotation.
    fn one(value: T) -> Self {
        Self(vec![value])
    }

    /// The guarded constructor: `None` when the input is empty, so the
    /// invariant is established at the edge.
    fn try_from_vec(xs: Vec<T>) -> Option<Self> {
        if xs.is_empty() { None } else { Some(Self(xs)) }
    }
}

/// The witness for the [`NonEmpty`] type constructor — a zero-sized ZST,
/// the §2.1 head anchor.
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

impl CategoricalIntoIter for NonEmptyWitness {
    type Item<T> = std::vec::IntoIter<T>;

    fn into_iter<T>(container: Self::Type<T>) -> Self::Item<T> {
        container.0.into_iter()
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

// ─── The consumer programs ────────────────────────────────────────────────

/// One generic program, one strict bound. Written once, it instantiates
/// for the custom witness exactly as for the built-ins — the blanket
/// impl of §5.1 grants `Monad` from the split pair alone, so this
/// function compiles against a witness its author never named.
fn checked_doubling<M: Monad>(program: M::Type<i32>) -> M::Type<i64> {
    M::bind(program, |x| M::pure(i64::from(x) * 2))
}

/// The derived functor operation over the hierarchy bound alone —
/// `run_fmap` is provided over the generic `Self` (§2.4) and pinned
/// == the split `run_map` kernel by `tests/hierarchy_gates.rs`.
fn labeled<M: CategoricalMonad>(program: M::Type<i32>) -> M::Type<String> {
    <M as CategoricalMonad>::run_fmap(program, |x: i32| format!("x={x}"))
}

/// The fallible construction path: an empty batch has no `NonEmpty`
/// denotation, and the diagnostic is the §6.2 posture — a code for
/// machine handling and help text that names the fix.
#[derive(Debug, Error, Diagnostic, PartialEq)]
#[error("the batch is empty")]
#[diagnostic(
    code(catheo::empty_batch),
    help(
        "a `NonEmpty` list must hold at least one record; build it with \
        `NonEmpty::one(record)` or guard the conversion with \
        `NonEmpty::try_from_vec`"
    )
)]
struct EmptyBatch;

fn lift_batch(records: Vec<String>) -> Result<NonEmpty<String>, EmptyBatch> {
    NonEmpty::try_from_vec(records).ok_or(EmptyBatch)
}

/// The fused macro surface over the custom witness: the emitted code
/// calls the split kernels the witness implements — the flagship
/// `map → fold` shape runs as one adapter pass with no intermediate
/// container.
#[instrument(skip(ring), fields(records = ring.0.len()))]
fn total_len(ring: NonEmpty<String>) -> i64 {
    let span = tracing::info_span!("custom_witness.total_len", records = ring.0.len());
    let _guard = span.enter();
    let total: i64 = pipeline! {
        witness: NonEmptyWitness,
        source: ring,
        map: |s: String| s.len(),
        fold: (0_i64, |acc: i64, len: usize| acc + i64::try_from(len).unwrap_or(0)),
    };
    tracing::info!(total, "fused fold complete");
    total
}

fn main() {
    // ── The macro surface over the custom witness ─────────────────────
    let ring = NonEmpty::try_from_vec(vec![
        "alpha".to_owned(),
        "be".to_owned(),
        "gamma".to_owned(),
    ])
    .expect("three records");
    let total = total_len(ring.clone());
    assert_eq!(total, 12); // 5 + 2 + 5
    println!("fused `pipeline!` over the custom witness: {total}");

    // ── One strict bound, custom witness included ─────────────────────
    let span = tracing::info_span!("custom_witness.one_bound");
    let _guard = span.enter();
    let doubled: NonEmpty<i64> = checked_doubling::<NonEmptyWitness>(NonEmpty::one(21_i32));
    assert_eq!(doubled, NonEmpty::one(42));
    let doubled: Vec<i64> = checked_doubling::<catheo::VecWitness>(vec![1_i32, 2, 3]);
    assert_eq!(doubled, vec![2, 4, 6]);
    println!("one `Monad` bound, custom witness included: {doubled:?}");

    // ── The hierarchy derivations, over the bound alone ───────────────
    let span = tracing::info_span!("custom_witness.derivations");
    let _guard = span.enter();
    let labels: NonEmpty<String> = labeled::<NonEmptyWitness>(NonEmpty::one(7_i32));
    assert_eq!(labels, NonEmpty::one("x=7".to_owned()));
    let flat: NonEmpty<i32> =
        <NonEmptyWitness as CategoricalMonad>::run_join(NonEmpty::one(NonEmpty::one(9_i32)));
    assert_eq!(flat, NonEmpty::one(9));
    println!("derived `run_fmap` and `run_join` over the hierarchy: {labels:?} / {flat:?}");

    // ── The fallible path: the miette diagnostic on the error ─────────
    let warm = lift_batch(vec!["12".to_owned(), "34".to_owned()]);
    assert_eq!(warm, Ok(NonEmpty(vec!["12".to_owned(), "34".to_owned()])));
    println!("warm lift: {warm:?}");

    let cold = lift_batch(Vec::new());
    match cold {
        Ok(lifted) => println!("cold lift: {lifted:?}"),
        Err(err) => {
            let report = miette::Report::new(err);
            eprintln!("cold lift failed:\n{report:?}");
        }
    }
}
