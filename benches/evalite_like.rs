//! A bench shaped like evalite's use of syntree: `u32` index and width, ~1 000
//! nodes built with nested `open` / `checkpoint` / `close_at`, then a full
//! pre-order walk using `children()` recursively.

use criterion::{criterion_group, criterion_main, Criterion};
use syntree::{Builder, Element, Error, Node, Tree};

syntree::flavor! {
    struct Eval {
        type Index = u32;
        type Width = u32;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Syntax {
    Root,
    Stmt,
    Binary,
    Group,
    Number,
    Op,
}

/// Statements built; each makes 11 elements (5 nodes, 6 tokens), roughly
/// 1 000 in total.
const STATEMENTS: usize = 90;

fn build() -> Result<Tree<Syntax, Eval>, Error> {
    let mut b = Builder::<Syntax, Eval>::new_with();
    b.reserve(1_100, 0)?;
    b.reserve_checkpoints(STATEMENTS * 4)?;
    b.open(Syntax::Root)?;

    for _ in 0..STATEMENTS {
        b.open(Syntax::Stmt)?;
        let expr = b.checkpoint()?;
        b.token(Syntax::Number, 1)?;

        let lhs = b.checkpoint()?;
        b.open(Syntax::Group)?;
        let inner = b.checkpoint()?;
        b.token(Syntax::Number, 1)?;
        b.token(Syntax::Op, 1)?;
        b.token(Syntax::Number, 1)?;
        b.close_at(inner, Syntax::Binary)?;
        b.close()?;
        b.close_at(lhs, Syntax::Binary)?;

        b.token(Syntax::Op, 1)?;
        b.token(Syntax::Number, 1)?;
        b.close_at(expr, Syntax::Binary)?;
        b.close()?;
    }

    b.close()?;
    b.build()
}

fn walk(node: Node<'_, Syntax, Eval>, count: &mut usize) {
    *count += 1;

    for child in node.children() {
        if let Element::Node(child) = child {
            walk(child, count);
        } else {
            *count += 1;
        }
    }
}

fn walk_tree(tree: &Tree<Syntax, Eval>) -> usize {
    let mut count = 0;

    for node in tree.children() {
        if let Element::Node(node) = node {
            walk(node, &mut count);
        }
    }

    count
}

fn setup(c: &mut Criterion) {
    c.bench_function("evalite_like/build", |b| {
        b.iter(|| build().unwrap());
    });

    let tree = build().unwrap();

    c.bench_function("evalite_like/walk", |b| {
        b.iter(|| walk_tree(std::hint::black_box(&tree)));
    });
}

criterion_group!(benches, setup);
criterion_main!(benches);
