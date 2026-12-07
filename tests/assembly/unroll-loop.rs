// assembly-output: bpf-linker
// compile-flags: --crate-type cdylib -C link-arg=--unroll-loops -C link-arg=-O3
// aux-build: loop-panic-handler.rs
#![no_std]

extern crate loop_panic_handler;

// Kernels without bounded-loop support need straight-line code.
#[unsafe(no_mangle)]
fn foo(arg: &mut u64) {
    // CHECK-LABEL: foo:
    let arg = core::ptr::from_mut(arg);
    let mut i = 0u64;
    while i < 201 {
        // Volatile accesses keep LLVM from replacing the loop with a sum.
        // SAFETY: The pointer comes from an exclusive reference.
        unsafe { arg.write_volatile(arg.read_volatile().wrapping_add(i)) };
        i = i.wrapping_add(1);
    }
    // CHECK-NOT: goto
    // CHECK: r{{[0-9]}} += 200
    // CHECK-NOT: goto
    // CHECK: exit
}
