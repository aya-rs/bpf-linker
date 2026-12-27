use std::{
    borrow::Cow,
    collections::{
        HashMap, HashSet,
        hash_map::{DefaultHasher, Entry},
    },
    hash::Hasher as _,
    io::Write as _,
    ptr,
};

use gimli::{DW_TAG_structure_type, DW_TAG_union_type};
use llvm_sys::{core::*, debuginfo::*, prelude::*};
use tracing::{Level, span, span::EnteredSpan, trace};

use super::types::ir::{Function, MDNode, Metadata, Value};
use crate::llvm::{DIBuilder, LLVMContext, LLVMModule, iter::*};

// KSYM_NAME_LEN from linux kernel intentionally set
// to lower value found across kernel versions to ensure
// backward compatibility
const MAX_KSYM_NAME_LEN: usize = 128;

pub(crate) struct DISanitizer<'ctx> {
    context: &'ctx LLVMContext,
    module: &'ctx LLVMModule<'ctx>,
    builder: DIBuilder<'ctx>,
    visited_nodes: HashSet<u64>,
    replace_operands: HashMap<u64, LLVMMetadataRef>,
}

// Sanitize Rust type names to be valid C type names.
fn sanitize_type_name(name: &[u8]) -> Vec<u8> {
    let mut sanitized = Vec::with_capacity(name.len());
    for &byte in name {
        // Characters which are valid in C type names (alphanumeric and `_`).
        if matches!(byte, b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'_') {
            sanitized.push(byte);
        } else {
            write!(&mut sanitized, "_{:X}_", byte).unwrap();
        }
    }

    if sanitized.len() > MAX_KSYM_NAME_LEN {
        let mut hasher = DefaultHasher::new();
        hasher.write(&sanitized);
        let hash = hasher.finish();
        // leave space for underscore
        let trim = MAX_KSYM_NAME_LEN - 2 * size_of_val(&hash) - 1;
        sanitized.truncate(trim);
        write!(&mut sanitized, "_{:x}", hash).unwrap();
    }

    sanitized
}

enum Work {
    Visit(Item),
    Exit(EnteredSpan),
}

impl<'ctx> DISanitizer<'ctx> {
    pub(crate) fn new(context: &'ctx LLVMContext, module: &'ctx LLVMModule<'ctx>) -> Self {
        DISanitizer {
            context,
            module,
            builder: DIBuilder::new(module),
            visited_nodes: HashSet::new(),
            replace_operands: HashMap::new(),
        }
    }

    fn visit_mdnode(&mut self, mdnode: MDNode<'_>) {
        match Metadata::from(mdnode) {
            Metadata::DICompositeType(mut di_composite_type) => {
                #[expect(non_upper_case_globals)]
                match di_composite_type.tag() {
                    DW_TAG_structure_type | DW_TAG_union_type => {
                        let names = di_composite_type
                            .name()
                            .map(|name| (name.to_owned(), sanitize_type_name(name)));

                        // This is a forward declaration. We don't need to do
                        // anything on the declaration, we're going to process
                        // the actual definition.
                        if di_composite_type.flags() == LLVMDIFlagFwdDecl {
                            return;
                        }

                        di_composite_type.sort_members(self.context);
                        if let Some((_, sanitized_name)) = names {
                            // Clear the name from characters incompatible with C.
                            di_composite_type.replace_name(self.context, sanitized_name.as_slice())
                        }
                    }
                    _ => (),
                }
            }
            Metadata::DISubprogram(mut di_subprogram) => {
                // Sanitize function names
                if let Some(name) = di_subprogram.name() {
                    let name = sanitize_type_name(name);
                    di_subprogram.replace_name(self.context, name.as_slice())
                }
            }
            _ => (),
        }
    }

