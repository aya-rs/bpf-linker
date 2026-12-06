// assembly-output: bpf-linker
// compile-flags: --crate-type cdylib -C link-arg=--emit=obj -C link-arg=--btf -C debuginfo=2

#![no_std]

// aux-build: loop-panic-handler.rs
extern crate loop_panic_handler;

pub enum SimpleEnum {
    First,
    Second,
    Third,
}

pub enum DataCarryingEnum {
    First { a: u32, b: i32 },
    Second(u32, i32),
    Third(u32),
}

#[unsafe(no_mangle)]
pub static A: SimpleEnum = SimpleEnum::First;
#[unsafe(no_mangle)]
pub static B: SimpleEnum = SimpleEnum::Second;
#[unsafe(no_mangle)]
pub static C: SimpleEnum = SimpleEnum::Third;

#[unsafe(no_mangle)]
pub static X: DataCarryingEnum = DataCarryingEnum::First { a: 54, b: -23 };
#[unsafe(no_mangle)]
pub static Y: DataCarryingEnum = DataCarryingEnum::Second(54, -23);
#[unsafe(no_mangle)]
pub static Z: DataCarryingEnum = DataCarryingEnum::Third(36);

// The data-carrying enum and its variants should be included in BTF.

// CHECK: <ENUM> 'SimpleEnum' sz:1 n:3
// CHECK-NEXT: First = 0
// CHECK-NEXT: Second = 1
// CHECK-NEXT: Third = 2
// CHECK: <STRUCT> 'DataCarryingEnum'
// CHECK: <UNION> '<anon>'
// CHECK: 'First' off:0
// CHECK-NEXT: 'Second' off:0
// CHECK-NEXT: 'Third' off:0
// CHECK: <STRUCT> 'First'
// CHECK: <STRUCT> 'Second'
// CHECK: <STRUCT> 'Third'
