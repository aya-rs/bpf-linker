// assembly-output: bpf-linker
// compile-flags: --crate-type cdylib -C link-arg=--emit=llvm-ir -C link-arg=--btf -C debuginfo=2

// Verify that the linker correctly massages map names.
#![no_std]

// aux-build: loop-panic-handler.rs
extern crate loop_panic_handler;

struct Foo<T> {
    x: T,
}

#[unsafe(no_mangle)]
#[unsafe(link_section = "maps")]
static mut FOO: Foo<u32> = Foo { x: 0 };

struct Bar<T> {
    x: T,
}

#[unsafe(no_mangle)]
#[unsafe(link_section = "maps")]
static mut BAR: Bar<Foo<u32>> = Bar { x: Foo { x: 0 } };

// NOTE(vadorovsky): I couldn't come up with any simpler example of function
// with generic which wouldn't get inlined.

#[unsafe(no_mangle)]
#[unsafe(link_section = "uprobe/connect")]
pub fn connect() -> u32 {
    my_function(1, 2)
}

pub trait Add<Rhs = Self> {
    type Output;

    fn add(self, rhs: Rhs) -> Self::Output;
}

impl Add for u32 {
    type Output = Self;

    fn add(self, other: Self) -> Self::Output {
        self + other
    }
}

#[inline(never)]
pub fn my_function<T: Add<Output = T> + Copy>(x: T, y: T) -> T {
    x.add(y)
        .add(x)
        .add(y)
        .add(x)
        .add(y)
        .add(x)
        .add(y)
        .add(x)
        .add(y)
        .add(x)
        .add(y)
        .add(x)
        .add(y)
}

// CHECK-DAG: name: "Foo_3C_u32_3E_"
// CHECK-DAG: name: "Bar_3C_di_generics_3A__3A_Foo_3C_u32_3E__3E_"
// CHECK-DAG: name: "my_function_3C_u32_3E_"