    fn visit_item(&mut self, mut item: Item, stack: &mut Vec<Work>) {
        let value_ref = item.value_ref();
        let value_id = item.value_id();

        let item_span = span!(Level::TRACE, "item", value_id);
        // Keep the span entered until all of this item's children finish.
        stack.push(Work::Exit(item_span.entered()));
        trace!(?item, value = ?value_ref, "visiting item");

        let value = match (value_ref, &item) {
            // An operand with no value is valid and means that the operand is
            // not set
            (v, Item::Operand { .. }) if v.is_null() => return,
            (v, _) if !v.is_null() => unsafe { Value::from_value_ref(v) },
            // All other items should have values
            (_, item) => panic!("{item:?} has no value"),
        };

        if let Item::Operand(operand) = &mut item {
            // When we have an operand to replace, we must do so regardless of whether we've already
            // seen its value or not, since the same value can appear as an operand in multiple
            // nodes in the tree.
            if let Some(new_metadata) = self.replace_operands.get(&value_id) {
                operand.replace(unsafe {
                    LLVMMetadataAsValue(self.context.as_mut_ptr(), *new_metadata)
                })
            }
        }

        let first_visit = self.visited_nodes.insert(value_id);
        if !first_visit {
            trace!("already visited");
            return;
        }

        if let Value::MDNode(mdnode) = value.clone() {
            self.visit_mdnode(mdnode)
        }

        let mut visit_child = |child| stack.push(Work::Visit(child));
        if let Some(operands) = value.operands() {
            for (index, operand) in operands.enumerate() {
                visit_child(Item::Operand(Operand {
                    parent: value_ref,
                    value: operand,
                    index: index.try_into().unwrap(),
                }));
            }
        }

        if let Some(entries) = value.metadata_entries() {
            for (index, (metadata, kind)) in entries.iter().enumerate() {
                let metadata_value =
                    unsafe { LLVMMetadataAsValue(self.context.as_mut_ptr(), metadata) };
                visit_child(Item::MetadataEntry(metadata_value, kind, index));
            }
        }

        // If an item has sub items that are not operands nor metadata entries, we need to visit
        // those too.
        if let Value::Function(fun) = value {
            for param in fun.params() {
                visit_child(Item::FunctionParam(param));
            }

            for basic_block in fun.basic_blocks() {
                for instruction in basic_block.instructions_iter() {
                    visit_child(Item::Instruction(instruction));
                }
            }
        }
    }

    pub(crate) fn run(mut self, exported_symbols: &HashSet<Cow<'_, [u8]>>) -> Result<(), String> {
        let module = self.module;

        self.replace_operands = self.fix_subprogram_linkage(exported_symbols)?;

        let roots = module
            .globals()
            .map(Item::GlobalVariable)
            .chain(module.global_aliases().map(Item::GlobalAlias))
            .chain(module.functions().map(Item::Function));
        let mut stack = Vec::new();
        for root in roots {
            stack.push(Work::Visit(root));
            while let Some(work) = stack.pop() {
                match work {
                    Work::Visit(item) => self.visit_item(item, &mut stack),
                    Work::Exit(span) => drop(span),
                }
            }
        }
        Ok(())
    }

    // Make it so that only exported definitions (programs marked as #[unsafe(no_mangle)]) get BTF
    // linkage=global. For all other definitions we want linkage=static. This avoids issues like:
    //
    //     Global function write() doesn't return scalar. Only those are supported.
    //     verification time 18 usec
    //     stack depth 0+0
    //     ...
    //
    // This is an error we used to get compiling aya-log. Global functions are verified
    // independently from their callers, so the verifier has less context and as a result globals
    // are harder to verify successfully.
    //
    // See tests/btf/assembly/exported-symbols.rs .
    fn fix_subprogram_linkage(
        &mut self,
        export_symbols: &HashSet<Cow<'_, [u8]>>,
    ) -> Result<HashMap<u64, LLVMMetadataRef>, String> {
        let mut replace = HashMap::new();

        for mut function in self
            .module
            .functions()
            .map(|value| unsafe { Function::from_value_ref(value) })
        {
            if export_symbols.contains(function.name()) {
                continue;
            }

            if unsafe { LLVMIsDeclaration(function.value_ref) != 0 } {
                continue;
            }

            // Skip functions that don't have subprograms.
            let Some(mut subprogram) = function.subprogram(self.context.as_mut_ptr()) else {
                continue;
            };

            let key = subprogram.value_ref as u64;
            let Entry::Vacant(replacement) = replace.entry(key) else {
                return Err("function debug information shares a subprogram".into());
            };
            let Some(scope) = subprogram.scope() else {
                return Err("function debug information has no scope".into());
            };
            let Some(ty) = subprogram.ty() else {
                return Err("function debug information has no type".into());
            };

            // Create a new subprogram that has DISPFlagLocalToUnit set, so the BTF backend emits it
            // with linkage=static.
            //
            // Pass zero DI flags because the C API has no accessor for
            // DISubprogram::getFlags [1]. LLVMDITypeGetFlags calls
            // unwrapDI<DIType> and then DIType::getFlags [2]. unwrapDI
            // casts without checking the metadata kind [3]. A DISubprogram
            // derives from DILocalScope, so passing it to that accessor
            // would read it as the wrong type [4].
            //
            // [1]: https://github.com/llvm/llvm-project/blob/787048a6c/llvm/include/llvm-c/DebugInfo.h#L1467-L1487
            // [2]: https://github.com/llvm/llvm-project/blob/787048a6c/llvm/lib/IR/DebugInfo.cpp#L1724-L1726
            // [3]: https://github.com/llvm/llvm-project/blob/787048a6c/llvm/lib/IR/DebugInfo.cpp#L1078-L1080
            // [4]: https://github.com/llvm/llvm-project/blob/787048a6c/llvm/include/llvm/IR/DebugInfoMetadata.h#L2273
            let mut new_program = self.builder.create_function(
                self.context,
                scope,
                subprogram.name(),
                subprogram.linkage_name(),
                subprogram.file(),
                subprogram.line(),
                ty,
                true,
                true,
                subprogram.line(),
                LLVMDIFlagZero,
                true,
            );
            // Technically this must be called as part of the builder API, but effectively does
            // nothing because we don't add any variables through the builder API, instead we
            // replace retained nodes manually below.
            self.builder.finalize_subprogram(&new_program);

            // Point the function to the new subprogram.
            function.set_subprogram(&new_program);

            // There's no way to set the unit with LLVMDIBuilderCreateFunction
            // so we set it after creation.
            if let Some(unit) = subprogram.unit() {
                new_program.set_unit(unit);
            }

            // Add retained nodes from the old program. This is needed to preserve local debug
            // variables, including function arguments which otherwise become "anon". See
            // LLVMDIBuilderFinalizeSubprogram and DISubprogram::replaceRetainedNodes.
            if let Some(retained_nodes) = subprogram.retained_nodes() {
                new_program.set_retained_nodes(retained_nodes);
            }

            // Remove retained nodes from the old program or we'll hit a debug assertion since
            // its debug variables no longer point to the program. See the
            // NumAbstractSubprograms assertion in DwarfDebug::endFunctionImpl in LLVM.
            let empty_node =
                unsafe { LLVMMDNodeInContext2(self.context.as_mut_ptr(), ptr::null_mut(), 0) };
            subprogram.set_retained_nodes(empty_node);

            let _ = replacement.insert(unsafe { LLVMValueAsMetadata(new_program.value_ref) });
        }

        Ok(replace)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Item {
    GlobalVariable(LLVMValueRef),
    GlobalAlias(LLVMValueRef),
    Function(LLVMValueRef),
    FunctionParam(LLVMValueRef),
    Instruction(LLVMValueRef),
    Operand(Operand),
    MetadataEntry(LLVMValueRef, u32, usize),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Operand {
    parent: LLVMValueRef,
    value: LLVMValueRef,
    index: u32,
}

impl Operand {
    fn replace(&mut self, value: LLVMValueRef) {
        let Self {
            parent,
            value: _,
            index,
        } = self;
        unsafe {
            if !LLVMIsAMDNode(*parent).is_null() {
                let value = LLVMValueAsMetadata(value);
                LLVMReplaceMDNodeOperandWith(*parent, *index, value);
            } else if !LLVMIsAUser(*parent).is_null() {
                LLVMSetOperand(*parent, *index, value);
            }
        }
    }
}

impl Item {
    fn value_ref(&self) -> LLVMValueRef {
        match self {
            Self::GlobalVariable(value)
            | Self::GlobalAlias(value)
            | Self::Function(value)
            | Self::FunctionParam(value)
            | Self::Instruction(value)
            | Self::Operand(Operand { value, .. })
            | Self::MetadataEntry(value, _, _) => *value,
        }
    }

    fn value_id(&self) -> u64 {
        self.value_ref() as u64
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_strip_generics() {
        let name = "MyStruct<u64>";
        assert_eq!(
            sanitize_type_name(name.as_bytes()),
            b"MyStruct_3C_u64_3E_".as_slice()
        );

        let name = "MyStruct<u64, u64>";
        assert_eq!(
            sanitize_type_name(name.as_bytes()),
            b"MyStruct_3C_u64_2C__20_u64_3E_".as_slice()
        );

        let name = "my_function<aya_bpf::BpfContext>";
        assert_eq!(
            sanitize_type_name(name.as_bytes()),
            b"my_function_3C_aya_bpf_3A__3A_BpfContext_3E_".as_slice()
        );

        let name = "my_function<aya_bpf::BpfContext, aya_log_ebpf::WriteToBuf>";
        assert_eq!(
            sanitize_type_name(name.as_bytes()),
            b"my_function_3C_aya_bpf_3A__3A_BpfContext_2C__20_aya_log_ebpf_3A__3A_WriteToBuf_3E_"
                .as_slice()
        );

        let name = "PerfEventArray<[u8; 32]>";
        assert_eq!(
            sanitize_type_name(name.as_bytes()),
            b"PerfEventArray_3C__5B_u8_3B__20_32_5D__3E_".as_slice()
        );

        let name = "my_function<aya_bpf::this::is::a::very::long::namespace::BpfContext, aya_log_ebpf::this::is::a::very::long::namespace::WriteToBuf>";
        let san = sanitize_type_name(name.as_bytes());

        assert_eq!(san.len(), 128);
        assert_eq!(
            san,
            b"my_function_3C_aya_bpf_3A__3A_this_3A__3A_is_3A__3A_a_3A__3A_very_3A__3A_long_3A__3A_namespace_3A__3A_BpfContex_94e4085604b3142f"
                .as_slice()
        );

        let name = "MaybeUninit<u8>";
        assert_eq!(
            sanitize_type_name(name.as_bytes()),
            b"MaybeUninit_3C_u8_3E_".as_slice()
        );
    }
}
